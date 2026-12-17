use super::{AppLanguage, ResolvedLanguage::*};

#[test]
fn resolves_system_locales_and_preserves_explicit_choices() {
    for (locale, expected) in [
        ("zh-Hans", ZhCn),
        ("zh-CN", ZhCn),
        ("ZH_sg", ZhCn),
        ("zh-Hant", ZhTw),
        ("zh-TW", ZhTw),
        ("zh-HK", ZhTw),
        ("zh-Hant-HK", ZhTw),
        ("ja", JaJp),
        ("ja-JP", JaJp),
        ("ko-KR", KoKr),
        ("es-MX", EsEs),
        ("fr-CA", FrFr),
        ("de-AT", DeDe),
        ("en-GB", EnUs),
        ("pt-BR", EnUs),
        ("", EnUs),
    ] {
        assert_eq!(
            AppLanguage::System.resolve(Some(locale)),
            expected,
            "{locale}"
        );
    }
    assert_eq!(AppLanguage::default(), AppLanguage::EnUs);
    assert_eq!(AppLanguage::default().resolve(None), EnUs);
    assert_eq!(AppLanguage::default().resolve(Some("zh-CN")), EnUs);
    assert_eq!(AppLanguage::DeDe.resolve(Some("ja-JP")), DeDe);
    for language in AppLanguage::ALL.into_iter().skip(1) {
        let resolved = language.resolve(None);
        assert_eq!(
            AppLanguage::System.resolve(Some(resolved.locale_tag())),
            resolved
        );
    }
}

#[test]
fn all_language_packs_provide_non_empty_settings_tooltips() {
    for language in [EnUs, ZhCn, ZhTw, JaJp, KoKr, EsEs, FrFr, DeDe] {
        let s = language.strings();
        for (key, value) in [
            ("tooltip_ocr_hold_key", s.tooltip_ocr_hold_key),
            ("tooltip_hotkey_capture", s.tooltip_hotkey_capture),
            ("tooltip_hotkey_widget", s.tooltip_hotkey_widget),
            ("tooltip_hotkey_annotate", s.tooltip_hotkey_annotate),
        ] {
            assert!(
                !value.trim().is_empty(),
                "missing or empty {key} for {language:?}"
            );
        }
    }

    let zh = ZhCn.strings();
    assert_eq!(
        zh.tooltip_ocr_hold_key,
        "在屏幕放大标注画面中，按住此键再用鼠标拖选画面上的文字，松手即可直接复制。"
    );
    assert_eq!(
        zh.tooltip_hotkey_capture,
        "冻结当前屏幕，可框选区域截图、滚轮拼长图、录屏，或直接框选提取图片里的文字。"
    );
    assert_eq!(
        zh.tooltip_hotkey_widget,
        "把网页或软件窗口变成悬浮在桌面的小卡片，原窗口最小化或关闭后也能继续刷新显示。"
    );
    assert_eq!(
        zh.tooltip_hotkey_annotate,
        "冻结当前屏幕并滚轮放大看细节，可用画笔、箭头、矩形、文字、马赛克和取色器进行标注。"
    );
}

#[test]
fn maps_installer_language_identifiers_to_app_languages() {
    for (raw, expected) in [
        ("english", Some(AppLanguage::EnUs)),
        ("English", Some(AppLanguage::EnUs)),
        ("en-US", Some(AppLanguage::EnUs)),
        ("chinesesimp", Some(AppLanguage::ZhCn)),
        ("ChineseSimplified\r\n", Some(AppLanguage::ZhCn)),
        ("\u{feff}chinesesimp\n", Some(AppLanguage::ZhCn)),
        ("zh-CN", Some(AppLanguage::ZhCn)),
        ("zh_Hans", Some(AppLanguage::ZhCn)),
        ("chinesetrad", Some(AppLanguage::ZhTw)),
        ("ChineseTraditional", Some(AppLanguage::ZhTw)),
        ("zh-TW", Some(AppLanguage::ZhTw)),
        ("zh_Hant", Some(AppLanguage::ZhTw)),
        ("japanese", Some(AppLanguage::JaJp)),
        ("  Japanese \n", Some(AppLanguage::JaJp)),
        ("ja-JP", Some(AppLanguage::JaJp)),
        ("korean", Some(AppLanguage::KoKr)),
        ("ko-KR", Some(AppLanguage::KoKr)),
        ("spanish", Some(AppLanguage::EsEs)),
        ("es-ES", Some(AppLanguage::EsEs)),
        ("french", Some(AppLanguage::FrFr)),
        ("fr-FR", Some(AppLanguage::FrFr)),
        ("german", Some(AppLanguage::DeDe)),
        ("de-DE", Some(AppLanguage::DeDe)),
        ("", None),
        ("   \r\n", None),
        ("system", None),
        ("unknown-lang", None),
    ] {
        assert_eq!(
            AppLanguage::from_installer_lang(raw),
            expected,
            "unexpected mapping for {raw:?}"
        );
    }
}
