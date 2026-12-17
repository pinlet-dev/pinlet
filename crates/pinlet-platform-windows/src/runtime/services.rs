use std::{cell::RefCell, rc::Rc};

use pinlet_core::hotkey::{HotkeyAction, HotkeySpec};
use pinlet_platform::{GlobalHotkeyManager, HotkeyError, ToastKind, TrayMenuModel, TrayService};

use crate::{hotkey::WindowsHotkeys, tray::WindowsTray};

/// Connects the native message dispatcher and the HAL to the same UI-thread services.
pub(super) struct Shared<T>(pub Rc<RefCell<T>>);

impl<T> Shared<T> {
    pub(super) fn new(service: T) -> Self {
        Self(Rc::new(RefCell::new(service)))
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl GlobalHotkeyManager for Shared<WindowsHotkeys> {
    fn register(&mut self, action: HotkeyAction, spec: HotkeySpec) -> Result<(), HotkeyError> {
        self.0.borrow_mut().register(action, spec)
    }

    fn unregister(&mut self, action: HotkeyAction) {
        self.0.borrow_mut().unregister(action);
    }

    fn unregister_all(&mut self) {
        self.0.borrow_mut().unregister_all();
    }

    fn probe(&mut self, spec: HotkeySpec) -> Result<(), HotkeyError> {
        self.0.borrow_mut().probe(spec)
    }

    fn register_temporary_escape(&mut self) -> Result<(), HotkeyError> {
        self.0.borrow_mut().register_temporary_escape()
    }

    fn unregister_temporary_escape(&mut self) {
        self.0.borrow_mut().unregister_temporary_escape();
    }
}

impl TrayService for Shared<WindowsTray> {
    fn set_web_modes(
        &mut self,
        widgets: std::collections::HashSet<pinlet_core::widget::WidgetId>,
        interactive: Option<pinlet_core::widget::WidgetId>,
    ) {
        self.0.borrow_mut().set_web_modes(widgets, interactive);
    }

    fn set_dormant_web_widgets(
        &mut self,
        ids: std::collections::HashSet<pinlet_core::widget::WidgetId>,
    ) {
        self.0.borrow_mut().set_dormant_web_widgets(ids);
    }

    fn install(&mut self, model: &TrayMenuModel) -> Result<(), String> {
        self.0.borrow_mut().install(model)
    }

    fn update(&mut self, model: &TrayMenuModel) {
        self.0.borrow_mut().update(model);
    }

    fn toast(&mut self, kind: ToastKind, text: &str) {
        self.0.borrow_mut().toast(kind, text);
    }

    fn remove(&mut self) {
        self.0.borrow_mut().remove();
    }
}
