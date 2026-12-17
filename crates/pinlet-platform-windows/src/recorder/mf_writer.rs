//! Native Windows Media Foundation H.264/MP4 sink writer (zero external ffmpeg).

use std::path::Path;

use pinlet_core::recording::RecordingParams;
use windows::{
    core::{Error, Result, PCWSTR},
    Win32::{
        Foundation::E_FAIL,
        Media::MediaFoundation::{
            IMFAttributes, IMFSinkWriter, MFCreateAttributes, MFCreateMediaType,
            MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL, MFMediaType_Video,
            MFShutdown, MFStartup, MFVideoFormat_H264, MFVideoFormat_RGB32,
            MFVideoInterlace_Progressive, MFSTARTUP_NOSOCKET, MF_MT_AVG_BITRATE,
            MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
            MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
            MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_DISABLE_THROTTLING, MF_VERSION,
        },
    },
};

use crate::win_util::wstr::to_wide_nul;

pub(super) struct MfMp4Writer {
    writer: IMFSinkWriter,
    stream_index: u32,
    width: u32,
    height: u32,
    finalized: bool,
    _session: MfSessionGuard,
}

struct MfSessionGuard;

impl MfSessionGuard {
    fn start() -> Result<Self> {
        // SAFETY: MFStartup initializes Media Foundation on this worker thread without Winsock.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }?;
        Ok(Self)
    }
}

impl Drop for MfSessionGuard {
    fn drop(&mut self) {
        // SAFETY: Pairs with the successful MFStartup call above on the same thread.
        let _ = unsafe { MFShutdown() };
    }
}

impl MfMp4Writer {
    pub(super) fn create(params: &RecordingParams) -> Result<Self> {
        let session = MfSessionGuard::start()?;
        let path_w = wide_path(&params.output_path)?;

        let mut attrs: Option<IMFAttributes> = None;
        // SAFETY: Allocates an IMFAttributes store for the sink writer configuration.
        unsafe { MFCreateAttributes(&mut attrs, 2) }?;
        let attrs = attrs.ok_or_else(|| Error::new(E_FAIL, "MFCreateAttributes returned null"))?;
        // SAFETY: Sets hardware MFT preference and disables sink writer throttling.
        unsafe {
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            let _ = attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1);
        }

        // SAFETY: `path_w` is NUL-terminated and `attrs` is a valid IMFAttributes instance.
        let writer = unsafe { MFCreateSinkWriterFromURL(PCWSTR(path_w.as_ptr()), None, &attrs) }?;

        let frame_size = pack_u64(params.width, params.height);
        let frame_rate = pack_u64(params.fps, 1);
        let aspect = pack_u64(1, 1);

        // SAFETY: Configures the H.264 output video stream on the newly created sink writer.
        let out_type = unsafe { MFCreateMediaType() }?;
        // SAFETY: Populates standard H.264 attributes on our owned IMFMediaType.
        unsafe {
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out_type.SetUINT32(&MF_MT_AVG_BITRATE, params.bitrate_bps)?;
            out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out_type.SetUINT64(&MF_MT_FRAME_SIZE, frame_size)?;
            out_type.SetUINT64(&MF_MT_FRAME_RATE, frame_rate)?;
            out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, aspect)?;
        }
        // SAFETY: Adds the H.264 video stream and returns its stream index.
        let stream_index = unsafe { writer.AddStream(&out_type) }?;

        // SAFETY: Configures the top-down BGRA32 (RGB32) uncompressed input media type.
        let in_type = unsafe { MFCreateMediaType() }?;
        let stride = params.width.saturating_mul(4);
        // SAFETY: Populates RGB32 attributes on our owned input IMFMediaType.
        unsafe {
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            in_type.SetUINT64(&MF_MT_FRAME_SIZE, frame_size)?;
            in_type.SetUINT64(&MF_MT_FRAME_RATE, frame_rate)?;
            in_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, aspect)?;
            in_type.SetUINT32(&MF_MT_DEFAULT_STRIDE, stride)?;
        }
        // SAFETY: Registers the input media type for automatic Color Converter + H.264 MFT.
        unsafe { writer.SetInputMediaType(stream_index, &in_type, None) }?;
        // SAFETY: Transitions the sink writer into active writing state.
        unsafe { writer.BeginWriting() }?;

        Ok(Self {
            writer,
            stream_index,
            width: params.width,
            height: params.height,
            finalized: false,
            _session: session,
        })
    }

    pub(super) fn write_bgra_frame(
        &self,
        bgra: &[u8],
        sample_time_100ns: i64,
        duration_100ns: i64,
    ) -> Result<()> {
        let byte_len = self
            .width
            .checked_mul(self.height)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| Error::new(E_FAIL, "Frame byte size overflow"))?;
        if bgra.len() < byte_len as usize {
            return Err(Error::new(E_FAIL, "BGRA buffer shorter than frame size"));
        }

        // SAFETY: Allocates a Media Foundation memory buffer of `byte_len` bytes.
        let buffer = unsafe { MFCreateMemoryBuffer(byte_len) }?;
        let mut dst_ptr = std::ptr::null_mut();
        // SAFETY: Locks the newly created buffer for sequential write access.
        unsafe { buffer.Lock(&mut dst_ptr, None, None) }?;
        if dst_ptr.is_null() {
            // SAFETY: Unlocks buffer on unexpected null pointer.
            let _ = unsafe { buffer.Unlock() };
            return Err(Error::new(E_FAIL, "IMFMediaBuffer::Lock returned null"));
        }
        // SAFETY: `dst_ptr` points to `byte_len` writable bytes and `bgra` has at least `byte_len`.
        unsafe {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), dst_ptr, byte_len as usize);
            buffer.Unlock()?;
            buffer.SetCurrentLength(byte_len)?;
        }

        // SAFETY: Creates an IMFSample, attaches the buffer, sets timestamps, and writes it.
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(sample_time_100ns)?;
            sample.SetSampleDuration(duration_100ns)?;
            self.writer.WriteSample(self.stream_index, &sample)
        }
    }

    pub(super) fn finalize(mut self) -> Result<()> {
        self.finalized = true;
        // SAFETY: Finalizes the MP4 container and flushes pending H.264 frames.
        unsafe { self.writer.Finalize() }
    }
}

fn pack_u64(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

fn wide_path(path: &Path) -> Result<Vec<u16>> {
    to_wide_nul(path.as_os_str())
}
