use crate::{
    geometry::{PhysSize, ScreenRect},
    image::CpuImage,
};

use super::{
    place_action_bar, place_preview_window, PreviewSide, ScrollStitcher, StitchStatus,
    DEFAULT_MAX_HEIGHT_PX,
};

/// Generates a richly textured synthetic scrolling document (`width x doc_height`) where every
/// row has distinct horizontal and vertical patterns, simulating real text & UI elements.
fn make_synthetic_document(width: u32, doc_height: u32) -> CpuImage {
    let stride = width as usize * 4;
    let mut data = vec![0u8; stride * doc_height as usize];
    for y in 0..doc_height {
        // Distinct pseudo-random line signature per document row.
        let line_seed = y.wrapping_mul(2_654_435_761) ^ (y >> 3);
        let is_text_band = (y % 18) < 11;
        for x in 0..width {
            let off = y as usize * stride + x as usize * 4;
            if is_text_band {
                let glyph = ((x.wrapping_mul(31) ^ line_seed.wrapping_mul(17)) >> 5) & 0x07;
                if glyph < 3 {
                    data[off] = ((y * 7 + x * 3) & 0xff) as u8;
                    data[off + 1] = ((line_seed >> 8) & 0x7f) as u8;
                    data[off + 2] = ((y * 13 + x) & 0xff) as u8;
                } else {
                    data[off] = 246;
                    data[off + 1] = 248;
                    data[off + 2] = 250;
                }
            } else {
                // Subtle tinted separator / whitespace row that varies gently with y.
                let shade = 235u8.saturating_sub((y % 13) as u8);
                data[off] = shade;
                data[off + 1] = shade.saturating_sub(2);
                data[off + 2] = 242;
            }
            data[off + 3] = 255;
        }
    }
    CpuImage {
        size: PhysSize::new(width, doc_height),
        stride,
        data,
    }
}

/// Crops a `frame_h`-tall viewport starting at `scroll_y` from `doc`.
fn slice_viewport(doc: &CpuImage, scroll_y: u32, frame_h: u32) -> CpuImage {
    doc.crop(&ScreenRect::new(0, scroll_y as i32, doc.size.w, frame_h))
        .expect("viewport slice must fit inside synthetic document")
}

/// Overwrites the top `header_h` rows and bottom `footer_h` rows with fixed sticky bars.
fn apply_sticky_bars(frame: &mut CpuImage, header_h: u32, footer_h: u32) {
    let w = frame.size.w;
    let h = frame.size.h;
    for y in 0..header_h.min(h) {
        for x in 0..w {
            let off = y as usize * frame.stride + x as usize * 4;
            frame.data[off] = 45;
            frame.data[off + 1] = 35;
            frame.data[off + 2] = 30;
            frame.data[off + 3] = 255;
        }
    }
    for y in h.saturating_sub(footer_h)..h {
        for x in 0..w {
            let off = y as usize * frame.stride + x as usize * 4;
            frame.data[off] = 30;
            frame.data[off + 1] = 55;
            frame.data[off + 2] = 40;
            frame.data[off + 3] = 255;
        }
    }
}

#[test]
fn normal_downward_scrolling_stitches_exact_pixels() {
    let doc = make_synthetic_document(240, 800);
    let frame_h = 200;
    let mut stitcher = ScrollStitcher::default();

    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 0, frame_h)),
        StitchStatus::Initialized { total_height: 200 }
    );
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 55, frame_h)),
        StitchStatus::Appended {
            delta_y: 55,
            total_height: 255,
        }
    );
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 140, frame_h)),
        StitchStatus::Appended {
            delta_y: 85,
            total_height: 340,
        }
    );
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 220, frame_h)),
        StitchStatus::Appended {
            delta_y: 80,
            total_height: 420,
        }
    );

    let result = stitcher.into_image().expect("stitched image");
    assert_eq!(result.size, PhysSize::new(240, 420));
    let expected = slice_viewport(&doc, 0, 420);
    assert_eq!(result.data, expected.data);
}

#[test]
fn stationary_and_bottom_frames_are_deduplicated() {
    let doc = make_synthetic_document(200, 500);
    let frame_h = 200;
    let mut stitcher = ScrollStitcher::default();

    let f0 = slice_viewport(&doc, 0, frame_h);
    let f1 = slice_viewport(&doc, 60, frame_h);
    assert_eq!(
        stitcher.push_frame(&f0),
        StitchStatus::Initialized { total_height: 200 }
    );
    assert_eq!(stitcher.push_frame(&f0), StitchStatus::NoChange);
    assert_eq!(
        stitcher.push_frame(&f1),
        StitchStatus::Appended {
            delta_y: 60,
            total_height: 260,
        }
    );
    // Exact duplicate at bottom.
    assert_eq!(stitcher.push_frame(&f1), StitchStatus::NoChange);
    // Tiny blinking cursor (a 2x14 pixel caret in the middle) is still treated as NoChange.
    let mut blinked = f1.clone();
    for y in 90..104 {
        for x in 40..42 {
            let off = y * blinked.stride + x * 4;
            blinked.data[off] = 0;
            blinked.data[off + 1] = 0;
            blinked.data[off + 2] = 0;
        }
    }
    assert_eq!(stitcher.push_frame(&blinked), StitchStatus::NoChange);
    assert_eq!(stitcher.total_height(), 260);
    assert_eq!(stitcher.frame_count(), 2);
}

#[test]
fn sticky_header_and_footer_do_not_break_matching_or_duplicate() {
    let doc = make_synthetic_document(260, 700);
    let frame_h = 200;
    let header_h = 26; // 13% <= 15%
    let footer_h = 24; // 12% <= 15%
    let mut stitcher = ScrollStitcher::default();

    let mut f0 = slice_viewport(&doc, 0, frame_h);
    apply_sticky_bars(&mut f0, header_h, footer_h);
    let mut f1 = slice_viewport(&doc, 64, frame_h);
    apply_sticky_bars(&mut f1, header_h, footer_h);
    let mut f2 = slice_viewport(&doc, 132, frame_h);
    apply_sticky_bars(&mut f2, header_h, footer_h);

    assert_eq!(
        stitcher.push_frame(&f0),
        StitchStatus::Initialized { total_height: 200 }
    );
    assert_eq!(
        stitcher.push_frame(&f1),
        StitchStatus::Appended {
            delta_y: 64,
            total_height: 264,
        }
    );
    assert_eq!(
        stitcher.push_frame(&f2),
        StitchStatus::Appended {
            delta_y: 68,
            total_height: 332,
        }
    );

    let result = stitcher.into_image().expect("stitched image");
    assert_eq!(result.size, PhysSize::new(260, 332));

    // Top sticky header appears once at the top.
    let stride = result.stride;
    assert_eq!(
        &result.data[0..header_h as usize * stride],
        &f0.data[0..header_h as usize * stride]
    );

    // Middle scrolling body from `safe_top` (30) to `332 - 30` (302) matches `doc[30..302]` seamlessly!
    let body_start = 30usize;
    let body_end = 332 - 30;
    assert_eq!(
        &result.data[body_start * stride..body_end * stride],
        &doc.data[body_start * stride..body_end * stride],
        "scrolling content must stitch seamlessly without duplicating sticky header or footer"
    );

    // Bottom sticky footer appears once at the very bottom.
    let ftr_start_res = (332 - footer_h) as usize * stride;
    let ftr_start_src = (frame_h - footer_h) as usize * stride;
    assert_eq!(&result.data[ftr_start_res..], &f2.data[ftr_start_src..]);
}

#[test]
fn fast_scroll_jump_reports_lost_overlap_and_recovers_on_scroll_back() {
    let doc = make_synthetic_document(220, 900);
    let frame_h = 200;
    let mut stitcher = ScrollStitcher::default();

    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 0, frame_h)),
        StitchStatus::Initialized { total_height: 200 }
    );
    // Jump 400px down (> safe band 140px): zero overlap -> LostOverlap.
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 400, frame_h)),
        StitchStatus::LostOverlap
    );
    assert_eq!(stitcher.total_height(), 200);

    // User scrolls back up to offset 90px -> overlap restored, stitches cleanly!
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 90, frame_h)),
        StitchStatus::Appended {
            delta_y: 90,
            total_height: 290,
        }
    );
    let result = stitcher.into_image().expect("recovered image");
    assert_eq!(result.data, slice_viewport(&doc, 0, 290).data);
}

#[test]
fn max_height_cap_prevents_unbounded_growth() {
    let doc = make_synthetic_document(180, 600);
    let frame_h = 200;
    let mut stitcher = ScrollStitcher::new(250);

    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 0, frame_h)),
        StitchStatus::Initialized { total_height: 200 }
    );
    // Scrolling by 80px exceeds cap 250 -> clamps at 250 and returns MaxHeightReached.
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 80, frame_h)),
        StitchStatus::MaxHeightReached { total_height: 250 }
    );
    assert_eq!(stitcher.total_height(), 250);
    // Subsequent frames stay capped.
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 120, frame_h)),
        StitchStatus::MaxHeightReached { total_height: 250 }
    );
    assert_eq!(
        ScrollStitcher::default().max_height(),
        DEFAULT_MAX_HEIGHT_PX
    );
}

#[test]
fn handles_dimension_mismatch_and_builds_proportional_thumbnail() {
    let doc = make_synthetic_document(300, 600);
    let mut stitcher = ScrollStitcher::default();
    assert_eq!(
        stitcher.push_frame(&CpuImage::new_zeroed(PhysSize::new(0, 100))),
        StitchStatus::DimensionMismatch
    );
    assert_eq!(
        stitcher.push_frame(&slice_viewport(&doc, 0, 200)),
        StitchStatus::Initialized { total_height: 200 }
    );
    assert_eq!(
        stitcher.push_frame(&CpuImage::new_zeroed(PhysSize::new(280, 200))),
        StitchStatus::DimensionMismatch
    );

    let thumb = stitcher
        .build_preview_thumbnail(150, 300)
        .expect("thumbnail");
    assert_eq!(thumb.size, PhysSize::new(150, 100));
    assert_eq!(thumb.stride, 150 * 4);
    assert_eq!(thumb.data.len(), 150 * 100 * 4);
}

#[test]
fn preview_and_action_bar_placement_avoid_monitor_edges() {
    let monitor = ScreenRect::new(0, 0, 1920, 1080);
    let preview_sz = PhysSize::new(220, 480);

    // Selection on left half -> preview goes on the right.
    let left_sel = ScreenRect::new(100, 150, 600, 500);
    let (rect, side) = place_preview_window(left_sel, preview_sz, monitor, 12);
    assert_eq!(side, PreviewSide::Right);
    assert_eq!(rect.x, 712);

    // Selection near right edge -> preview flips automatically to the left.
    let right_sel = ScreenRect::new(1250, 150, 600, 500);
    let (rect, side) = place_preview_window(right_sel, preview_sz, monitor, 12);
    assert_eq!(side, PreviewSide::Left);
    assert_eq!(rect.x, 1250 - 12 - 220);

    // Action bar below normal selection.
    let bar_sz = PhysSize::new(340, 40);
    let bar = place_action_bar(left_sel, bar_sz, monitor, 12);
    assert_eq!(bar.y, 150 + 500 + 12);

    // Action bar flips above when selection touches monitor bottom.
    let bottom_sel = ScreenRect::new(400, 600, 600, 460);
    let bar = place_action_bar(bottom_sel, bar_sz, monitor, 12);
    assert_eq!(bar.y, 600 - 12 - 40);
}

#[test]
fn upward_scroll_nudge_is_ignored_and_moving_scrollbar_does_not_break_stitch() {
    let doc = make_synthetic_document(260, 700);
    let frame_h = 200;
    let mut stitcher = ScrollStitcher::default();

    let mut f0 = slice_viewport(&doc, 60, frame_h);
    let mut f1 = slice_viewport(&doc, 130, frame_h);
    // Simulate a moving 16px right-edge scrollbar thumb in different vertical positions.
    for (frame, thumb_top) in [(&mut f0, 20usize), (&mut f1, 110usize)] {
        for y in thumb_top..(thumb_top + 40).min(frame_h as usize) {
            for x in (260 - 16)..260 {
                let off = y * frame.stride + x * 4;
                frame.data[off] = 120;
                frame.data[off + 1] = 120;
                frame.data[off + 2] = 120;
                frame.data[off + 3] = 255;
            }
        }
    }

    assert_eq!(
        stitcher.push_frame(&f0),
        StitchStatus::Initialized { total_height: 200 }
    );
    assert_eq!(
        stitcher.push_frame(&f1),
        StitchStatus::Appended {
            delta_y: 70,
            total_height: 270,
        }
    );

    // Nudging slightly upward (offset 90 < 130) returns NoChange rather than LostOverlap.
    let f_up = slice_viewport(&doc, 90, frame_h);
    assert_eq!(stitcher.push_frame(&f_up), StitchStatus::NoChange);
    assert_eq!(stitcher.total_height(), 270);
}

#[test]
fn controller_scroll_capture_lifecycle_copy_save_pin_and_cancel() {
    use crate::{
        config::AppConfig,
        controller::{
            AppCommand, AppController, AppEvent, ExportSource, ExportTarget, Interactive,
            ScrollCaptureOutcome, SelectionOutcome,
        },
        geometry::{MonitorId, MonitorInfo, VirtualDesktop},
        hotkey::HotkeyAction,
    };

    let monitor_id = MonitorId(1);
    let bounds = ScreenRect::new(0, 0, 1920, 1080);
    let desktop = VirtualDesktop {
        monitors: vec![MonitorInfo {
            id: monitor_id,
            name: "Primary".into(),
            bounds,
            work_area: bounds,
            dpi: 96,
            scale: 1.0,
            is_primary: true,
            refresh_hz: 60.0,
        }],
    };
    let mut controller = AppController::new(AppConfig::default(), desktop);
    controller.handle(AppEvent::Boot {
        autostart_launch: true,
    });

    // Begin selection -> user clicks Scroll Capture -> transitions to ScrollCapturing.
    controller.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection));
    let region = ScreenRect::new(100, 100, 400, 300);
    let cmds = controller.handle(AppEvent::Selection(SelectionOutcome::ScrollCapture {
        monitor: monitor_id,
        rect: region,
    }));
    assert_eq!(
        controller.state().interactive(),
        Interactive::ScrollCapturing
    );
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::BeginScrollCapture { monitor, rect, .. }]
            if *monitor == monitor_id && *rect == region
    ));

    // Copy outcome exports stitched image to clipboard and returns to Idle.
    let img = CpuImage::new_zeroed(PhysSize::new(400, 900));
    let cmds = controller.handle(AppEvent::ScrollCapture(ScrollCaptureOutcome::Copy(
        Box::new(img.clone()),
    )));
    assert_eq!(controller.state().interactive(), Interactive::Idle);
    assert!(matches!(
        cmds.as_slice(),
        [AppCommand::Export(req)]
            if matches!(req.source, ExportSource::Image(_))
                && matches!(req.target, ExportTarget::Clipboard)
    ));

    // Pin outcome creates a static topmost snapshot widget.
    controller.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection));
    controller.handle(AppEvent::Selection(SelectionOutcome::ScrollCapture {
        monitor: monitor_id,
        rect: region,
    }));
    let cmds = controller.handle(AppEvent::ScrollCapture(ScrollCaptureOutcome::Pin {
        monitor: monitor_id,
        image: Box::new(img),
    }));
    assert_eq!(controller.state().interactive(), Interactive::Idle);
    assert!(cmds.iter().any(
        |c| matches!(c, AppCommand::CreateSnapshotWidget { state, .. } if state.always_on_top)
    ));

    // Pressing BeginSelection hotkey while ScrollCapturing cancels it cleanly.
    controller.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection));
    controller.handle(AppEvent::Selection(SelectionOutcome::ScrollCapture {
        monitor: monitor_id,
        rect: region,
    }));
    let cmds = controller.handle(AppEvent::Hotkey(HotkeyAction::BeginSelection));
    assert_eq!(controller.state().interactive(), Interactive::Idle);
    assert!(matches!(cmds.as_slice(), [AppCommand::CancelScrollCapture]));
}
