use thiserror::Error;

pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Error)]
pub enum FrameError {
    #[error("empty frame")]
    Empty,
    #[error("frame exceeds 1 MiB")]
    TooLarge,
}

pub struct FrameDecoder {
    limit: usize,
    header: [u8; 4],
    header_len: usize,
    expected: usize,
    payload: Vec<u8>,
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::with_limit(MAX_FRAME_BYTES)
    }
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_limit(limit: usize) -> Self {
        Self {
            limit: limit.min(MAX_FRAME_BYTES),
            header: [0; 4],
            header_len: 0,
            expected: 0,
            payload: Vec::new(),
        }
    }

    pub fn has_partial_frame(&self) -> bool {
        self.header_len != 0 || self.expected != 0
    }

    pub fn push(&mut self, mut bytes: &[u8]) -> Vec<Result<Vec<u8>, FrameError>> {
        let mut frames = Vec::new();
        while !bytes.is_empty() {
            if self.expected == 0 {
                let to_read = (4 - self.header_len).min(bytes.len());
                let end = self.header_len + to_read;
                self.header[self.header_len..end].copy_from_slice(&bytes[..to_read]);
                self.header_len = end;
                bytes = &bytes[to_read..];
                if self.header_len < 4 {
                    break;
                }
                self.header_len = 0;
                let length = u32::from_le_bytes(self.header) as usize;
                if let Err(error) = check_length(length, self.limit) {
                    // There is no delimiter that could safely resynchronize this chunk.
                    frames.push(Err(error));
                    break;
                }
                self.expected = length;
                self.payload.reserve_exact(length);
            }
            let to_read = (self.expected - self.payload.len()).min(bytes.len());
            self.payload.extend_from_slice(&bytes[..to_read]);
            bytes = &bytes[to_read..];
            if self.payload.len() == self.expected {
                self.expected = 0;
                frames.push(Ok(std::mem::take(&mut self.payload)));
            }
        }
        frames
    }
}

impl Drop for FrameDecoder {
    fn drop(&mut self) {
        self.payload.fill(0);
        std::hint::black_box(&self.payload);
    }
}

pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    check_length(payload.len(), MAX_FRAME_BYTES)?;
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

fn check_length(length: usize, limit: usize) -> Result<(), FrameError> {
    if length == 0 {
        Err(FrameError::Empty)
    } else if length > limit {
        Err(FrameError::TooLarge)
    } else {
        Ok(())
    }
}
