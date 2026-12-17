use serde::{Deserialize, Serialize, Serializer};

use crate::web::CookiePolicy;

use super::validate::{normalized_hex, section};

const DEFAULT_GLOW: &str = "#00E5FF";
const MAX_IDLE_MS: u32 = 60_000;
const MAX_COOKIE_TTL_DAYS: u32 = 365;
const MAX_CHECKPOINT_MINUTES: u32 = 1440;
const MIN_PROFILE_MB: u32 = 64;
const MAX_PROFILE_MB: u32 = 16_384;
const MAX_SUSPEND_S: u32 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    pub enabled: bool,
    pub max_widgets: u32,
    pub idle_teardown_ms: u32,
    pub restore_mode: WebRestoreMode,
    pub interactive_after_pick: bool,
    pub glow_hex: String,
    pub mute_by_default: bool,
    pub allow_clipboard_read: bool,
    pub session_cookie_ttl_days: u32,
    pub cookie_checkpoint_min: u32,
    pub profile_max_mb: u32,
    pub suspend_hidden_after_s: u32,
    pub height_trim: bool,
    pub smartscreen_checks: bool,
    pub companion: CompanionConfig,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebRestoreMode {
    Dormant,
    #[default]
    #[serde(other)]
    Immediate,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompanionConfig {
    pub enabled: bool,
    #[serde(serialize_with = "serialize_cookie_policy")]
    pub cookie_policy: CookiePolicy,
    pub extension_ids: Vec<String>,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_widgets: 6,
            idle_teardown_ms: 3000,
            restore_mode: WebRestoreMode::Immediate,
            interactive_after_pick: false,
            glow_hex: DEFAULT_GLOW.to_owned(),
            mute_by_default: true,
            allow_clipboard_read: false,
            session_cookie_ttl_days: 14,
            cookie_checkpoint_min: 30,
            profile_max_mb: 1024,
            suspend_hidden_after_s: 60,
            height_trim: false,
            smartscreen_checks: true,
            companion: CompanionConfig::default(),
        }
    }
}

impl WebConfig {
    pub fn validated(mut self) -> Self {
        self.max_widgets = self.max_widgets.clamp(1, 12);
        self.idle_teardown_ms = self.idle_teardown_ms.min(MAX_IDLE_MS);
        self.glow_hex = normalized_hex(&self.glow_hex).unwrap_or_else(|| DEFAULT_GLOW.to_owned());
        self.session_cookie_ttl_days = self.session_cookie_ttl_days.min(MAX_COOKIE_TTL_DAYS);
        self.cookie_checkpoint_min = self.cookie_checkpoint_min.min(MAX_CHECKPOINT_MINUTES);
        self.profile_max_mb = self.profile_max_mb.clamp(MIN_PROFILE_MB, MAX_PROFILE_MB);
        self.suspend_hidden_after_s = self.suspend_hidden_after_s.min(MAX_SUSPEND_S);
        let mut seen = std::collections::HashSet::new();
        self.companion.extension_ids.retain(|id| {
            id.len() == 32
                && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
                && seen.insert(id.clone())
        });
        self
    }
}

pub(super) fn normalize_toml(table: &mut toml::Table) -> bool {
    let Some(web) = section(table, "web") else {
        return false;
    };
    let mut changed = false;
    for (name, min, max) in [
        ("max_widgets", 1, 12),
        ("idle_teardown_ms", 0, MAX_IDLE_MS),
        ("session_cookie_ttl_days", 0, MAX_COOKIE_TTL_DAYS),
        ("cookie_checkpoint_min", 0, MAX_CHECKPOINT_MINUTES),
        ("profile_max_mb", MIN_PROFILE_MB, MAX_PROFILE_MB),
        ("suspend_hidden_after_s", 0, MAX_SUSPEND_S),
    ] {
        changed |= super::validate::clamp_integer(web, name, i64::from(min), i64::from(max));
    }
    changed
}

fn serialize_cookie_policy<S: Serializer>(
    policy: &CookiePolicy,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(match policy {
        CookiePolicy::Off => "off",
        CookiePolicy::NonHttpOnly => "non_http_only",
        CookiePolicy::All => "all",
    })
}
