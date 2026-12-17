use crate::{
    config::OcrHoldModifier,
    geometry::{PhysPoint, PhysSize, ScreenRect},
    image::CpuImage,
};

use super::{
    extract_ocr_text_in_rect, format_hex_color, format_ocr_lines, format_rgb_color,
    hit_test_ocr_word, hit_test_screen_annotate_ocr, sample_cpu_image_rgb,
    sample_desktop_image_rgb, sample_desktop_rgb, screen_annotate_ocr_active,
    select_ocr_words_in_drag, CaptureMode, OcrLineBox, OcrWordBox, RectF,
};

#[test]
fn formats_uppercase_hex_and_rgb_strings() {
    assert_eq!(format_hex_color(0, 0, 0), "#000000");
    assert_eq!(format_hex_color(255, 255, 255), "#FFFFFF");
    assert_eq!(format_hex_color(0x0a, 0x7b, 0xef), "#0A7BEF");
    assert_eq!(format_rgb_color(0, 0, 0), "0, 0, 0");
    assert_eq!(format_rgb_color(10, 123, 239), "10, 123, 239");
}

#[test]
fn samples_bgra_pixels_across_negative_multi_monitor_coordinates() {
    // Monitor 1 at (-100, -50, 2, 2) with padded stride = 12.
    let left_img = CpuImage {
        size: PhysSize::new(2, 2),
        stride: 12,
        data: vec![
            // Row 0: (B=10, G=20, R=30, A=255), (B=40, G=50, R=60, A=255), pad
            10, 20, 30, 255, 40, 50, 60, 255, 0, 0, 0, 0,
            // Row 1: (B=70, G=80, R=90, A=255), (B=100, G=110, R=120, A=255), pad
            70, 80, 90, 255, 100, 110, 120, 255, 0, 0, 0, 0,
        ],
    };
    assert_eq!(sample_cpu_image_rgb(&left_img, 0, 0), Some((30, 20, 10)));
    assert_eq!(sample_cpu_image_rgb(&left_img, 1, 1), Some((120, 110, 100)));
    assert_eq!(sample_cpu_image_rgb(&left_img, 2, 0), None);

    let left_bounds = ScreenRect::new(-100, -50, 2, 2);
    let desktop = left_bounds;
    let sources = [(left_bounds, &left_img)];
    assert_eq!(
        sample_desktop_rgb(&sources, PhysPoint { x: -99, y: -50 }),
        Some((60, 50, 40))
    );
    assert_eq!(
        sample_desktop_image_rgb(desktop, &sources, 1.9, 1.2),
        Some((120, 110, 100))
    );
    assert_eq!(sample_desktop_rgb(&sources, PhysPoint { x: 0, y: 0 }), None);
    assert_eq!(
        sample_desktop_image_rgb(desktop, &sources, f32::NAN, 0.0),
        None
    );
}

#[test]
fn hit_tests_ocr_word_boxes_and_rejects_blank_or_invalid_coords() {
    let lines = vec![
        OcrLineBox::from_words(vec![
            OcrWordBox::new("Hello", 10.0, 20.0, 50.0, 18.0),
            OcrWordBox::new("World", 70.0, 20.0, 55.0, 18.0),
        ]),
        OcrLineBox::from_words(vec![
            OcrWordBox::new("你", 10.0, 50.0, 16.0, 18.0),
            OcrWordBox::new("好", 28.0, 50.0, 16.0, 18.0),
        ]),
    ];

    assert_eq!(hit_test_ocr_word(&lines, 10.0, 20.0), Some((0, 0)));
    assert_eq!(hit_test_ocr_word(&lines, 60.0, 38.0), Some((0, 0)));
    assert_eq!(hit_test_ocr_word(&lines, 65.0, 28.0), None);
    assert_eq!(hit_test_ocr_word(&lines, 95.0, 28.0), Some((0, 1)));
    assert_eq!(hit_test_ocr_word(&lines, 35.0, 59.0), Some((1, 1)));
    assert_eq!(hit_test_ocr_word(&lines, 5.0, 5.0), None);
    assert_eq!(hit_test_ocr_word(&lines, f32::NAN, 25.0), None);
    assert_eq!(hit_test_ocr_word(&lines, 25.0, f32::INFINITY), None);
}

#[test]
fn single_line_horizontal_sweep_inserts_spaces_between_english_words() {
    let lines = vec![OcrLineBox::from_words(vec![
        OcrWordBox::new("Rust", 10.0, 20.0, 40.0, 18.0),
        OcrWordBox::new("is", 58.0, 20.0, 16.0, 18.0),
        OcrWordBox::new("fast", 82.0, 20.0, 36.0, 18.0),
    ])];

    // Forward zero-height horizontal sweep.
    let (rects, text) = select_ocr_words_in_drag(&lines, 15.0, 29.0, 100.0, 29.0);
    assert_eq!(text, "Rust is fast");
    assert_eq!(
        rects,
        vec![
            RectF::new(10.0, 20.0, 40.0, 18.0),
            RectF::new(58.0, 20.0, 16.0, 18.0),
            RectF::new(82.0, 20.0, 36.0, 18.0),
        ]
    );

    // Reverse (right-to-left) sweep produces the exact same reading order.
    let (rev_rects, rev_text) = select_ocr_words_in_drag(&lines, 100.0, 29.0, 15.0, 29.0);
    assert_eq!(rev_text, "Rust is fast");
    assert_eq!(rev_rects, rects);
}

#[test]
fn single_line_chinese_concatenates_without_spaces_and_preserves_mixed_english() {
    let lines = vec![OcrLineBox::from_words(vec![
        OcrWordBox::new("屏", 10.0, 10.0, 16.0, 18.0),
        OcrWordBox::new("幕", 26.0, 10.0, 16.0, 18.0),
        OcrWordBox::new("取", 42.0, 10.0, 16.0, 18.0),
        OcrWordBox::new("色", 58.0, 10.0, 16.0, 18.0),
        OcrWordBox::new("器", 74.0, 10.0, 16.0, 18.0),
        OcrWordBox::new("Pinlet", 96.0, 10.0, 48.0, 18.0),
        OcrWordBox::new("OCR", 150.0, 10.0, 32.0, 18.0),
        OcrWordBox::new("！", 184.0, 10.0, 14.0, 18.0),
    ])];

    let (rects, text) = select_ocr_words_in_drag(&lines, 12.0, 18.0, 190.0, 18.0);
    assert_eq!(rects.len(), 8);
    assert_eq!(text, "屏幕取色器Pinlet OCR！");
}

#[test]
fn multi_line_box_selection_sorts_reading_order_and_joins_with_crlf() {
    // Deliberately pass lines and words out of order to verify sorting.
    let lines = vec![
        OcrLineBox::from_words(vec![
            OcrWordBox::new("界", 28.0, 60.0, 16.0, 18.0),
            OcrWordBox::new("世", 10.0, 60.0, 16.0, 18.0),
        ]),
        OcrLineBox::from_words(vec![
            OcrWordBox::new("World", 70.0, 10.0, 50.0, 18.0),
            OcrWordBox::new("Hello", 10.0, 10.0, 48.0, 18.0),
        ]),
        OcrLineBox::from_words(vec![
            OcrWordBox::new("Line", 10.0, 35.0, 36.0, 18.0),
            OcrWordBox::new("Two", 54.0, 35.0, 32.0, 18.0),
        ]),
    ];

    let (rects, text) = select_ocr_words_in_drag(&lines, 5.0, 12.0, 130.0, 72.0);
    assert_eq!(text, "Hello World\r\nLine Two\r\n世界");
    assert_eq!(rects.len(), 6);
    // Verify rectangles are ordered top-to-bottom, left-to-right.
    assert_eq!(rects[0], RectF::new(10.0, 10.0, 48.0, 18.0));
    assert_eq!(rects[1], RectF::new(70.0, 10.0, 50.0, 18.0));
    assert_eq!(rects[2], RectF::new(10.0, 35.0, 36.0, 18.0));
    assert_eq!(rects[3], RectF::new(54.0, 35.0, 32.0, 18.0));
    assert_eq!(rects[4], RectF::new(10.0, 60.0, 16.0, 18.0));
    assert_eq!(rects[5], RectF::new(28.0, 60.0, 16.0, 18.0));
}

#[test]
fn partial_multi_line_box_selects_only_intersecting_words() {
    let lines = vec![
        OcrLineBox::from_words(vec![
            OcrWordBox::new("Left", 10.0, 10.0, 40.0, 18.0),
            OcrWordBox::new("Center", 60.0, 10.0, 55.0, 18.0),
            OcrWordBox::new("Right", 125.0, 10.0, 45.0, 18.0),
        ]),
        OcrLineBox::from_words(vec![
            OcrWordBox::new("Alpha", 10.0, 40.0, 45.0, 18.0),
            OcrWordBox::new("Beta", 65.0, 40.0, 40.0, 18.0),
            OcrWordBox::new("Gamma", 120.0, 40.0, 55.0, 18.0),
        ]),
    ];

    // Drag only over the middle column.
    let (rects, text) = select_ocr_words_in_drag(&lines, 70.0, 15.0, 100.0, 50.0);
    assert_eq!(text, "Center\r\nBeta");
    assert_eq!(
        rects,
        vec![
            RectF::new(60.0, 10.0, 55.0, 18.0),
            RectF::new(65.0, 40.0, 40.0, 18.0),
        ]
    );
}

#[test]
fn drag_over_blank_area_or_nan_returns_empty() {
    let lines = vec![OcrLineBox::from_words(vec![OcrWordBox::new(
        "Sample", 100.0, 100.0, 60.0, 20.0,
    )])];
    assert_eq!(
        select_ocr_words_in_drag(&lines, 0.0, 0.0, 50.0, 50.0),
        (Vec::new(), String::new())
    );
    assert_eq!(
        select_ocr_words_in_drag(&lines, f32::NAN, 0.0, 200.0, 200.0),
        (Vec::new(), String::new())
    );
}

#[test]
fn screen_annotate_ocr_blocks_hits_unless_configured_modifier_held_and_not_panning() {
    let lines = vec![OcrLineBox::from_words(vec![OcrWordBox::new(
        "Pinlet", 20.0, 30.0, 60.0, 20.0,
    )])];

    // Default Alt modifier: unheld, wrong modifier (Shift), Space pan, and live text editor all block OCR.
    assert!(!screen_annotate_ocr_active(
        OcrHoldModifier::Alt,
        false,
        false,
        false,
        false
    ));
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Alt,
            false,
            false,
            false,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Alt,
            false,
            true,
            false,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Alt,
            true,
            false,
            true,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Alt,
            true,
            false,
            false,
            true
        ),
        None
    );
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Alt,
            true,
            false,
            false,
            false
        ),
        Some((0, 0))
    );

    // Shift modifier: only Shift activates OCR; Alt alone is blocked.
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Shift,
            true,
            false,
            false,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Shift,
            false,
            true,
            true,
            false
        ),
        None
    );
    assert_eq!(
        hit_test_screen_annotate_ocr(
            &lines,
            40.0,
            40.0,
            OcrHoldModifier::Shift,
            false,
            true,
            false,
            false
        ),
        Some((0, 0))
    );
}

#[test]
fn capture_mode_ocr_region_extracts_reading_order_text_across_negative_desktop_and_edges() {
    assert_eq!(CaptureMode::default(), CaptureMode::Screenshot);
    assert_ne!(CaptureMode::OcrRegion, CaptureMode::Screenshot);

    let desktop = ScreenRect::new(-1920, -100, 3840, 1180);
    // Out-of-order lines/words in desktop-origin-relative image coordinates.
    let lines = vec![
        OcrLineBox::from_words(vec![
            OcrWordBox::new("字", 116.0, 80.0, 16.0, 18.0),
            OcrWordBox::new("识", 100.0, 80.0, 16.0, 18.0),
        ]),
        OcrLineBox::from_words(vec![
            OcrWordBox::new("Above", 100.0, 20.0, 50.0, 20.0), // bottom == 40.0
        ]),
        OcrLineBox::from_words(vec![
            OcrWordBox::new("OCR", 155.0, 45.0, 36.0, 18.0),
            OcrWordBox::new("Pinlet", 100.0, 45.0, 48.0, 18.0),
            OcrWordBox::new("Outside", 300.0, 45.0, 60.0, 18.0),
        ]),
    ];

    // Region starts at img (95, 40) with size 110x65: touches "Above" bottom edge (y=40) with zero area.
    let region = ScreenRect::new(desktop.x + 95, desktop.y + 40, 110, 65);
    assert_eq!(
        extract_ocr_text_in_rect(&lines, desktop, region),
        "Pinlet OCR\r\n识字"
    );

    // Blank area and empty region return empty strings.
    let blank = ScreenRect::new(desktop.x + 500, desktop.y + 500, 100, 100);
    assert_eq!(extract_ocr_text_in_rect(&lines, desktop, blank), "");
    assert_eq!(
        extract_ocr_text_in_rect(
            &lines,
            desktop,
            ScreenRect::new(desktop.x, desktop.y, 0, 50)
        ),
        ""
    );

    // Synchronous cropped-region formatter produces identical reading-order output.
    assert_eq!(
        format_ocr_lines(&lines),
        "Above\r\nPinlet OCR Outside\r\n识字"
    );
}
