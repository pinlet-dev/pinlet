use pinlet_core::web::{
    cookie::{filter_cookies, validate_cookie_for_url, CookieRecord, CookieReject, SameSite},
    CookiePolicy, WebUrl,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

fn cookie() -> CookieRecord {
    CookieRecord {
        name: "theme".into(),
        value: "fixture-value".into(),
        domain: "example.test".into(),
        path: "/".into(),
        secure: false,
        http_only: false,
        same_site: SameSite::Lax,
        expires_unix_s: None,
    }
}

fn check(cookie: &CookieRecord, url: &str, policy: CookiePolicy) -> Result<(), CookieReject> {
    validate_cookie_for_url(cookie, &WebUrl::parse(url).unwrap(), policy)
}

fn cookie_with(change: impl FnOnce(&mut CookieRecord)) -> CookieRecord {
    let mut cookie = cookie();
    change(&mut cookie);
    cookie
}

fn eligible(cookie: &CookieRecord) -> Result<(), CookieReject> {
    check(cookie, "https://example.test", CookiePolicy::All)
}

#[test]
fn c01_parent_domain_matches_subdomain() {
    let c = cookie_with(|record| {
        record.domain = ".example.test".into();
    });
    assert_eq!(
        check(&c, "https://app.example.test", CookiePolicy::All),
        Ok(())
    );
}

#[test]
fn c02_suffix_matches_only_at_label_boundary() {
    let c = cookie_with(|record| {
        record.domain = ".example.test".into();
    });
    assert_eq!(
        check(&c, "https://notexample.test", CookiePolicy::All),
        Err(CookieReject::DomainMismatch)
    );
}

#[test]
fn c03_host_only_requires_exact_match() {
    assert_eq!(eligible(&cookie()), Ok(()));
    assert_eq!(
        check(&cookie(), "https://app.example.test", CookiePolicy::All),
        Err(CookieReject::DomainMismatch)
    );
}

#[test]
fn c04_leading_dot_also_matches_the_domain_itself() {
    assert_eq!(
        eligible(&cookie_with(|record| {
            record.domain = ".EXAMPLE.TEST".into();
        })),
        Ok(())
    );
}

#[test]
fn c05_rejects_com() {
    let c = cookie_with(|record| {
        record.domain = "com".into();
    });
    assert_eq!(
        check(&c, "https://com", CookiePolicy::All),
        Err(CookieReject::DomainMismatch)
    );
}

#[test]
fn c06_rejects_dot_com() {
    let c = cookie_with(|record| {
        record.domain = ".com".into();
    });
    assert_eq!(
        check(&c, "https://example.com", CookiePolicy::All),
        Err(CookieReject::DomainMismatch)
    );
}

#[test]
fn c07_rejects_single_label_and_multiple_leading_dots() {
    let c = cookie_with(|record| {
        record.domain = "localhost".into();
    });
    assert_eq!(
        check(&c, "https://localhost", CookiePolicy::All),
        Err(CookieReject::DomainMismatch)
    );
    assert_eq!(
        eligible(&cookie_with(|record| {
            record.domain = "..example.test".into();
        })),
        Err(CookieReject::DomainMismatch)
    );
}

#[test]
fn c08_host_prefix_accepts_secure_host_only_root() {
    assert_eq!(
        eligible(&cookie_with(|record| {
            record.name = "__Host-color".into();
            record.secure = true;
        })),
        Ok(())
    );
}

#[test]
fn c09_host_prefix_requires_the_secure_flag() {
    assert_eq!(
        eligible(&cookie_with(|record| {
            record.name = "__Host-color".into();
        })),
        Err(CookieReject::PrefixViolation)
    );
}

#[test]
fn c10_host_prefix_rejects_leading_dot() {
    let c = cookie_with(|record| {
        record.name = "__Host-color".into();
        record.domain = ".example.test".into();
        record.secure = true;
    });
    assert_eq!(eligible(&c), Err(CookieReject::PrefixViolation));
}

#[test]
fn c11_host_prefix_requires_root_path() {
    let c = cookie_with(|record| {
        record.name = "__Host-color".into();
        record.secure = true;
        record.path = "/dashboard".into();
    });
    assert_eq!(eligible(&c), Err(CookieReject::PrefixViolation));
}

#[test]
fn c12_secure_prefix_requires_the_secure_flag() {
    let mut c = cookie_with(|record| {
        record.name = "__Secure-color".into();
    });
    assert_eq!(eligible(&c), Err(CookieReject::PrefixViolation));
    c.secure = true;
    assert_eq!(eligible(&c), Ok(()));
}

#[test]
fn c13_secure_cookie_cannot_be_imported_into_http() {
    let c = cookie_with(|record| {
        record.secure = true;
    });
    assert_eq!(
        check(&c, "http://example.test", CookiePolicy::All),
        Err(CookieReject::SecureOnInsecureUrl)
    );
}

#[test]
fn c14_allows_http_only_under_all() {
    assert_eq!(
        eligible(&cookie_with(|record| {
            record.http_only = true;
        })),
        Ok(())
    );
}

#[test]
fn c15_default_policy_rejects_http_only() {
    let c = cookie_with(|record| {
        record.http_only = true;
    });
    assert_eq!(
        check(&c, "https://example.test", CookiePolicy::NonHttpOnly),
        Err(CookieReject::HttpOnlyNotAllowed)
    );
}

#[test]
fn c16_off_policy_rejects_both_kinds() {
    for http_only in [true, false] {
        let c = cookie_with(|record| {
            record.http_only = http_only;
        });
        assert!(check(&c, "https://example.test", CookiePolicy::Off).is_err());
    }
}

#[test]
fn c17_oversized_name_is_rejected() {
    let mut c = cookie_with(|record| {
        record.name = "x".repeat(4096);
    });
    assert_eq!(eligible(&c), Ok(()));
    c.name.push('x');
    assert_eq!(eligible(&c), Err(CookieReject::TooLarge));
}

#[test]
fn c18_value_limit_counts_utf8_bytes() {
    let mut c = cookie_with(|record| {
        record.value = "é".repeat(2048);
    });
    assert_eq!(eligible(&c), Ok(()));
    c.value.push('é');
    assert_eq!(eligible(&c), Err(CookieReject::TooLarge));
}

#[test]
fn c19_rejects_empty_names_and_delimiters() {
    for name in ["", "a;b", "a=b", "a\nb"] {
        assert_eq!(
            eligible(&cookie_with(|record| {
                record.name = name.into();
            })),
            Err(CookieReject::BadName)
        );
    }
}

#[test]
fn c20_rejects_semicolon_and_controls_in_values() {
    for value in [";\t", "a;b", "a\0b", "a\nb"] {
        assert_eq!(
            eligible(&cookie_with(|record| {
                record.value = value.into();
            })),
            Err(CookieReject::BadValue)
        );
    }
}

#[test]
fn c21_caps_records_and_counts_every_rejection() {
    let url = WebUrl::parse("https://example.test").unwrap();
    let wrong = cookie_with(|record| {
        record.domain = "other.test".into();
    });
    let mut list = vec![wrong];
    list.extend(vec![cookie(); 205]);
    let (accepted, rejected) = filter_cookies(list, &url, CookiePolicy::All, 500);
    assert_eq!((accepted.len(), rejected), (200, 6));
}

#[test]
fn c22_expiry_maps_wire_seconds_or_session() {
    let c = cookie_with(|record| {
        record.expires_unix_s = Some(1_799_999_999.5);
    });
    let mut wire = serde_json::to_value(c).unwrap();
    assert_eq!(wire["expires"], json!(1_799_999_999.5));
    assert_eq!(
        serde_json::from_value::<CookieRecord>(wire.clone())
            .unwrap()
            .expires_unix_s,
        Some(1_799_999_999.5)
    );
    wire["expires"] = Value::Null;
    assert_eq!(
        serde_json::from_value::<CookieRecord>(wire)
            .unwrap()
            .expires_unix_s,
        None
    );
}

#[test]
fn c23_same_site_maps_all_wire_spellings() {
    for (string, policy) in [
        ("unspecified", SameSite::Unspecified),
        ("no_restriction", SameSite::NoRestriction),
        ("lax", SameSite::Lax),
        ("strict", SameSite::Strict),
    ] {
        assert_eq!(
            serde_json::from_value::<SameSite>(json!(string)).unwrap(),
            policy
        );
        assert_eq!(serde_json::to_value(policy).unwrap(), json!(string));
    }
    assert_eq!(
        serde_json::from_value::<SameSite>(json!("none")).unwrap(),
        SameSite::NoRestriction
    );
}

#[test]
fn c24_debug_redacts_cookie_names_values_and_paths() {
    let c = cookie_with(|record| {
        record.name = "fixture-identifier".into();
        record.path = "/private-fixture".into();
    });
    let debug = format!("{c:?}");
    assert!(debug.contains("***"));
    for private in [&c.name, &c.value, &c.path] {
        assert!(!debug.contains(private));
    }
}

#[test]
fn c25_acceptance_matches_shared_browser_vectors() {
    #[derive(Deserialize)]
    struct Vectors {
        defaults: Map<String, Value>,
        vectors: Vec<Vector>,
    }
    #[derive(Deserialize)]
    struct Vector {
        name: String,
        url: String,
        policy: CookiePolicy,
        patch: Map<String, Value>,
        accepted: bool,
    }
    let vectors: Vectors =
        serde_json::from_str(include_str!("../../../../testdata/cookie_vectors.json")).unwrap();
    for vector in vectors.vectors {
        let mut fields = vectors.defaults.clone();
        fields.extend(vector.patch);
        let record = serde_json::from_value(Value::Object(fields)).unwrap();
        assert_eq!(
            check(&record, &vector.url, vector.policy).is_ok(),
            vector.accepted,
            "{}",
            vector.name
        );
    }
}
