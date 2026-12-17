use crate::{
    geometry::{PhysPoint, PhysSize, ScreenRect},
    hotkey::Modifiers,
};

use super::{
    clip::{finite_or, MIN_REGION},
    CssRect, WebClipSpec,
};

/// Computes the centered 82% floating workbench frame inside `work_area`.
pub fn workbench_frame(work_area: ScreenRect) -> ScreenRect {
    if work_area.is_empty() {
        return work_area;
    }
    let target_w = (f64::from(work_area.w) * 0.82).round() as u32;
    let target_h = (f64::from(work_area.h) * 0.82).round() as u32;
    let w = target_w.clamp(work_area.w.min(640), work_area.w);
    let h = target_h.clamp(work_area.h.min(420), work_area.h);
    let x = work_area.x.saturating_add(((work_area.w - w) / 2) as i32);
    let y = work_area.y.saturating_add(((work_area.h - h) / 2) as i32);
    ScreenRect::new(x, y, w, h)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PickerPhase {
    Loading,
    Browse,
    Select {
        anchor: Option<PhysPoint>,
        current: PhysPoint,
    },
    Committing,
    Done,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PickerGeometry {
    pub toolbar_h: u32,
    pub viewport_origin: PhysPoint,
    pub viewport_phys: PhysSize,
    pub monitor_scale: f32,
}

impl PickerGeometry {
    pub fn viewport_css(&self) -> (u32, u32) {
        let m = self.scale();
        (
            (self.viewport_phys.w as f32 / m).floor() as u32,
            (self.viewport_phys.h as f32 / m).floor() as u32,
        )
    }

    pub fn selection_to_css(&self, sel: ScreenRect) -> CssRect {
        let sel = sel.intersect(&self.viewport_bounds());
        let Some(rect) = sel else {
            return CssRect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            };
        };
        let (vw, vh) = self.viewport_css();
        let local = rect.to_local(self.viewport_origin);
        let m = self.scale();
        let x = (local.x as f32 / m).min(vw as f32);
        let y = (local.y as f32 / m).min(vh as f32);
        CssRect {
            x,
            y,
            w: (local.w as f32 / m).min(vw as f32 - x),
            h: (local.h as f32 / m).min(vh as f32 - y),
        }
    }

    pub fn selection_to_screen(&self, sel: ScreenRect, work_origin: PhysPoint) -> ScreenRect {
        sel.translate(work_origin.x, work_origin.y)
    }

    fn scale(&self) -> f32 {
        finite_or(self.monitor_scale, 1.0).clamp(0.25, 8.0)
    }

    fn viewport_bounds(&self) -> ScreenRect {
        ScreenRect::new(
            self.viewport_origin.x,
            self.viewport_origin.y,
            self.viewport_phys.w,
            self.viewport_phys.h,
        )
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PickerStep {
    Stay,
    Commit(ScreenRect),
    Reset,
}

pub struct PickerMachine {
    phase: PickerPhase,
    geometry: PickerGeometry,
    modifiers: Modifiers,
    is_muted: bool,
    always_on_top: bool,
}

impl PickerMachine {
    pub fn new(geometry: PickerGeometry) -> Self {
        Self {
            phase: PickerPhase::Loading,
            geometry,
            modifiers: Modifiers::empty(),
            is_muted: false,
            always_on_top: true,
        }
    }

    pub fn is_muted(&self) -> bool {
        self.is_muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.is_muted = muted;
    }

    pub fn always_on_top(&self) -> bool {
        self.always_on_top
    }

    pub fn set_always_on_top(&mut self, always_on_top: bool) {
        self.always_on_top = always_on_top;
    }

    pub fn toggle_always_on_top(&mut self) -> bool {
        self.always_on_top = !self.always_on_top;
        self.always_on_top
    }

    pub fn phase(&self) -> PickerPhase {
        self.phase
    }

    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    pub fn on_nav_done(&mut self) {
        if self.phase == PickerPhase::Loading {
            self.phase = PickerPhase::Browse;
        }
    }

    pub fn on_select_clicked(&mut self) {
        if self.phase == PickerPhase::Browse {
            self.reset_selection();
        }
    }

    pub fn on_pointer_down(&mut self, p: PhysPoint) {
        if matches!(self.phase, PickerPhase::Select { anchor: None, .. })
            && self.geometry.viewport_bounds().contains_point(p)
        {
            self.phase = PickerPhase::Select {
                anchor: Some(p),
                current: p,
            };
        }
    }

    pub fn on_pointer_move(&mut self, p: PhysPoint) {
        if let PickerPhase::Select { current, .. } = &mut self.phase {
            let rect = self.geometry.viewport_bounds();
            *current = PhysPoint {
                x: p.x
                    .clamp(rect.x, rect.right().min(i64::from(i32::MAX)) as i32),
                y: p.y
                    .clamp(rect.y, rect.bottom().min(i64::from(i32::MAX)) as i32),
            };
        }
    }

    pub fn on_pointer_up(&mut self, mods: Modifiers) -> PickerStep {
        let PickerPhase::Select {
            anchor: Some(anchor),
            current,
        } = self.phase
        else {
            return PickerStep::Stay;
        };
        let selection = ScreenRect::from_corners(anchor, current);
        let css = self.geometry.selection_to_css(selection);
        if css.w < MIN_REGION || css.h < MIN_REGION {
            self.reset_selection();
            return PickerStep::Reset;
        }
        self.modifiers = mods;
        self.phase = PickerPhase::Committing;
        PickerStep::Commit(selection)
    }

    pub fn on_cancel(&mut self) {
        self.phase = PickerPhase::Done;
        self.modifiers = Modifiers::empty();
    }

    pub fn on_capture_lost(&mut self) {
        if matches!(
            self.phase,
            PickerPhase::Select {
                anchor: Some(_),
                ..
            }
        ) {
            self.reset_selection();
        }
    }

    fn reset_selection(&mut self) {
        self.phase = PickerPhase::Select {
            anchor: None,
            current: self.geometry.viewport_origin,
        };
    }
}

/// Opaque handle owned by the platform's pending picker handoffs.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct HandoffToken(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub enum PickerOutcome {
    Completed {
        clip: Box<WebClipSpec>,
        frame: ScreenRect,
        k0: f32,
        handoff: Option<HandoffToken>,
        modifiers: Modifiers,
    },
    Cancelled,
    Failed(String),
}
