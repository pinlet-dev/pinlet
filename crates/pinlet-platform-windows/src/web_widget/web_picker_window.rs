use std::{
    cell::RefCell,
    mem::size_of_val,
    ptr,
    rc::{Rc, Weak},
    sync::Arc,
};

use pinlet_core::{
    controller::{AppEvent, WebEvent},
    geometry::{PhysPoint, PhysSize, ScreenRect},
    hotkey::Modifiers,
    web::{
        picker::{workbench_frame, PickerGeometry, PickerMachine, PickerPhase, PickerStep},
        portal::PortalGeometry,
        CssPoint, WebUrl,
    },
};
use pinlet_platform::{web::WebPickRequest, EventSink};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{COLORREF, E_INVALIDARG, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_ESCAPE, VK_F5,
                VK_SHIFT,
            },
            WindowsAndMessaging::*,
        },
    },
};

use crate::{
    gfx::GfxDevice,
    runtime::dpi::dip_to_px,
    system::os_version::windows_build,
    win_util::{
        lparam::{get_x_lparam, get_y_lparam, loword},
        raii::OwnedHwnd,
        set_window_always_on_top,
        wndclass::{WindowClass, WindowOptions, WindowProcedure},
    },
};

use super::{
    composition::WebComposition,
    focus,
    picker_address_bar::{AddressBarConfig, PickerAddressBar},
    web_picker_render::{self, ToolbarAction, TOOLBAR_HEIGHT_DIP, WORKBENCH_CORNER_DIP},
    window_proc_interactive::InteractiveInput,
};

static CLASS: WindowClass = WindowClass::new("PinletWebPicker", CS_DBLCLKS)
    .with_app_icon()
    .with_capture_affinity();

#[derive(Clone)]
pub(super) enum PickerAction {
    Back,
    Reload,
    ToggleAlwaysOnTop,
    Cancel,
    NavigateUrl(WebUrl),
    SubmitStartQuery(String),
    Commit(ScreenRect, Modifiers),
}

pub(super) struct PickerWindow {
    pub hwnd: Rc<OwnedHwnd>,
    pub view: Rc<RefCell<PickerView>>,
    pub work: ScreenRect,
    address_bar: Option<PickerAddressBar>,
}

pub(super) struct PickerView {
    pub machine: PickerMachine,
    pub geometry: PickerGeometry,
    pub composition: Option<WebComposition>,
    pub input: Option<Rc<InteractiveInput>>,
    pub action: Option<PickerAction>,
    pub show_navigation_bar: bool,
    accent: [u8; 3],
    pointer: PhysPoint,
}

impl PickerWindow {
    pub fn create(
        req: &WebPickRequest,
        gfx: Arc<GfxDevice>,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self> {
        let work = workbench_frame(req.monitor.work_area);
        let toolbar_h = dip_to_px(TOOLBAR_HEIGHT_DIP, req.monitor.dpi);
        if work.h <= toolbar_h || work.w < 200 {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let geometry = PickerGeometry {
            toolbar_h,
            viewport_origin: PhysPoint {
                x: 0,
                y: toolbar_h as i32,
            },
            viewport_phys: PhysSize::new(work.w, work.h - toolbar_h),
            monitor_scale: req.monitor.scale,
        };
        let show_navigation_bar = req.url.is_some();
        let mut machine = PickerMachine::new(geometry);
        machine.set_muted(req.is_muted);
        machine.set_always_on_top(req.always_on_top);
        let view = Rc::new(RefCell::new(PickerView {
            machine,
            geometry,
            composition: None,
            input: None,
            action: None,
            show_navigation_bar,
            accent: req.accent,
            pointer: PhysPoint { x: -1, y: -1 },
        }));
        let mut extended_style = WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP;
        if req.always_on_top {
            extended_style |= WS_EX_TOPMOST;
        }
        let hwnd = Rc::new(CLASS.create(
            WindowOptions {
                title: crate::system::locale::strings().picker_title,
                frame: work,
                style: WS_POPUP | WS_CLIPCHILDREN,
                extended_style,
                owner: None,
            },
            Procedure {
                view: Rc::downgrade(&view),
                sink: Arc::clone(&sink),
                toolbar_down: None,
            },
        )?);
        let handle = hwnd
            .as_raw()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        let system_corners = enable_workbench_corners(handle);
        let composition = WebComposition::new(Rc::clone(&hwnd), gfx, work.size())?;
        composition.offset(geometry.viewport_origin)?;
        if system_corners {
            composition.clip_area(viewport(geometry), 0.0)?;
        } else {
            composition.clip_area_bottom_rounded(
                viewport(geometry),
                WORKBENCH_CORNER_DIP * req.monitor.scale,
            )?;
        }
        composition.commit()?;
        view.borrow_mut().composition = Some(composition);
        view.borrow_mut().redraw()?;
        // SAFETY: The picker is an explicitly requested live popup on this UI thread.
        unsafe {
            let _ = ShowWindow(handle, SW_SHOW);
        }
        let _ = focus::request_foreground(handle);
        let address_bar = web_picker_render::address_bar_screen_rect(work, req.monitor.scale)
            .and_then(|bar_rect| {
                PickerAddressBar::create(
                    AddressBarConfig {
                        owner: handle,
                        frame: bar_rect,
                        dpi: req.monitor.dpi,
                        initial_url: req.url.as_ref().map(WebUrl::as_str),
                        initially_visible: show_navigation_bar,
                        always_on_top: req.always_on_top,
                    },
                    Rc::downgrade(&view),
                    sink,
                )
                .ok()
            });
        Ok(Self {
            hwnd,
            view,
            work,
            address_bar,
        })
    }

    pub fn set_address_url(&self, url: &str) {
        if let Some(bar) = &self.address_bar {
            bar.set_text(url);
        }
    }

    pub fn reveal_navigation_bar(&self) -> Result<()> {
        let changed = {
            let mut view = self.view.borrow_mut();
            let was = view.show_navigation_bar;
            view.show_navigation_bar = true;
            if !was {
                view.redraw()?;
            }
            !was
        };
        if changed {
            self.sync_address_bar_visibility();
        }
        Ok(())
    }

    pub fn sync_address_bar_visibility(&self) {
        let view = self.view.borrow();
        let show = view.show_navigation_bar
            && matches!(
                view.machine.phase(),
                PickerPhase::Loading | PickerPhase::Browse
            );
        drop(view);
        if let Some(bar) = &self.address_bar {
            bar.set_visible(show);
        }
    }

    pub fn handle(&self) -> Result<HWND> {
        self.hwnd
            .as_raw()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))
    }

    pub fn toggle_always_on_top(&self) -> Result<()> {
        let next = self.view.borrow_mut().machine.toggle_always_on_top();
        let handle = self.handle()?;
        if next {
            set_window_always_on_top(handle, true)?;
            if let Some(bar) = &self.address_bar {
                bar.set_always_on_top(true)?;
            }
        } else {
            if let Some(bar) = &self.address_bar {
                bar.set_always_on_top(false)?;
            }
            set_window_always_on_top(handle, false)?;
        }
        self.view.borrow_mut().redraw()
    }

    pub fn refresh_language(&self) -> Result<()> {
        crate::ui_host::window::set_title(
            self.handle()?,
            crate::system::locale::strings().picker_title,
        )?;
        if let Some(bar) = &self.address_bar {
            bar.refresh_placeholder();
        }
        self.view.borrow_mut().redraw()
    }

    pub fn hide(&self) {
        if let Some(bar) = &self.address_bar {
            bar.set_visible(false);
        }
        if let Ok(hwnd) = self.handle() {
            // SAFETY: The picker owns the live HWND and hides it on its UI thread.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

impl PickerView {
    pub fn redraw(&mut self) -> Result<()> {
        if let Some(composition) = &mut self.composition {
            web_picker_render::draw(
                &mut composition.chrome,
                self.geometry,
                self.machine.phase(),
                self.pointer,
                self.accent,
                self.show_navigation_bar,
                self.machine.always_on_top(),
            )?;
        }
        Ok(())
    }

    pub fn finish_loading(&mut self) -> Result<()> {
        self.machine.on_nav_done();
        self.redraw()
    }
}

fn enable_workbench_corners(hwnd: HWND) -> bool {
    if windows_build().is_ok_and(|build| build >= 22_000) {
        let no_border = COLORREF(DWMWA_COLOR_NONE);
        // SAFETY: Passes one initialized COLORREF to DWMWA_BORDER_COLOR on our live Win11 HWND.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                ptr::from_ref(&no_border).cast(),
                size_of_val(&no_border) as u32,
            )
        };
        let preference = DWMWCP_ROUND;
        // SAFETY: Passes a valid DWM_WINDOW_CORNER_PREFERENCE to our live Win11 HWND.
        if unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                ptr::from_ref(&preference).cast(),
                size_of_val(&preference) as u32,
            )
        }
        .is_ok()
        {
            return true;
        }
    }
    false
}

fn viewport(geometry: PickerGeometry) -> ScreenRect {
    ScreenRect::new(
        geometry.viewport_origin.x,
        geometry.viewport_origin.y,
        geometry.viewport_phys.w,
        geometry.viewport_phys.h,
    )
}

fn input_geometry(geometry: PickerGeometry) -> PortalGeometry {
    PortalGeometry {
        k: geometry.monitor_scale,
        render_k: geometry.monitor_scale,
        visual_scale: 1.0,
        bounds: geometry.viewport_phys,
        offset: geometry.viewport_origin,
        clip: viewport(geometry),
        css_translate: CssPoint { x: 0.0, y: 0.0 },
        zoom_fallback: None,
        degrade: None,
    }
}

struct Procedure {
    view: Weak<RefCell<PickerView>>,
    sink: Arc<dyn EventSink>,
    toolbar_down: Option<ToolbarAction>,
}

impl Procedure {
    fn submit(&self, view: &mut PickerView, action: PickerAction) {
        view.action = Some(action);
        self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
    }

    fn toolbar(
        &mut self,
        hwnd: HWND,
        message: u32,
        point: PhysPoint,
        view: &mut PickerView,
    ) -> bool {
        let hit = web_picker_render::toolbar_hit(
            point,
            view.geometry.viewport_phys.w,
            view.geometry.monitor_scale,
            view.show_navigation_bar,
        );
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => self.toolbar_down = hit,
            WM_LBUTTONUP => {
                match self
                    .toolbar_down
                    .take()
                    .filter(|button| Some(*button) == hit)
                {
                    Some(ToolbarAction::Back) => self.submit(view, PickerAction::Back),
                    Some(ToolbarAction::Reload) => self.submit(view, PickerAction::Reload),
                    Some(ToolbarAction::AlwaysOnTop) => {
                        self.submit(view, PickerAction::ToggleAlwaysOnTop)
                    }
                    Some(ToolbarAction::Cancel) => self.submit(view, PickerAction::Cancel),
                    Some(ToolbarAction::Select)
                        if view.machine.phase() == PickerPhase::Browse
                            && view.show_navigation_bar =>
                    {
                        if let Some(input) = &view.input {
                            input.forward.leave();
                            input.forward.release(hwnd);
                            input.clear_transient_state();
                        }
                        view.machine.on_select_clicked();
                        // SAFETY: Return keyboard focus to the picker during selection.
                        let _ = unsafe { SetFocus(Some(hwnd)) };
                        self.sink.send(AppEvent::Web(WebEvent::PlatformWork));
                    }
                    Some(ToolbarAction::Select) | None => {}
                }
            }
            _ => {}
        }
        let _ = view.redraw();
        true
    }

    fn selection(
        &self,
        hwnd: HWND,
        message: u32,
        point: PhysPoint,
        view: &mut PickerView,
    ) -> Option<LRESULT> {
        match message {
            WM_LBUTTONDOWN => {
                view.machine.on_pointer_down(point);
                // SAFETY: This is the picker initiating a drag on its UI thread.
                unsafe { SetCapture(hwnd) };
            }
            WM_MOUSEMOVE => view.machine.on_pointer_move(point),
            WM_LBUTTONUP => {
                view.machine.on_pointer_move(point);
                // SAFETY: Query Ctrl/Shift on the current input queue and release our drag.
                let modifiers = unsafe {
                    let _ = ReleaseCapture();
                    let mut modifiers = Modifiers::empty();
                    modifiers.set(Modifiers::CTRL, GetKeyState(i32::from(VK_CONTROL.0)) < 0);
                    modifiers.set(Modifiers::SHIFT, GetKeyState(i32::from(VK_SHIFT.0)) < 0);
                    modifiers
                };
                if let PickerStep::Commit(rect) = view.machine.on_pointer_up(modifiers) {
                    self.submit(view, PickerAction::Commit(rect, modifiers));
                }
            }
            WM_CAPTURECHANGED => view.machine.on_capture_lost(),
            WM_RBUTTONUP => self.submit(view, PickerAction::Cancel),
            _ => return None,
        }
        let _ = view.redraw();
        Some(LRESULT(0))
    }
}

impl WindowProcedure for Procedure {
    fn message(
        &mut self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        let view = self.view.upgrade()?;
        let mut view = view.try_borrow_mut().ok()?;
        let point = PhysPoint {
            x: get_x_lparam(lparam),
            y: get_y_lparam(lparam),
        };
        let phase = view.machine.phase();
        match message {
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_CLOSE => {
                self.submit(&mut view, PickerAction::Cancel);
                return Some(LRESULT(0));
            }
            WM_SETFOCUS if phase == PickerPhase::Browse => {
                if let Some(input) = &view.input {
                    input.forward.move_focus();
                }
            }
            WM_KEYDOWN => {
                let action = match wparam.0 {
                    key if key == usize::from(VK_ESCAPE.0)
                        && !view.input.as_ref().is_some_and(|input| {
                            input.ime.get().suppress_escape(std::time::Instant::now())
                        }) =>
                    {
                        Some(PickerAction::Cancel)
                    }
                    key if key == usize::from(VK_F5.0) => Some(PickerAction::Reload),
                    _ => None,
                };
                if let Some(action) = action {
                    self.submit(&mut view, action);
                    return Some(LRESULT(0));
                }
            }
            WM_IME_STARTCOMPOSITION | WM_IME_ENDCOMPOSITION => {
                if let Some(input) = &view.input {
                    input.set_composing(message == WM_IME_STARTCOMPOSITION);
                }
            }
            WM_SETCURSOR
                if loword(lparam.0 as usize) == HTCLIENT as u16
                    && matches!(phase, PickerPhase::Select { .. })
                    && view.pointer.y >= view.geometry.toolbar_h as i32 =>
            {
                // SAFETY: The crosshair is a system-owned cursor.
                if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_CROSS) } {
                    // SAFETY: LoadCursorW returned the live shared system cursor.
                    unsafe { SetCursor(Some(cursor)) };
                    return Some(LRESULT(1));
                }
            }
            _ => {}
        }

        if message == WM_MOUSEMOVE {
            view.pointer = point;
        }
        let dragging = matches!(
            phase,
            PickerPhase::Select {
                anchor: Some(_),
                ..
            }
        );
        let toolbar_message = matches!(
            message,
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP
        );
        if toolbar_message && !dragging && point.y < view.geometry.toolbar_h as i32 {
            if let Some(input) = &view.input {
                input.forward.leave();
            }
            self.toolbar(hwnd, message, point, &mut view);
            return Some(LRESULT(0));
        }
        if matches!(phase, PickerPhase::Select { .. }) {
            return self.selection(hwnd, message, point, &mut view);
        }
        if phase == PickerPhase::Browse && view.pointer.y >= view.geometry.toolbar_h as i32 {
            if matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
                // Ensure clicking back into the page from the address bar moves focus & IME
                // directly into WebView2.
                // SAFETY: Returns focus to our live picker HWND on the UI thread.
                let _ = unsafe { SetFocus(Some(hwnd)) };
            }
            let input = view.input.as_ref()?;
            return input.forward.message(
                hwnd,
                message,
                wparam,
                lparam,
                &input_geometry(view.geometry),
            );
        }
        None
    }
}
