use pinlet_core::image::CpuImage;

pub trait ClipboardService {
    /// Publishes the image on the UI thread. Returns a diagnostic if the clipboard cannot be opened or written.
    fn set_image(&mut self, img: &CpuImage) -> Result<(), String>;
    fn get_text(&mut self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set_text(&mut self, _: &str) -> Result<(), String> {
        Err("Text clipboard is unavailable".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ImageClipboard;

    impl ClipboardService for ImageClipboard {
        fn set_image(&mut self, _: &CpuImage) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn existing_clipboard_backend_defaults_to_no_text() {
        assert_eq!(ImageClipboard.get_text(), Ok(None));
    }
}
