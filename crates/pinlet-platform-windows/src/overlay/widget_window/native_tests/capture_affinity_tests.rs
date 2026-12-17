use super::*;

#[test]
#[ignore = "checks composition window capture affinity on Windows"]
fn native_capture_affinity_for_image_widgets() {
    use capture_affinity::{read_affinity, set_excluded};

    enable_per_monitor_v2().unwrap();
    let create = || {
        WidgetWindow::create(
            spec(ScreenRect::new(0, 0, 120, 90), false),
            Arc::new(Events::default()),
        )
        .unwrap()
    };
    let first = create();
    assert_affinity(first.hwnd().unwrap());
    set_excluded(false).unwrap();
    let second = create();
    for widget in [&first, &second] {
        let hwnd = widget.hwnd().unwrap();
        assert_eq!(read_affinity(hwnd).unwrap(), WDA_NONE.0);
        patch_interaction(widget, Interaction::ClickThrough);
        patch_interaction(widget, Interaction::Normal);
        assert_eq!(read_affinity(hwnd).unwrap(), WDA_NONE.0);
    }
    set_excluded(true).unwrap();
    for widget in [&first, &second] {
        assert_affinity(widget.hwnd().unwrap());
    }
}
