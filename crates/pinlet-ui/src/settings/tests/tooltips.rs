use pinlet_core::{
    config::AppConfig,
    i18n::{AppLanguage, ResolvedLanguage},
};

use super::{center, click_text, contains, input, key, navigate, new_ui, paint, text_bounds, SIZE};
use crate::{
    input::NamedKey,
    settings::pages::help_tooltip::{
        compute_icon_rect, hit_test_help_icon, place_tooltip_card, HELP_ICON_DIAMETER,
        HELP_ICON_GAP, TOOLTIP_MAX_WIDTH,
    },
    PointF, RectF, Theme, UiInput,
};

#[test]
fn help_icon_geometry_and_circular_hit_testing() {
    let label_box = RectF::new(192.0, 120.0, 200.0, 32.0);
    let icon = compute_icon_rect(label_box, 72.0);
    assert_eq!(icon.w, HELP_ICON_DIAMETER);
    assert_eq!(icon.h, HELP_ICON_DIAMETER);
    assert!((icon.x - (192.0 + 72.0 + HELP_ICON_GAP)).abs() < 0.01);
    assert!((icon.y - (120.0 + (32.0 - HELP_ICON_DIAMETER) * 0.5)).abs() < 0.01);

    // Center and interior hit; bounding-box corner outside the inscribed circle does not hit.
    assert!(hit_test_help_icon(icon, center(icon)));
    assert!(hit_test_help_icon(
        icon,
        PointF::new(icon.x + icon.w * 0.5 + 7.5, icon.y + icon.h * 0.5)
    ));
    assert!(!hit_test_help_icon(icon, PointF::new(icon.x, icon.y)));
    assert!(!hit_test_help_icon(
        icon,
        PointF::new(icon.right() + 2.0, icon.y + icon.h * 0.5)
    ));

    // Clamps inside label_box even when text fills the entire available width.
    let tight = compute_icon_rect(label_box, 500.0);
    assert!(tight.right() <= label_box.right() + 0.01);
    assert!(tight.x >= label_box.x);
}

#[test]
fn tooltip_card_clamps_inside_right_and_bottom_window_edges() {
    let window = RectF::new(0.0, 0.0, 640.0, 460.0);

    // Standard placement to the right of the icon when there is ample space.
    let normal_anchor = RectF::new(260.0, 130.0, HELP_ICON_DIAMETER, HELP_ICON_DIAMETER);
    let normal = place_tooltip_card(normal_anchor, TOOLTIP_MAX_WIDTH, 64.0, window);
    assert!(normal.x >= normal_anchor.right());
    assert!(normal.right() <= window.right() - 10.0 + 0.01);
    assert!(normal.bottom() <= window.bottom() - 10.0 + 0.01);

    // Near right edge: shifts inward and places below anchor without clipping right edge.
    let right_anchor = RectF::new(500.0, 140.0, HELP_ICON_DIAMETER, HELP_ICON_DIAMETER);
    let clamped_right = place_tooltip_card(right_anchor, TOOLTIP_MAX_WIDTH, 70.0, window);
    assert!(clamped_right.x >= window.x + 10.0 - 0.01);
    assert!(clamped_right.right() <= window.right() - 10.0 + 0.01);
    assert!(clamped_right.y >= right_anchor.bottom());

    // Near bottom-right corner: flips above anchor and stays fully inside window bounds.
    let corner_anchor = RectF::new(520.0, 415.0, HELP_ICON_DIAMETER, HELP_ICON_DIAMETER);
    let clamped_corner = place_tooltip_card(corner_anchor, TOOLTIP_MAX_WIDTH, 80.0, window);
    assert!(clamped_corner.x >= window.x + 10.0 - 0.01);
    assert!(clamped_corner.y >= window.y + 10.0 - 0.01);
    assert!(clamped_corner.right() <= window.right() - 10.0 + 0.01);
    assert!(clamped_corner.bottom() <= window.bottom() - 10.0 + 0.01);
    assert!(clamped_corner.bottom() <= corner_anchor.y);

    // Near bottom with right room: stays right of anchor and shifts upward off bottom edge.
    let bottom_anchor = RectF::new(240.0, 420.0, HELP_ICON_DIAMETER, HELP_ICON_DIAMETER);
    let clamped_bottom = place_tooltip_card(bottom_anchor, 220.0, 90.0, window);
    assert!(clamped_bottom.x >= bottom_anchor.right());
    assert!(clamped_bottom.bottom() <= window.bottom() - 10.0 + 0.01);
}

#[test]
fn general_page_shows_and_hides_ocr_help_tooltip_on_hover_leave_tab_switch_and_close() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    assert!(ui.set_language(AppLanguage::ZhCn, ResolvedLanguage::ZhCn));
    let s = ResolvedLanguage::ZhCn.strings();

    // Initial render draws one `?` icon beside OCR hold key and no tooltip text.
    let initial = paint(&mut ui);
    let question_marks: Vec<_> = initial.texts().filter(|(text, ..)| *text == "?").collect();
    assert_eq!(question_marks.len(), 1);
    assert!(!contains(&initial, s.tooltip_ocr_hold_key));
    let icon_bounds = question_marks[0].1;

    // Hovering the `?` icon highlights it with the accent color and renders the tooltip card.
    assert!(input(&mut ui, UiInput::PointerMove(center(icon_bounds))).redraw);
    let hovered = paint(&mut ui);
    assert!(contains(&hovered, s.tooltip_ocr_hold_key));
    assert!(hovered
        .texts()
        .any(|(text, _, style)| text == "?" && style.color == Theme::dark().accent));

    // Moving cursor outside the `?` icon immediately hides the tooltip card.
    assert!(input(&mut ui, UiInput::PointerMove(PointF::new(10.0, 10.0))).redraw);
    assert!(!contains(&paint(&mut ui), s.tooltip_ocr_hold_key));

    // Hover again, then leave the window (`WM_MOUSELEAVE` -> `PointerLeave`): tooltip hides.
    assert!(input(&mut ui, UiInput::PointerMove(center(icon_bounds))).redraw);
    assert!(contains(&paint(&mut ui), s.tooltip_ocr_hold_key));
    assert!(input(&mut ui, UiInput::PointerLeave).redraw);
    assert!(!contains(&paint(&mut ui), s.tooltip_ocr_hold_key));

    // Hover again, then switch sidebar tab: tooltip hides immediately.
    assert!(input(&mut ui, UiInput::PointerMove(center(icon_bounds))).redraw);
    assert!(contains(&paint(&mut ui), s.tooltip_ocr_hold_key));
    navigate(&mut ui, s.about);
    assert!(!contains(&paint(&mut ui), s.tooltip_ocr_hold_key));

    // Return to General, hover `?`, and press Escape to close: tooltip hides immediately.
    navigate(&mut ui, s.general);
    let icon_bounds = text_bounds(&mut ui, "?", 0);
    assert!(input(&mut ui, UiInput::PointerMove(center(icon_bounds))).redraw);
    assert!(contains(&paint(&mut ui), s.tooltip_ocr_hold_key));
    assert!(key(&mut ui, NamedKey::Escape).redraw);
    assert!(ui.take_close_requested());
    assert!(!contains(&paint(&mut ui), s.tooltip_ocr_hold_key));
}

#[test]
fn hotkeys_page_renders_three_help_icons_with_distinct_tooltips_and_respects_open_dropdown() {
    let mut ui = new_ui(AppConfig::default(), Vec::new());
    assert!(ui.set_language(AppLanguage::ZhCn, ResolvedLanguage::ZhCn));
    let s = ResolvedLanguage::ZhCn.strings();

    // Opening the Language dropdown on General suppresses help tooltip popups.
    let general_icon = text_bounds(&mut ui, "?", 0);
    click_text(&mut ui, AppLanguage::ZhCn.display_name(), 0);
    input(&mut ui, UiInput::PointerMove(center(general_icon)));
    assert!(!contains(&paint(&mut ui), s.tooltip_ocr_hold_key));
    key(&mut ui, NamedKey::Escape);

    // Switch to Hotkeys: expect 3 `?` icons corresponding to the 3 shortcuts.
    navigate(&mut ui, s.hotkeys);
    let p = paint(&mut ui);
    let icons: Vec<RectF> = p
        .texts()
        .filter(|(text, ..)| *text == "?")
        .map(|(_, rect, _)| rect)
        .collect();
    assert_eq!(icons.len(), 3);

    let expected_tips = [
        s.tooltip_hotkey_capture,
        s.tooltip_hotkey_widget,
        s.tooltip_hotkey_annotate,
    ];
    for (index, &tip) in expected_tips.iter().enumerate() {
        assert!(input(&mut ui, UiInput::PointerMove(center(icons[index]))).redraw);
        let frame = paint(&mut ui);
        assert!(
            contains(&frame, tip),
            "expected tooltip {index} to be visible"
        );
        for (other_idx, &other_tip) in expected_tips.iter().enumerate() {
            if other_idx != index {
                assert!(!contains(&frame, other_tip));
            }
        }
        // Rendered tooltip text stays inside the settings window bounds.
        let tip_rect = frame
            .texts()
            .find(|(text, ..)| *text == tip)
            .map(|(_, rect, _)| rect)
            .expect("tooltip text rendered");
        assert!(tip_rect.x >= 0.0 && tip_rect.y >= 0.0);
        assert!(tip_rect.right() <= SIZE.0);
        assert!(tip_rect.bottom() <= SIZE.1);
    }
}
