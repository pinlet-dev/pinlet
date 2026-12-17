//! Executor helpers for static screen magnification, annotation, and snapshot pinning.

use std::sync::Arc;

use pinlet_core::{
    config::AppConfig,
    geometry::{MonitorId, ScreenRect},
    image::CpuImage,
    widget::WidgetState,
};
use pinlet_platform::{overlay::WidgetWindowSpec, Platform};
use pinlet_platform_windows::{gfx::GfxDevice, runtime::memtrim};

use crate::export_worker::Publish;

use super::Executor;

impl Executor<'_> {
    pub(super) fn begin_screen_annotate(
        &self,
        config: &AppConfig,
        platform: &mut Platform,
    ) -> Result<(), String> {
        let desktop = platform
            .capturer
            .enumerate_monitors()
            .map_err(|error| error.to_string())?;
        let _device = GfxDevice::acquire()
            .map_err(|error| format!("Could not start screen annotate graphics: {error}"))?;
        let frozen = platform
            .capturer
            .capture_all_monitors_once()
            .map_err(|error| error.to_string())?;
        platform
            .hotkeys
            .register_temporary_escape()
            .map_err(|error| format!("Could not register screen annotate Escape: {error}"))?;
        self.overlay
            .begin_screen_annotate(desktop, frozen, config.general.ocr_hold_modifier)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(super) fn close_screen_annotate(&self, platform: &mut Platform) {
        self.overlay.cancel_screen_annotate();
        platform.hotkeys.unregister_temporary_escape();
        if let Err(error) = memtrim::trim() {
            tracing::warn!(%error, "Could not trim after screen annotate");
        }
    }

    pub(super) fn begin_scroll_capture(
        &self,
        monitor: MonitorId,
        rect: ScreenRect,
        accent: [u8; 3],
        platform: &mut Platform,
    ) -> Result<(), String> {
        let desktop = platform
            .capturer
            .enumerate_monitors()
            .map_err(|error| error.to_string())?;
        let info = desktop
            .get(monitor)
            .or_else(|| desktop.primary())
            .cloned()
            .ok_or_else(|| "No display available for scroll capture".to_owned())?;
        platform
            .hotkeys
            .register_temporary_escape()
            .map_err(|error| format!("Could not register scroll capture Escape: {error}"))?;
        self.overlay
            .begin_scroll_capture(info, rect, accent)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(super) fn close_scroll_capture(&self, platform: &mut Platform) {
        self.overlay.cancel_scroll_capture();
        platform.hotkeys.unregister_temporary_escape();
        if let Err(error) = memtrim::trim() {
            tracing::warn!(%error, "Could not trim after scroll capture");
        }
    }

    pub(super) fn create_snapshot_widget(
        &mut self,
        state: WidgetState,
        image: CpuImage,
        config: &AppConfig,
        platform: &mut Platform,
    ) -> Result<(), String> {
        let id = state.id;
        let cached = Arc::new(image.clone());
        platform
            .overlay
            .create_widget(WidgetWindowSpec {
                state,
                initial_image: Some(image),
                wheel_opacity_step: config.widget.wheel_opacity_step,
            })
            .map_err(|error| error.to_string())?;
        tracing::info!(%id, "Pinned annotated snapshot widget");
        self.persistence
            .cache_snapshot(&self.io.0, id, cached, Publish::New);
        Ok(())
    }
}
