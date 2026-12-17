use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use pinlet_core::{
    geometry::{PhysPoint, ScreenRect},
    web::{
        input_mode::WebInputMode,
        portal::{compute, compute_locked_visual, PortalGeometry, PortalInput},
        ClipStrategy, CssRect, SourceViewport,
    },
    widget::{Interaction, WidgetState},
};
use pinlet_platform::{web::GeometryCommit, EventSink, WidgetPatch};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller3;
use windows::{
    core::{Error, Result, PCWSTR},
    Win32::{
        Foundation::{ERROR_INVALID_WINDOW_HANDLE, E_INVALIDARG, HWND},
        UI::WindowsAndMessaging::{
            SetWindowTextW, CS_DBLCLKS, WS_CLIPCHILDREN, WS_EX_NOACTIVATE,
            WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME,
        },
    },
};

use crate::{
    gfx::GfxDevice,
    overlay::widget_window::{
        disable_click_through, enable_click_through, enable_system_corners, place_initial_frame,
        set_frame, show, window_frame, ClickThroughBackend,
    },
    runtime::dpi::window_dpi,
    win_util::{
        raii::OwnedHwnd,
        set_window_always_on_top,
        wndclass::{WindowClass, WindowOptions},
        wstr::to_wide_nul,
    },
};

use super::{
    chrome_render::{self, Glow},
    composition::WebComposition,
    portal_apply,
    window_proc::Procedure,
    window_proc_interactive::InteractiveInput,
};

static CLASS: WindowClass = WindowClass::new("PinletWebWidget", CS_DBLCLKS)
    .with_app_icon()
    .with_capture_affinity();

pub(super) struct WebWidgetWindow {
    pub view: Rc<RefCell<WindowView>>,
    hwnd: Rc<OwnedHwnd>,
    click_through: Cell<Option<ClickThroughBackend>>,
}

pub(super) struct WindowView {
    pub state: WidgetState,
    pub viewport: SourceViewport,
    pub region: CssRect,
    pub geometry: PortalGeometry,
    pub committed_k: f32,
    viewport_applied: Option<portal_apply::ControllerLayout>,
    pub(crate) dpi: u32,
    pub composition: Option<WebComposition>,
    pub input_channel: Option<Rc<InteractiveInput>>,
    pub glow: Glow,
    pub last_hover_at: Option<Instant>,
    pub last_activated_seq: u64,
    pub context_anchor: Option<PhysPoint>,
    pub final_drag: bool,
    pub loading: bool,
    pub hovered: bool,
    system_corners: bool,
}

impl WebWidgetWindow {
    pub fn create(
        state: WidgetState,
        gfx: Arc<GfxDevice>,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self> {
        let clip = state
            .web_clip()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        let viewport = clip.viewport;
        let region = clip.region;
        let input = PortalInput {
            viewport,
            region,
            client: state.frame.size(),
            strategy: ClipStrategy::VisualOffset,
            live: false,
            committed_k: None,
        };
        let geometry = compute(&input);
        let frame = state.frame;
        let topmost = state.always_on_top;
        let interaction = state.interaction;
        let view = Rc::new(RefCell::new(WindowView {
            state,
            viewport,
            region,
            geometry,
            committed_k: geometry.render_k,
            viewport_applied: None,
            dpi: 96,
            composition: None,
            input_channel: None,
            glow: Glow::default(),
            last_hover_at: None,
            last_activated_seq: 0,
            context_anchor: None,
            final_drag: false,
            loading: true,
            hovered: false,
            system_corners: false,
        }));
        let title = view.borrow().state.title.clone();
        let id = view.borrow().state.id;
        let mut extended_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
        if topmost {
            extended_style |= WS_EX_TOPMOST;
        }
        let hwnd = Rc::new(CLASS.create(
            WindowOptions {
                title: &title,
                frame,
                style: WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN,
                extended_style,
                owner: None,
            },
            Procedure::new(id, Rc::downgrade(&view), sink),
        )?);
        let window = Self {
            view,
            hwnd,
            click_through: Cell::new(None),
        };
        let handle = window.handle()?;
        place_initial_frame(handle, frame)?;
        {
            let mut view = window.view.borrow_mut();
            view.system_corners = enable_system_corners(handle);
            view.dpi = window_dpi(handle).unwrap_or(96);
            let composition = WebComposition::new(Rc::clone(&window.hwnd), gfx, frame.size())?;
            composition.opacity(view.state.opacity)?;
            view.composition = Some(composition);
            view.update_geometry(None, frame, GeometryCommit::Final)?;
            view.redraw()?;
        }
        window.interaction(interaction)?;
        Ok(window)
    }

    pub fn handle(&self) -> Result<HWND> {
        self.hwnd
            .as_raw()
            .ok_or_else(|| Error::from_hresult(ERROR_INVALID_WINDOW_HANDLE.to_hresult()))
    }

    pub fn frame(&self) -> ScreenRect {
        self.handle()
            .and_then(window_frame)
            .unwrap_or_else(|_| self.view.borrow().state.frame)
    }

    pub fn place(&self, frame: ScreenRect) -> Result<()> {
        if self.frame() != frame {
            set_frame(self.handle()?, frame)?;
        }
        Ok(())
    }

    pub fn show(&self, visible: bool) -> Result<()> {
        show(self.handle()?, visible);
        Ok(())
    }

    pub fn interaction(&self, interaction: Interaction) -> Result<()> {
        let hwnd = self.handle()?;
        let backend = match (self.click_through.get(), interaction) {
            (None, Interaction::ClickThrough) => Some(enable_click_through(hwnd)?),
            (Some(backend), Interaction::Normal | Interaction::Locked) => {
                disable_click_through(hwnd, backend)?;
                None
            }
            (backend, _) => backend,
        };
        self.click_through.set(backend);
        let mut view = self.view.borrow_mut();
        view.state.interaction = interaction;
        if interaction == Interaction::ClickThrough && view.hovered {
            view.hovered = false;
            view.redraw()?;
        }
        Ok(())
    }

    pub fn patch(&self, patch: WidgetPatch) -> Result<()> {
        let hwnd = self.handle()?;
        if let Some(frame) = patch.frame {
            self.place(frame)?;
        }
        if let Some(topmost) = patch.always_on_top {
            set_window_always_on_top(hwnd, topmost)?;
        }
        if let Some(interaction) = patch.interaction {
            self.interaction(interaction)?;
        }
        if let Some(title) = &patch.title {
            let title = to_wide_nul(title.replace('\0', "�"))?;
            // SAFETY: The window is live and the terminated text is valid for this synchronous call.
            unsafe { SetWindowTextW(hwnd, PCWSTR(title.as_ptr())) }?;
        }
        let mut view = self.view.borrow_mut();
        if let Some(value) = patch.opacity {
            if let Some(composition) = &view.composition {
                composition.opacity(value)?;
            }
            view.state.opacity = value;
        }
        view.state.always_on_top = patch.always_on_top.unwrap_or(view.state.always_on_top);
        view.state.lock_aspect = patch.lock_aspect.unwrap_or(view.state.lock_aspect);
        view.state.visible = patch.visible.unwrap_or(view.state.visible);
        if let Some(title) = patch.title {
            view.state.title = title;
        }
        if let Some(health) = patch.health.filter(|health| *health != view.state.health) {
            view.state.health = health;
            view.redraw()?;
        }
        Ok(())
    }
}

impl WindowView {
    fn controller_bounds(&self, geometry: &PortalGeometry) -> portal_apply::ControllerLayout {
        let mode = self
            .input_channel
            .as_ref()
            .map_or(WebInputMode::Pin, |input| input.mode.get());
        portal_apply::controller_layout(self.viewport, geometry, mode, self.dpi as f32 / 96.0)
    }

    pub fn zoom_factor(&self) -> f64 {
        self.controller_bounds(&self.geometry).zoom
    }

    pub fn viewport_is_applied(&self, geometry: &PortalGeometry) -> bool {
        self.viewport_applied == Some(self.controller_bounds(geometry))
    }

    pub fn input(&self, frame: ScreenRect, live: bool) -> PortalInput {
        PortalInput {
            viewport: self.viewport,
            region: self.region,
            client: frame.size(),
            strategy: ClipStrategy::VisualOffset,
            live,
            committed_k: Some(self.committed_k),
        }
    }

    pub fn update_geometry(
        &mut self,
        controller: Option<&ICoreWebView2Controller3>,
        frame: ScreenRect,
        commit: GeometryCommit,
    ) -> Result<()> {
        // Lock WebView2 logical viewport & ZoomFactor permanently; scale via DirectComposition Visual only.
        let geometry =
            compute_locked_visual(self.viewport, self.region, frame.size(), self.committed_k);
        let radius = if self.system_corners {
            0.0
        } else {
            self.dpi as f32 / 24.0
        };
        let changed = geometry != self.geometry;
        let resize = self.state.frame.size() != frame.size();
        let desired = self.controller_bounds(&geometry);
        self.state.frame = frame;
        if let Some(composition) = &mut self.composition {
            if changed || commit == GeometryCommit::Final {
                let bounds = (self.viewport_applied != Some(desired)).then_some(desired);
                portal_apply::apply(composition, controller, &geometry, bounds, commit, radius)?;
                if controller.is_some() && commit == GeometryCommit::Final {
                    self.viewport_applied = Some(desired);
                }
            }
            if resize {
                composition.chrome.resize(frame.size())?;
            }
        }
        let badge_changed = geometry.degrade != self.geometry.degrade;
        self.geometry = geometry;
        if resize || badge_changed {
            self.redraw()?;
        }
        Ok(())
    }

    pub fn refresh_corner_radius(&self) -> Result<()> {
        if let Some(composition) = &self.composition {
            let radius = if self.system_corners {
                0.0
            } else {
                self.dpi as f32 / 24.0
            };
            composition.clip(self.state.frame.size(), radius)?;
            composition.commit()?;
        }
        Ok(())
    }

    pub fn redraw(&mut self) -> Result<()> {
        if let Some(composition) = &mut self.composition {
            let chrome = chrome_render::ChromeState {
                hovered: self.hovered,
                loading: self.loading,
                health: &self.state.health,
                degrade: self.geometry.degrade,
                glow: self.glow.color_at(Instant::now()),
            };
            chrome_render::draw(&mut composition.chrome, &chrome)?;
        }
        Ok(())
    }
}
