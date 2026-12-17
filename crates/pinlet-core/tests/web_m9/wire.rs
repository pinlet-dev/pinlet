use pinlet_core::web::{
    frame::{encode_frame, FrameDecoder, FrameError, MAX_FRAME_BYTES},
    protocol::{
        decode_client_msg, ClientMsg, ClipCreateRequest, ClipReply, ErrCode, ProtocolError,
        ProtocolLimits, MAX_JSON_BYTES,
    },
    ClipOrigin,
};
use proptest::prelude::*;
use serde_json::{json, Value};

use super::{clip_request, region};

#[test]
fn pr17_browser_capture_crosses_the_frame_cookie_and_placement_contracts() {
    use pinlet_core::web::placement::{estimate_placement, HeuristicInput, PlacementInput};

    let caps = ProtocolLimits::default();
    for (input, expected_origin) in [
        (
            include_bytes!("../../../../testdata/wire/chrome-clip.json").as_slice(),
            ClipOrigin::Chrome,
        ),
        (
            include_bytes!("../../../../testdata/wire/edge-clip.json").as_slice(),
            ClipOrigin::Edge,
        ),
    ] {
        let framed = encode_frame(input).unwrap();
        let mut decoder = FrameDecoder::new();
        let request = framed
            .chunks(7)
            .flat_map(|bytes| decoder.push(bytes))
            .next()
            .unwrap()
            .unwrap();
        let ClientMsg::ClipCreate(clip) = decode_client_msg(&request, &caps).unwrap() else {
            panic!("expected the extension's clip.create");
        };
        let zoom = clip.page.zoom;
        let clip = clip.validate(&caps).unwrap();
        assert_eq!(clip.spec.origin, expected_origin);
        assert_eq!(clip.spec.url.host(), "127.0.0.1");
        assert!(clip.cookies.is_empty());
        let placement = estimate_placement(
            PlacementInput::Heuristic(HeuristicInput {
                window: clip.browser_window,
                viewport: clip.spec.viewport,
                zoom,
            }),
            clip.spec.region,
            &super::desktop(),
        );
        assert_eq!(placement.k0, clip.spec.viewport.dpr);
        assert_eq!(placement.frame.w, 342);
        assert_eq!(placement.frame.h, 244);
    }

    for (input, expected_http_only) in [
        (
            include_bytes!("../../../../testdata/wire/chrome-refresh.json").as_slice(),
            0,
        ),
        (
            include_bytes!("../../../../testdata/wire/edge-refresh.json").as_slice(),
            1,
        ),
    ] {
        let framed = encode_frame(input).unwrap();
        let bytes = FrameDecoder::new().push(&framed).pop().unwrap().unwrap();
        let ClientMsg::RefreshCookies(refresh) = decode_client_msg(&bytes, &caps).unwrap() else {
            panic!("expected the extension's clip.refresh_cookies");
        };
        let refresh = refresh.validate(&caps).unwrap();
        assert_eq!(refresh.rejected_cookies, 0);
        assert_eq!(refresh.cookies.len(), 1 + expected_http_only);
        assert_eq!(
            refresh
                .cookies
                .iter()
                .filter(|cookie| cookie.http_only)
                .count(),
            expected_http_only
        );
    }
}

#[test]
fn f01_decodes_a_single_little_endian_frame() {
    assert_eq!(
        FrameDecoder::new().push(b"\x03\x00\x00\x00abc"),
        vec![Ok(b"abc".to_vec())]
    );
}

#[test]
fn f02_decodes_one_byte_at_a_time() {
    let encoded = encode_frame(b"hello").unwrap();
    let mut decoder = FrameDecoder::new();
    for byte in &encoded[..encoded.len() - 1] {
        assert!(decoder.push(std::slice::from_ref(byte)).is_empty());
    }
    assert_eq!(decoder.push(b"o"), vec![Ok(b"hello".to_vec())]);
}

#[test]
fn f03_decodes_multiple_frames_in_one_push() {
    assert_eq!(
        FrameDecoder::new().push(b"\x01\0\0\0a\x02\0\0\0bc"),
        vec![Ok(b"a".to_vec()), Ok(b"bc".to_vec())]
    );
}

#[test]
fn f04_zero_length_fails() {
    assert_eq!(
        FrameDecoder::new().push(&[0; 4]),
        vec![Err(FrameError::Empty)]
    );
    assert_eq!(encode_frame(&[]), Err(FrameError::Empty));
}

#[test]
fn f05_oversize_header_resets_decoder() {
    let mut decoder = FrameDecoder::new();
    let mut malformed = ((MAX_FRAME_BYTES + 1) as u32).to_le_bytes().to_vec();
    malformed.extend_from_slice(b"trailing");
    assert_eq!(decoder.push(&malformed), vec![Err(FrameError::TooLarge)]);
    assert_eq!(
        decoder.push(&encode_frame(b"valid").unwrap()),
        vec![Ok(b"valid".to_vec())]
    );
}

#[test]
fn f06_retains_partial_length_header() {
    let mut decoder = FrameDecoder::new();
    assert!(decoder.push(b"\x03\0\0").is_empty());
    assert_eq!(decoder.push(b"\0abc"), vec![Ok(b"abc".to_vec())]);
}

#[test]
fn f07_retains_partial_second_payload() {
    let mut decoder = FrameDecoder::new();
    assert_eq!(
        decoder.push(b"\x01\0\0\0a\x03\0\0\0b"),
        vec![Ok(b"a".to_vec())]
    );
    assert!(decoder.push(b"c").is_empty());
    assert_eq!(decoder.push(b"d"), vec![Ok(b"bcd".to_vec())]);
}

#[test]
fn f08_encode_decode_round_trips_arbitrary_bytes() {
    let payload = vec![0, 128, 255, 17];
    let bytes = encode_frame(&payload).unwrap();
    assert_eq!(&bytes[..4], &[4, 0, 0, 0]);
    assert_eq!(FrameDecoder::new().push(&bytes), vec![Ok(payload)]);
}

proptest! {
    #[test]
    fn f09_random_chunking_preserves_frame_boundaries(
        frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..256), 1..12),
        partitions in prop::collection::vec(1usize..100, 1..24),
    ) {
        let wire: Vec<_> = frames.iter().flat_map(|frame| encode_frame(frame).unwrap()).collect();
        let mut decoder = FrameDecoder::new();
        let mut pending = &wire[..];
        let mut got = Vec::new();
        for size in partitions.into_iter().cycle() {
            if pending.is_empty() {
                break;
            }
            let (part, rest) = pending.split_at(size.min(pending.len()));
            got.extend(decoder.push(part).into_iter().map(Result::unwrap));
            pending = rest;
        }
        prop_assert_eq!(got, frames);
    }
}

#[test]
fn f10_maximum_frame_is_valid_and_one_byte_more_fails() {
    let mut payload = vec![19; MAX_FRAME_BYTES];
    assert_eq!(
        FrameDecoder::new().push(&encode_frame(&payload).unwrap()),
        vec![Ok(payload.clone())]
    );
    payload.push(19);
    assert_eq!(encode_frame(&payload), Err(FrameError::TooLarge));
}

fn request(value: Value) -> ClipCreateRequest {
    serde_json::from_value(value).unwrap()
}

fn decode(value: Value) -> Result<ClientMsg, ProtocolError> {
    decode_client_msg(
        &serde_json::to_vec(&value).unwrap(),
        &ProtocolLimits::default(),
    )
}

#[test]
fn pr01_valid_clip_yields_locked_spec_and_scroll() {
    let ClientMsg::ClipCreate(msg) = decode(clip_request()).unwrap() else {
        panic!("expected clip create")
    };
    let clip = msg.validate(&ProtocolLimits::default()).unwrap();
    assert_eq!(clip.req_id, "request-42");
    assert_eq!(clip.spec.origin, ClipOrigin::Chrome);
    assert_eq!(clip.spec.viewport.width_css, 1536);
    assert_eq!(clip.spec.viewport.scrollbar_w_css, 15);
    assert_eq!(clip.spec.region, region());
    assert_eq!(clip.spec.scroll.y, 240.0);
}

#[test]
fn pr02_higher_version_wins_over_unknown_message_shape() {
    for message in [
        json!({"v": 2, "type": "future.thing"}),
        json!({"v": 2, "type": "clip.create"}),
    ] {
        assert_eq!(
            decode(message).unwrap_err().code(),
            ErrCode::VersionMismatch
        );
    }
}

#[test]
fn pr03_rejects_unapproved_url_scheme() {
    let mut data = clip_request();
    data["page"]["url"] = json!("file:///c:/file");
    assert_eq!(
        request(data)
            .validate(&ProtocolLimits::default())
            .unwrap_err()
            .code(),
        ErrCode::Invalid
    );
}

#[test]
fn pr04_bounds_viewport_dimensions() {
    for width in [0, 199, 16_385] {
        let mut r = request(clip_request());
        r.page.inner_w = width;
        r.page.client_w = width;
        assert!(r.validate(&ProtocolLimits::default()).is_err());
    }
}

#[test]
fn pr05_client_width_cannot_exceed_inner_width() {
    let mut r = request(clip_request());
    r.page.client_w = r.page.inner_w + 1;
    assert!(r.validate(&ProtocolLimits::default()).is_err());
}

#[test]
fn pr06_clamps_region_and_rejects_small_visible_intersection() {
    let mut r = request(clip_request());
    r.region.x = 1516.0;
    assert_eq!(
        r.clone()
            .validate(&ProtocolLimits::default())
            .unwrap()
            .spec
            .region
            .w,
        20.0
    );
    r.region.x = 1530.0;
    assert!(r.validate(&ProtocolLimits::default()).is_err());
}

#[test]
fn pr07_rejects_nonfinite_metrics() {
    let mut r = request(clip_request());
    r.page.zoom = f32::NAN;
    assert!(r.validate(&ProtocolLimits::default()).is_err());
    let mut r = request(clip_request());
    r.region.y = f32::INFINITY;
    assert!(r.validate(&ProtocolLimits::default()).is_err());
    assert!(decode_client_msg(
        br#"{"v":1,"type":"clip.create","region":{"x":NaN}}"#,
        &ProtocolLimits::default()
    )
    .is_err());
}

fn cookie() -> Value {
    json!({"name": "test", "value":"test-value", "domain":"example.test", "path":"/",
        "secure":true, "http_only":false, "same_site":"lax", "expires":null})
}

#[test]
fn pr08_more_than_200_cookies_is_a_request_size_error() {
    let mut data = clip_request();
    data["cookies"] = json!(vec![cookie(); 201]);
    let limits = ProtocolLimits::default();
    assert_eq!(decode(data.clone()).unwrap_err().code(), ErrCode::TooLarge);
    assert_eq!(
        request(data).validate(&limits).unwrap_err().code(),
        ErrCode::TooLarge
    );
}

#[test]
fn pr09_json_limit_is_checked_before_parsing() {
    let limits = ProtocolLimits::default();
    assert_eq!(
        decode_client_msg(&vec![b' '; MAX_JSON_BYTES + 1], &limits),
        Err(ProtocolError::TooLarge)
    );
    let mut bytes = br#"{"v":1,"type":"ping","req_id":"x"}"#.to_vec();
    bytes.resize(MAX_JSON_BYTES, b' ');
    assert!(matches!(
        decode_client_msg(&bytes, &limits),
        Ok(ClientMsg::Ping { .. })
    ));
}

#[test]
fn pr10_ignores_unknown_fields_at_envelope_and_page_levels() {
    let mut data = clip_request();
    data["future"] = json!([1, 2, 3]);
    data["page"]["experimental"] = json!({"enabled": true});
    assert!(matches!(decode(data), Ok(ClientMsg::ClipCreate(_))));
}

#[test]
fn pr11_refresh_cookie_shape_and_validation() {
    let msg = decode(json!({"v":1, "type":"clip.refresh_cookies","req_id":"r1",
        "url":"https://example.test", "cookie_policy":"all", "cookies":[cookie()]}))
    .unwrap();
    let ClientMsg::RefreshCookies(r) = msg else {
        panic!("expected cookie refresh")
    };
    let checked = r.validate(&ProtocolLimits::default()).unwrap();
    assert_eq!(checked.req_id, "r1");
    assert_eq!(checked.url.host(), "example.test");
    assert_eq!(checked.cookies.len(), 1);
}

#[test]
fn pr12_hello_and_ping_are_distinct_messages() {
    assert!(matches!(
        decode(json!({"v":1,"type":"hello","browser":"edge","ext_version":"2.0.0"})),
        Ok(ClientMsg::Hello { v: 1, .. })
    ));
    assert_eq!(
        decode(json!({"v":1,"type":"ping","req_id":"p"})).unwrap(),
        ClientMsg::Ping {
            v: 1,
            req_id: "p".into()
        }
    );
}

#[test]
fn pr13_reply_serialization_golden() {
    assert_eq!(
        serde_json::to_string(&ClipReply::Ack {
            v: 1,
            req_id: "r".into(),
            widget_id: "w-0007".into()
        })
        .unwrap(),
        r#"{"type":"clip.ack","v":1,"req_id":"r","widget_id":"w-0007"}"#
    );
    assert_eq!(
        serde_json::to_string(&ClipReply::Error {
            v: 1,
            req_id: "r".into(),
            code: ErrCode::RuntimeMissing,
            message: "No runtime".into()
        })
        .unwrap(),
        r#"{"type":"clip.error","v":1,"req_id":"r","code":"runtime_missing","message":"No runtime"}"#
    );
    assert_eq!(
        serde_json::to_string(&ClipReply::Pong { v: 1 }).unwrap(),
        r#"{"type":"pong","v":1}"#
    );
}

#[test]
fn pr14_request_id_is_ascii_token_with_length_limit() {
    for bad in ["", "space x", "a\tb", "中文", "a/b", &"a".repeat(65)] {
        assert!(decode(json!({"v":1,"type":"ping","req_id":bad})).is_err());
    }
    assert!(decode(json!({"v":1,"type":"ping","req_id":"A-1_x.y"})).is_ok());
}

#[test]
fn pr15_drops_and_counts_http_only_under_default_policy() {
    let mut data = clip_request();
    let mut http_only = cookie();
    http_only["http_only"] = json!(true);
    data["cookies"] = json!([http_only, cookie()]);
    let clip = request(data).validate(&ProtocolLimits::default()).unwrap();
    assert_eq!((clip.cookies.len(), clip.rejected_cookies), (1, 1));
}

#[test]
fn pr16_drops_and_counts_other_domain_and_preserves_order() {
    let mut data = clip_request();
    let mut other = cookie();
    other["domain"] = json!("other.test");
    data["cookies"] = json!([other, cookie()]);
    let clip = request(data).validate(&ProtocolLimits::default()).unwrap();
    assert_eq!((clip.cookies.len(), clip.rejected_cookies), (1, 1));
    assert_eq!(clip.cookies[0].domain, "example.test");
}
