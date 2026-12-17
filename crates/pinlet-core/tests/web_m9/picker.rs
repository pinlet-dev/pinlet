use pinlet_core::{
    geometry::{PhysPoint, PhysSize, ScreenRect},
    hotkey::Modifiers,
    web::{
        picker::{PickerGeometry, PickerMachine, PickerPhase, PickerStep},
        CssRect,
    },
};

fn geometry(m: f32) -> PickerGeometry {
    let toolbar = (36.0 * m).round() as u32;
    PickerGeometry {
        toolbar_h: toolbar,
        viewport_origin: point(0, toolbar as i32),
        viewport_phys: PhysSize::new((800.0 * m) as u32, (600.0 * m) as u32),
        monitor_scale: m,
    }
}

fn point(x: i32, y: i32) -> PhysPoint {
    PhysPoint { x, y }
}

fn browse() -> PickerMachine {
    let mut picker = PickerMachine::new(geometry(1.25));
    picker.on_nav_done();
    picker
}

fn selecting() -> PickerMachine {
    let mut picker = browse();
    picker.on_select_clicked();
    picker
}

#[test]
fn pk01_starts_loading_until_navigation_completes() {
    let mut picker = PickerMachine::new(geometry(1.0));
    picker.on_select_clicked();
    assert_eq!(picker.phase(), PickerPhase::Loading);
    picker.on_nav_done();
    assert_eq!(picker.phase(), PickerPhase::Browse);
}

#[test]
fn pk02_select_clicked_starts_with_no_anchor() {
    let picker = selecting();
    assert_eq!(
        picker.phase(),
        PickerPhase::Select {
            anchor: None,
            current: point(0, 45)
        }
    );
}

#[test]
fn pk03_drag_in_reverse_commits_normalized_rectangle() {
    let mut picker = selecting();
    picker.on_pointer_down(point(60, 105));
    picker.on_pointer_move(point(10, 55));
    assert_eq!(
        picker.on_pointer_up(Modifiers::empty()),
        PickerStep::Commit(ScreenRect::new(10, 55, 50, 50))
    );
    assert_eq!(picker.phase(), PickerPhase::Committing);
}

#[test]
fn pk04_tiny_drag_resets_and_allows_a_second_drag() {
    let mut picker = selecting();
    picker.on_pointer_down(point(10, 55));
    picker.on_pointer_move(point(19, 65));
    assert_eq!(picker.on_pointer_up(Modifiers::empty()), PickerStep::Reset);
    assert!(matches!(
        picker.phase(),
        PickerPhase::Select { anchor: None, .. }
    ));
    picker.on_pointer_down(point(10, 55));
    picker.on_pointer_move(point(20, 65));
    assert!(matches!(
        picker.on_pointer_up(Modifiers::empty()),
        PickerStep::Commit(_)
    ));
}

#[test]
fn pk05_release_without_anchor_stays_in_select() {
    let mut picker = selecting();
    picker.on_pointer_move(point(20, 60));
    assert_eq!(picker.on_pointer_up(Modifiers::CTRL), PickerStep::Stay);
    assert!(picker.modifiers().is_empty());
}

#[test]
fn pk06_toolbar_and_browser_clicks_do_not_start_a_drag() {
    let mut picker = browse();
    picker.on_pointer_down(point(10, 60));
    assert_eq!(picker.phase(), PickerPhase::Browse);
    picker.on_select_clicked();
    picker.on_pointer_down(point(10, 44));
    assert!(matches!(
        picker.phase(),
        PickerPhase::Select { anchor: None, .. }
    ));
}

#[test]
fn pk07_cancel_is_terminal_during_loading_and_browsing() {
    for mut picker in [PickerMachine::new(geometry(1.0)), browse()] {
        picker.on_cancel();
        picker.on_nav_done();
        picker.on_select_clicked();
        assert_eq!(picker.phase(), PickerPhase::Done);
    }
}

#[test]
fn pk08_cancel_clears_all_select_and_commit_phases() {
    for drag in 0..=2 {
        let mut picker = selecting();
        if drag >= 1 {
            picker.on_pointer_down(point(10, 60));
        }
        if drag == 2 {
            picker.on_pointer_move(point(60, 110));
            picker.on_pointer_up(Modifiers::SHIFT);
        }
        picker.on_cancel();
        picker.on_cancel();
        assert_eq!(picker.phase(), PickerPhase::Done);
        assert!(picker.modifiers().is_empty());
    }
}

#[test]
fn pk09_commit_captures_ctrl_and_shift() {
    let mut picker = selecting();
    picker.on_pointer_down(point(10, 60));
    picker.on_pointer_move(point(50, 100));
    let mods = Modifiers::CTRL | Modifiers::SHIFT;
    assert!(matches!(picker.on_pointer_up(mods), PickerStep::Commit(_)));
    assert_eq!(picker.modifiers(), mods);
}

#[test]
fn pk10_duplicate_navigation_and_pointer_events_keep_a_pending_commit() {
    let mut picker = selecting();
    picker.on_pointer_down(point(10, 60));
    picker.on_pointer_move(point(60, 110));
    picker.on_pointer_up(Modifiers::CTRL);
    picker.on_nav_done();
    picker.on_select_clicked();
    picker.on_pointer_down(point(20, 70));
    assert_eq!(picker.on_pointer_up(Modifiers::SHIFT), PickerStep::Stay);
    assert_eq!(picker.phase(), PickerPhase::Committing);
    assert_eq!(picker.modifiers(), Modifiers::CTRL);
}

fn check_mapping(m: f32) {
    let g = geometry(m);
    let x = (40.0 * m) as i32;
    let y = (80.0 * m) as i32 + g.viewport_origin.y;
    let selection = ScreenRect::new(x, y, (120.0 * m) as u32, (80.0 * m) as u32);
    assert_eq!(g.viewport_css(), (800, 600));
    assert_eq!(
        g.selection_to_css(selection),
        CssRect {
            x: 40.0,
            y: 80.0,
            w: 120.0,
            h: 80.0
        }
    );
    assert_eq!(
        g.selection_to_screen(selection, point(-1000, 100)),
        selection.translate(-1000, 100)
    );
}

#[test]
fn pg01_css_mapping_at_100_percent() {
    check_mapping(1.0);
}

#[test]
fn pg02_css_mapping_at_125_percent() {
    check_mapping(1.25);
}

#[test]
fn pg03_css_mapping_at_150_percent() {
    check_mapping(1.5);
}

#[test]
fn pg04_css_mapping_at_200_percent() {
    check_mapping(2.0);
}

#[test]
fn pg05_selection_clamps_to_viewport_without_toolbar() {
    let g = geometry(1.0);
    assert_eq!(
        g.selection_to_css(ScreenRect::new(-5, 20, 40, 35)),
        CssRect {
            x: 0.0,
            y: 0.0,
            w: 35.0,
            h: 19.0
        }
    );
    assert_eq!(g.selection_to_css(ScreenRect::new(3, 3, 10, 10)).w, 0.0);
}

#[test]
fn pg06_physical_selection_respects_negative_work_area_origin() {
    assert_eq!(
        geometry(1.25).selection_to_screen(ScreenRect::new(20, 90, 500, 250), point(-2560, -400)),
        ScreenRect::new(-2540, -310, 500, 250),
    );
}

#[test]
fn pg07_fractional_viewport_rounds_down_and_clamps_its_last_pixel() {
    let mut g = geometry(1.25);
    g.viewport_phys.w = 1001;
    assert_eq!(g.viewport_css(), (800, 600));
    assert_eq!(
        g.selection_to_css(ScreenRect::new(985, 50, 16, 10)).right(),
        800.0
    );
}

#[test]
fn pg08_pointer_is_clamped_at_the_viewport_edge() {
    let mut picker = selecting();
    picker.on_pointer_down(point(10, 55));
    picker.on_pointer_move(point(i32::MAX, i32::MAX));
    assert_eq!(
        picker.on_pointer_up(Modifiers::empty()),
        PickerStep::Commit(ScreenRect::new(10, 55, 990, 740))
    );
}
