use std::{
    io::{self, Read},
    rc::Rc,
    sync::Arc,
};

use pinlet_core::{
    export::encode_png::decode_web_preview_png, geometry::PhysSize, image::CpuImage,
};
use pinlet_platform::EventSink;
use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
    },
};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::E_OUTOFMEMORY,
        System::Com::{IStream, STREAM_SEEK_SET},
        UI::Shell::SHCreateMemStream,
    },
};

use super::callbacks::Reply;

pub(super) struct Preview {
    pub request_id: u64,
    size: PhysSize,
    stream: IStream,
    result: Rc<Reply<Result<()>>>,
}

impl Preview {
    pub fn start(
        web: &ICoreWebView2,
        request_id: u64,
        size: PhysSize,
        sink: &Arc<dyn EventSink>,
    ) -> Result<Self> {
        let result = Reply::new(sink);
        let weak = Rc::downgrade(&result);
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |status| {
            if let Some(result) = weak.upgrade() {
                result.complete(status);
            }
            Ok(())
        }));
        // SAFETY: This creates a new, empty IStream owned by the caller.
        let stream =
            unsafe { SHCreateMemStream(None) }.ok_or_else(|| Error::from_hresult(E_OUTOFMEMORY))?;
        // SAFETY: The stream and handler are live and WebView2 retains them until capture completes.
        unsafe {
            web.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
        }?;
        Ok(Self {
            request_id,
            size,
            stream,
            result,
        })
    }

    pub fn poll(&self) -> Option<std::result::Result<Box<CpuImage>, String>> {
        Some(
            self.result
                .take()?
                .map_err(|_| "Could not capture the web preview".to_owned())
                .and_then(|()| {
                    // SAFETY: The completed capture has finished writing to this owned stream.
                    unsafe { self.stream.Seek(0, STREAM_SEEK_SET, None) }
                        .map_err(|_| "Could not read the web preview")?;
                    decode_web_preview_png(StreamReader(&self.stream), self.size)
                        .map(Box::new)
                        .map_err(|_| "Could not decode the web preview".to_owned())
                }),
        )
    }
}

struct StreamReader<'a>(&'a IStream);

impl Read for StreamReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let len = buffer.len().min(u32::MAX as usize) as u32;
        let mut read = 0;
        // SAFETY: The slice supplies at least len writable bytes and the count pointer is live.
        unsafe {
            self.0
                .Read(buffer.as_mut_ptr().cast(), len, Some(&mut read))
        }
        .ok()
        .map_err(io::Error::other)?;
        Ok(read as usize)
    }
}
