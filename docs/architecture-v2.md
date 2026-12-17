# Pinlet v2.0 — Web Spatial Portal: Engineering Architecture & Implementation Design

> **Audience:** project maintainers and contributors.
> **Relationship to v1:** this document is a **delta** on `docs/architecture.md` (v1.0). Where v2 is silent, v1 is normative. Where v2 and v1 conflict, v2 wins **only** for the items listed in §1.2 ("Modified" column). The v1 milestones were M1–M8; v2 adds **M9, M10, M11-A, M11-B**.
> **Document status:** v2.0-design, Windows-only (the HAL keeps the macOS/Linux ports possible; web widgets report `capabilities.web_widgets = false` there).

---

## 0. Read This First

### 0.1 Authoring assumptions (must be reconciled in M9 step 0)

The repository mappings and verified baseline are recorded in
[ADR 0030](adr/0030-v2-reconciliation.md). Use the existing definitions and serialized v1 modes.

| # | Assumption | Verification / reconciliation |
|---|---|---|
| A0 | This document was written against the **text** of `docs/architecture.md` v1.0 (which already references M8 artefacts such as ADR 0023). The live repository could not be inspected while authoring. | M9 **step 0** (`reconcile`): diff every v1 type/trait/file named in this document against the repo; write the result to `docs/adr/0030-v2-reconciliation.md` (table: *document name → real name → action*). **Where the repo differs from the names below, adapt the implementation to the repo and update this document; never rename repo items to match this document.** |
| A1 | `state.json` v1 is `{ "schema_version": 1, "widgets": [PersistedWidget…] }` (v1 §M7: "read state.json (versioned)"). | `widget/persist.rs` is authoritative; §6 migration is written at `serde_json::Value` level so it tolerates cosmetic differences. A bare array is treated as schema 0 → 1 → 2. |
| A2 | The UI thread is a **COM STA** (`ComScope` calls `CoInitializeEx(COINIT_APARTMENTTHREADED)`). WebView2 requires STA. | If v1 used MTA, M10 changes `ComScope` for the UI thread; D3D/D2D/DComp are unaffected. |
| A3 | `reducer.rs`, `executor.rs`, `widget_proc.rs`, `widget_window.rs`, `state.rs` may already be close to 600 lines. | M9 step 0 runs `scripts/check-file-size --report`; any file **> 480 lines** that v2 must touch is split by a **behaviour-neutral refactor commit first** (§1.6). |
| A4 | The `windows` crate pin is `0.61`/`0.62` (v1 §1.2: "pin the real latest at M1"). | `webview2-com` must resolve to **the same single `windows` version** (`cargo tree -d -p pinlet-platform-windows` shows no duplicate `windows`/`windows-core`). Pick the `webview2-com` release whose `windows` requirement matches the workspace pin (the 0.39.x line targets `windows 0.62`); if the workspace pin is older, bump `windows` in a dedicated PR before M10. |

### 0.2 Three deliberate deviations from the brief (with reasons)

1. **Browser extension → Named Pipe goes through a Native Messaging relay.** A Chrome/Edge extension **cannot open a Windows named pipe** (no such API). The only sanctioned extension→local-process channels are Native Messaging (stdio) or `localhost` HTTP/WebSocket. The latter would add network code to Pinlet and violate v1's "no network code, no `ws2_32` import" Definition-of-Done item. Therefore: `extension → (Native Messaging stdio) → pinlet.exe in relay mode → \\.\pipe\PinletWebClip → Pinlet`. The pipe endpoint, protocol and security are exactly as requested; the relay is the one extra hop the browser forces (§5.2).
2. **Clipping uses a compositor offset by default, with CSS injection as layer 3 and an opt-in strategy.** Your design ("lock `viewport_width` + `transform: translate(-offset_x,-offset_y)` + hide scrollbars") is kept in full, but the *primary* mechanism is a `translate` on the **DirectComposition visual that hosts WebView2** plus a rectangle clip — mathematically identical to the CSS translate, but with no DOM mutation, no breakage of `position:fixed`/sticky/`vh` layouts, and exact mouse mapping. The CSS `transform` path (`ClipStrategy::CssTransform`) is specified as the opt-in *low-GPU* strategy and ships only if spike S7 proves it layout-identical (§3.2, §8.1); the CSS translate value is computed and injected in every case.
3. **Cookies: the extension can read HttpOnly cookies (`chrome.cookies`), `document.cookie` cannot.** Your requirement ("non-HttpOnly cookies") is the **default** (`CookiePolicy::NonHttpOnly`). Because most session tokens are HttpOnly, login transfer will often be partial; the **primary login path is the persistent shared profile** (log in once inside any widget, in Interactive mode). `CookiePolicy::All` exists as an explicit, per-site-consented opt-in (§2.7).

### 0.3 Decision log (continues v1's D1–D17)

| # | Fork | **Decision** | Rationale |
|---|---|---|---|
| D18 | Web engine | **Edge WebView2 Evergreen Runtime, already present on Win11 (and on current Win10)**, via `webview2-com`; **no bootstrapper, no fixed-version runtime bundled** | Zero installer growth. Missing runtime ⇒ feature disabled with a toast + link; v1 features unaffected. |
| D19 | WebView2 hosting mode | **Visual (composition) hosting**: `ICoreWebView2CompositionController` rendering into an `IDCompositionVisual` we own | Opacity (`IDCompositionVisual3::SetOpacity`), rounded clip, offset/clip portal, glow overlay and `WS_EX_NOREDIRECTIONBITMAP` all keep working exactly like v1; in Pin mode our HWND gets every mouse message (no child HWND to swallow them). |
| D20 | v1 `webview2` rejection (D4) | **Not reversed.** Settings/splash/picker chrome remain `pinlet-ui` + D2D. WebView2 is used **only** for web widgets and the web picker page. | Keeps idle baseline and "no WebView2 until a web widget exists". |
| D21 | Engine lifetime | **Lease-counted, lazy, drained after a 3 s grace**, full teardown incl. `BrowserProcessExited` wait | Memory-reclamation requirement. |
| D22 | Profile | **One shared persistent profile** `%LOCALAPPDATA%\Pinlet\WebViewProfile` (portable: `.\data\WebViewProfile`) | Login shared across widgets. |
| D23 | Session cookies | **Promoted to persistent (TTL 14 d) for hosts that own a saved clip**, checkpointed before every teardown | Chromium discards session cookies when the last WebView closes; D21 would otherwise log the user out every time. |
| D24 | Layout lock | **Virtual viewport = source `viewport_width × viewport_height` CSS px; the widget is a porthole onto it** | Responsive layouts never reflow when the mini-window is resized. |
| D25 | Scale sync | **`RasterizationScale = k` (physical px per CSS px); `ZoomFactor` pinned at 1.0** | `ZoomFactor` is persisted per-origin in a shared profile and changes the layout viewport; `RasterizationScale` does neither. (`ZoomFactor` formulas kept as fallback, §3.7.) |
| D26 | Interactive entry/exit | **Process-local state machine in core (`web/input_mode.rs`), Win32 effects executed by `web_widget/focus.rs`** | Headless-testable focus logic (rows `t30…`). |
| D27 | Browser bridge | **MV3 extension → Native Messaging → `pinlet.exe` relay mode → Named Pipe**; opt-in, no network | See §0.2-1. |
| D28 | Pipe I/O | **Overlapped I/O serviced from the existing UI message loop (one extra wait handle), no new thread** | Idle thread budget stays ≤ 4. |
| D29 | New dependencies | **`webview2-com` only** (platform-windows, optional feature `web`). No `url`, no `reqwest`, no `tokio`, no `idna`. | Hand-rolled `WebUrl` validator; cargo-deny stays trivial. |
| D30 | Contingency | **If in-process residue after teardown exceeds budget (§1.7), move the engine into a child process `pinlet.exe --web-host`** behind the same `WebWidgetEngine` trait | Only triggered by failing acceptance gate **G-MEM-2**; documented, not built. |

### 0.4 Non-goals of v2.0

Cross-origin **iframe-only** clips (clip is always of the top-level page); Firefox/Safari extensions; macOS/Linux web widgets; audio routing UI (clips are **muted by default**); non-uniform stretching of web content; touch/pen input forwarding; extension store publication (ships as an unpacked extension folder).

---

# Chapter 1 — Layered Evolution and Compatibility Boundaries

## 1.1 Layer diagram (what changes, what is frozen)

```
                         ┌───────────────────────────── pinlet-app (binary) ─────────────────────────────┐
                         │ main.rs ─ cli.rs (+ --native-host autodetect, --web-clip debug)              │
                         │ executor.rs (routes by widget kind) ─ web_executor.rs (NEW) ─ native_host.rs  │
                         └───────┬───────────────────────────────────────────────────────┬───────────────┘
                                 │ Platform trait calls                                  │ relay mode: std::fs pipe client
        ┌────────────────────────▼───────────────────────────┐                           │ (no unsafe, no Win32 crate)
        │ pinlet-platform-windows   (ALL unsafe lives here)   │◄──────────────────────────┘
        │  v1: gfx/ capture/ overlay/ ui_host/ runtime/ …     │
        │  v2: web_widget/ (feature "web")  ← webview2-com    │
        │       ├ engine / lease / profile / teardown         │
        │       ├ host / composition / portal_apply / input   │
        │       ├ window / focus / chrome_render              │
        │       ├ cookies / session_cookies                   │
        │       ├ web_picker_window / web_picker_render       │
        │       └ ingress/{pipe_server, client_verify, viewport_probe, nm_register}
        └────────────────────────▲───────────────────────────┘
                                 │ implements
        ┌────────────────────────┴───────────────────────────┐
        │ pinlet-platform  (HAL: traits only)                 │
        │  v1 traits unchanged;  v2: web.rs (WebWidgetEngine, │
        │  WebPicker, ClipIngress)  + Platform.web field      │
        └────────────────────────▲───────────────────────────┘
                                 │
        ┌────────────────────────┴───────────────────────────┐        ┌─────────────────────┐
        │ pinlet-core  (pure; ZERO Win32/COM/webview types)   │        │ pinlet-ui (unchanged │
        │  v1: geometry config hotkey widget selection export │        │  except M11-A:       │
        │                                                     │        │  settings/pages/web) │
        │      controller{event,command,state,reducer}        │        └─────────────────────┘
        │  v2: web/ (clip portal css input_mode cookie        │
        │            protocol frame placement picker url)     │
        │      controller/{web_event,web_command,web_state,   │
        │                  web_reducer}   config/web.rs       │
        └─────────────────────────────────────────────────────┘
```

**The single idea that keeps core pure:** a web widget is *not* a capture stream. Core models it as one more `LiveSource` variant whose **pixels never exist in core**; core owns only the *model* (URL, viewport, region, scale, input mode, cookies-as-data) and the *decisions* (reducer rows). Everything that touches a `HWND`, a COM pointer or a Chromium process sits behind the new HAL trait `WebWidgetEngine`.

## 1.2 Compatibility contract

| Category | Items | Rule |
|---|---|---|
| **FROZEN** (no signature or behaviour change; v1 tests `t01…t29` must pass **unmodified**) | `geometry/*`, `Opacity`, `hit_test()`, `constrain_aspect`, `scaled_frame`, `WidgetRegistry`, `ConfigStore`, `HotkeySpec`, all v1 `AppEvent`/`AppCommand` variants, `ScreenCapturer`, `CaptureStream`, `WindowOverlayEngine`, `TrayService`, `UiHost`, `Painter`, the v1 widget window class `PinletWidget`, DXGI/WGC backends | CI job **`v1-regression`** runs `cargo test -p pinlet-core -- t01 t02 … t29` by name list and `cargo build --no-default-features` (see §1.7). |
| **ADDITIVE** (new variants/fields/methods, defaults preserve v1 behaviour) | `LiveSource::WebClip`; `WidgetAction::Web(..)`; `AppEvent::Web(..)`; `AppCommand::Web(..)`; `HotkeyAction::{BeginWebSelection, ToggleWebInteractive}`; `HotkeyConfig` 2 fields; `AppConfig.web`; `TrayCommand::PinWebRegion`; `TrayMenuModel` 1 field; `PlatformCapabilities` 3 fields; `PlatformPaths.web_profile_dir`; `Platform.web`; `ClipboardService::get_text` (default method); `ExportSource::Image(Box<CpuImage>)`; `SettingsChange::{ClearWebData, OpenWebRuntimePage}`; `CliArgs` flags (`--debug-web-clip …`, `--unregister-native-host`) | Every new struct field is `#[serde(default)]`; every new enum variant is handled in exhaustive `match`es by the **compiler** (no `_ =>` wildcard may be added to v1 matches to silence it). |
| **MODIFIED** (v2 overrides v1 text) | v1 D4/§1.1 "rejected: WebView2" → *only for web widgets* (D20). v1 §1.3 budgets → §1.7 below. v1 §8.3 item 6 "no network code" → rephrased: **Pinlet's own code imports no networking API**; the WebView2 runtime (separate processes) performs user-requested page loads. v1 `MAIN` idle threads ≤ 4 → unchanged. `state.json` schema 1 → 2 (§6). `config.toml` schema 1 → 2 (additive). | Update `docs/privacy.md`, `README` FAQ, `docs/config-reference.md` in M11-B. |

## 1.3 Core extensions (normative signatures — `pinlet-core`)

```rust
// widget/state.rs  (MODIFIED, additive)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LiveSource {
    ScreenRegion { monitor: MonitorId, rect: ScreenRect },                 // unchanged
    Window { window: WindowToken, crop: ScreenRect, title_hint: String, fallback_region: ScreenRect }, // unchanged
    /// v2. A detached web page rendered by the platform web engine. NOT a capture stream.
    /// Boxed: keeps `LiveSource` small (clippy::large_enum_variant).
    WebClip(Box<WebClipSpec>),
}
impl LiveSource { pub fn is_web(&self) -> bool; }                          // (M9)

impl WidgetState {
    pub fn web_clip(&self) -> Option<&WebClipSpec>;                        // (M9)
    /// frame = exact placement rect (physical px). source_size = round(region_css * k0).
    /// refresh = Manual (meaningless for web), lock_aspect = true, always_on_top from defaults.
    pub fn from_web_clip(id: WidgetId, spec: WebClipSpec, frame: ScreenRect, k0: f32,
                         defaults: &WidgetDefaults, now_ms: u64) -> Self;   // (M9)
    /// k = physical px per CSS px = (frame.w / region.w). Pure.
    pub fn web_scale_k(&self) -> Option<f32>;                              // (M9)
}
```

```rust
// web/clip.rs
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CssPoint { pub x: f32, pub y: f32 }
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CssRect  { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }     // viewport-relative CSS px
impl CssRect {
    pub fn clamp_inside(&self, vp: &SourceViewport) -> CssRect;            // never empty (min 8x8 css px)
    pub fn right(&self) -> f32; pub fn bottom(&self) -> f32;
}

/// The source browser's layout viewport at capture time. This is the "locked viewport".
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceViewport {
    pub width_css: u32,          // window.innerWidth  (includes classic scrollbar)  -- the locked width
    pub height_css: u32,         // window.innerHeight
    pub dpr: f32,                // devicePixelRatio at capture (OS scale * browser zoom)
    pub scrollbar_w_css: u16,    // innerWidth - documentElement.clientWidth (0 for overlay scrollbars)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClipStrategy { #[default] VisualOffset, CssTransform }
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScrollbarPolicy { #[default] TransparentGutter, Hide, Native }
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CookiePolicy { Off, #[default] NonHttpOnly, All }
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipOrigin { Picker, Chrome, Edge, Debug }
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UserAgentKind { #[default] Desktop, Default }                      // Desktop = never mobile UA

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WebClipSpec {
    pub url: WebUrl,
    pub viewport: SourceViewport,
    pub region: CssRect,                    // within `viewport`
    pub scroll: CssPoint,                   // document scroll at capture (best-effort restore, §3.8)
    #[serde(default)] pub strategy: ClipStrategy,
    #[serde(default)] pub scrollbar: ScrollbarPolicy,
    #[serde(default)] pub cookie_policy: CookiePolicy,   // used by "Re-sync login"
    pub origin: ClipOrigin,
    #[serde(default = "yes")] pub muted: bool,           // default true
    #[serde(default)] pub reload_every_s: Option<u32>,   // None = never; 5..=86400 when Some
    #[serde(default)] pub user_agent: UserAgentKind,
    #[serde(default)] pub title_hint: String,
    #[serde(default)] pub hide_selectors: Vec<String>,   // ≤ 16 CSS selectors × 200 chars; injected as display:none (§3.6)
}
impl WebClipSpec { pub fn validated(self) -> Result<Self, ClipError>; }     // (M9) repairs ranges, rejects bad URL / selectors
```

```rust
// web/url.rs — hand-rolled, no `url` crate
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WebUrl(String);
#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq)]
pub enum UrlError { #[error("empty")] Empty, #[error("too long")] TooLong, #[error("scheme not allowed")] Scheme,
                    #[error("missing host")] Host, #[error("control characters")] Control }
impl WebUrl {
    /// Accepts only http/https, ≤ 2048 bytes, non-empty host, no ASCII control chars, no `\`.
    pub fn parse(s: &str) -> Result<WebUrl, UrlError>;
    pub fn as_str(&self) -> &str;
    pub fn host(&self) -> &str;                  // lower-cased, without port/userinfo
    pub fn is_secure(&self) -> bool;
    /// Clipboard text → URL: first whitespace-separated token; adds "https://" to bare "host.tld/path";
    /// strips surrounding <> "" '' and trailing punctuation. None if nothing URL-like.   (Entry A)
    pub fn from_clipboard_text(text: &str) -> Option<WebUrl>;
}
```

```rust
// web/input_mode.rs — see Chapter 4 for the transition table
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]   // NEVER serialized: a restored clip is always Pin
pub enum WebInputMode { #[default] Pin, Interactive }
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EnterVia { ContextMenu, Hotkey, Tray, Picker }
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExitReason { EscKey, FocusLost, MenuToggle, HotkeyToggle, ClickThroughEnabled, Hidden,
                      OtherWidgetEntered, WidgetClosing, EngineLost, ForegroundDenied }
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModeRequest { Enter(EnterVia), Exit(ExitReason), ForegroundAcquired, ForegroundDenied,
                       ImeComposing(bool) }
/// Win32-agnostic side effects the platform must perform, in order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InputEffect { DropNoActivate, RestoreNoActivate, RequestForeground, FocusWeb, BlurWeb,
                       ReleaseMouseCapture, SendMouseLeave, GlowOn, GlowOff, RestorePreviousForeground }
pub struct InputCtx { pub interaction: Interaction, pub visible: bool, pub health_ok: bool,
                      pub ime_composing: bool, pub other_interactive: Option<WidgetId> }
/// Pure transition function. (M9)
pub fn next_mode(cur: WebInputMode, req: ModeRequest, ctx: &InputCtx) -> (WebInputMode, Vec<InputEffect>);
```

```rust
// controller/web_event.rs  (≤ 150 lines)
pub enum WebEvent {
    Engine(EngineEvent),                                           // Warming | Warm | Draining | Cold | Failed{reason}
    Created { id: WidgetId },
    CreateFailed { id: WidgetId, error: WebErrorInfo },
    Page { id: WidgetId, event: PageEvent },                       // Title(String) | NavStarted | NavDone | NavFailed{code} | ProcessFailed{kind} | Crashed
    Mode { id: WidgetId, req: ModeRequest },                       // produced by web_widget/window_proc + focus
    ClipRequested { conn: IngressConnId, req: Box<ClipCreateRequest> },   // Entry B
    PickerOutcome(PickerOutcome),                                  // Entry A: Completed{..} | Cancelled | Failed(String)
    Preview { request_id: u64, result: Result<Box<CpuImage>, String> },
    CookiesApplied { id: WidgetId, applied: u32, rejected: u32 },
    CompanionState(CompanionState),                                // Off | Listening | Error(String)
    ClipboardText(Option<String>),                                 // reply to WebCommand::ReadClipboardForPicker (Entry A)
    CookieRefreshRequested { conn: IngressConnId, req: Box<RefreshCookiesRequest> },   // Entry B `clip.refresh_cookies`
}
// widget/geometry/opacity/scale events from web windows reuse v1 `AppEvent::Widget{ id, WidgetEvent::{Moved,Resized,OpacityWheel,ScaleWheel,ContextAction} }`
// so v1 reducer rows 13–16 apply unchanged.  `WidgetAction::Web(WebWidgetAction)` carries web-only menu actions.

pub enum WebWidgetAction { ToggleInteractive, Reload, Back, Forward, ToggleMute, OpenInBrowser,
                           CopyUrl, ResyncLogin, ResetViewport, ClearSiteData }
```

```rust
// controller/web_command.rs (≤ 160 lines)
pub enum WebCommand {
    Create(Box<WebCreate>),                           // { state: WidgetState, cookies: Vec<CookieRecord>, handoff: Option<HandoffToken> }
    ApplyGeometry { id: WidgetId, k: f32, frame: ScreenRect, commit: GeometryCommit },   // Live (during drag) | Final
    SetInputMode { id: WidgetId, mode: WebInputMode, effects: Vec<InputEffect> },
    Nav { id: WidgetId, action: NavAction },          // Reload | Back | Forward | Go(WebUrl)
    SetMuted { id: WidgetId, muted: bool },
    SyncCookies { id: WidgetId, cookies: Vec<CookieRecord> },
    ToggleInteractiveAtCursor,                        // hotkey → platform resolves the widget under the cursor
    ReadClipboardForPicker,                           // platform reads CF_UNICODETEXT once, answers WebEvent::ClipboardText
    BeginPicker { url: WebUrl },
    CancelPicker,
    CapturePreview { id: WidgetId, request_id: u64 },
    ReplyIngress { conn: IngressConnId, reply: ClipReply },
    SetCompanion { enabled: bool },
    ClearWebData { scope: ClearScope },               // AllSites | Site(String)
    OpenExternal { url: WebUrl },
    Shutdown,                                       // t75
}
// AppCommand gains exactly ONE variant:  AppCommand::Web(WebCommand)
// AppEvent   gains exactly ONE variant:  AppEvent::Web(WebEvent)
```

**Reducer extension strategy (keeps `reducer.rs` < 600 lines):** `reducer.rs` gains **≤ 25 lines**: (a) `AppEvent::Web(ev) => web_reducer::handle(&mut self.state, ev)`; (b) the two new `HotkeyAction`/`TrayCommand` arms delegate to `web_reducer::on_hotkey` / `on_tray`; (c) after the existing widget-event arms, `web_reducer::after_widget_event(&mut self.state, id, &ev, &mut cmds)` (emits `WebCommand::ApplyGeometry` when a web widget moved/resized/scaled, applies `Interaction::ClickThrough ⇒ forced Pin`, etc.); (d) `QuitRequested` appends `web_reducer::shutdown(&state)`. All logic lives in `controller/web_reducer.rs` (≤ 520 lines; if it grows, split into `web_reducer_ingress.rs` + `web_reducer_mode.rs`).

```rust
// controller/web_state.rs
#[derive(Default)]
pub struct WebState {
    pub engine: EngineView,                                   // mirror of platform engine state (Cold/Warming/Warm/Draining/Failed)
    pub modes: HashMap<WidgetId, WebInputMode>,
    pub interactive: Option<WidgetId>,                        // at most one (only one foreground window)
    pub ime_composing: HashSet<WidgetId>,
    pub picker: PickerView,                                   // Idle | Active
    pub companion: CompanionState,
    pub pending_clips: HashMap<IngressConnId, PendingClip>,   // awaiting Created/CreateFailed → ReplyIngress
    pub next_preview_id: u64,
}
// AppState gains `pub web: WebState` (Default). Lifecycle / Interactive (Idle|Selecting) regions are untouched;
// the picker is a THIRD orthogonal region: PickerView, mutually exclusive with `Interactive::Selecting`.
```

## 1.4 HAL extensions (`pinlet-platform`, traits + plain data only)

```rust
// pinlet-platform/src/web.rs  (≤ 300 lines)
// WebCreate and its command payload types are defined in core and re-exported here.
#[derive(Clone, Debug, PartialEq)]
pub enum WebRuntimeInfo { Available { version: String }, Missing, Disabled /* feature off / non-Windows */ }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebEngineState { Cold, Warming, Warm, Draining, Failed }

#[derive(thiserror::Error, Debug, Clone)]
pub enum WebError {
    #[error("WebView2 runtime missing")]             RuntimeMissing,
    #[error("profile is locked by another process")] ProfileLocked,
    #[error("engine creation failed: {0}")]          Engine(String),
    #[error("controller creation failed: {0}")]      Controller(String),
    #[error("navigation blocked: {0}")]              Blocked(String),
    #[error("too many web widgets (max {0})")]       LimitReached(u32),
    #[error("unsupported: {0}")]                     Unsupported(String),
    #[error("platform error: {0}")]                  Platform(String),
}

pub struct WebCreate { pub state: WidgetState, pub cookies: Vec<CookieRecord>, pub handoff: Option<HandoffToken>,
                       pub wheel_opacity_step: f32, pub web: WebConfig }

/// UI-thread only (STA). Asynchronous completions come back as `AppEvent::Web(..)` through the EventSink given at construction.
pub trait WebWidgetEngine {
    fn runtime_info(&self) -> WebRuntimeInfo;
    fn engine_state(&self) -> WebEngineState;
    fn live_count(&self) -> usize;
    /// Starts the engine if Cold (lease +1). Returns immediately; `Web(Created|CreateFailed)` follows.
    fn create(&mut self, spec: WebCreate) -> Result<(), WebError>;
    fn apply_patch(&mut self, id: WidgetId, patch: WidgetPatch);               // frame/opacity/topmost/visible/title…
    fn apply_geometry(&mut self, id: WidgetId, k: f32, frame: ScreenRect, commit: GeometryCommit);
    fn set_input_mode(&mut self, id: WidgetId, mode: WebInputMode, effects: &[InputEffect]);
    fn navigate(&mut self, id: WidgetId, action: NavAction);
    fn set_muted(&mut self, id: WidgetId, muted: bool);
    fn sync_cookies(&mut self, id: WidgetId, cookies: Vec<CookieRecord>);
    fn toggle_interactive_at_cursor(&mut self);
    fn capture_preview(&mut self, id: WidgetId, request_id: u64);              // async → WebEvent::Preview
    fn clear_data(&mut self, scope: ClearScope);
    fn destroy(&mut self, id: WidgetId);                                       // lease −1; may start Draining
    fn shutdown(&mut self);                                                    // synchronous full teardown (app quit)
    fn next_deadline(&self) -> Option<std::time::Instant>;                     // drain / reload / retry timers → message loop
    fn on_timer(&mut self, now: std::time::Instant);
}

pub struct WebPickRequest { pub url: WebUrl, pub monitor: MonitorInfo, pub accent: [u8;3], pub web: WebConfig }
pub trait WebPicker {                                                          // Entry A
    fn begin(&mut self, req: WebPickRequest) -> Result<(), WebError>;          // → WebEvent::PickerOutcome
    fn cancel(&mut self);
    fn is_active(&self) -> bool;
}

pub trait ClipIngress {                                                        // Entry B
    fn start(&mut self) -> Result<(), String>;                                 // opens \\.\pipe\PinletWebClip
    fn stop(&mut self);
    fn reply(&mut self, conn: IngressConnId, reply: ClipReply);
    fn register_native_host(&mut self, extension_ids: &[String]) -> Result<(), String>;   // HKCU + manifest json
    fn unregister_native_host(&mut self) -> Result<(), String>;
    fn wait_handle(&self) -> Option<RawWaitHandle>;                            // added to MsgWaitForMultipleObjectsEx
    fn on_signaled(&mut self);
}

// lib.rs additions
pub struct Platform { /* v1 fields unchanged, plus: */
    pub web: Box<dyn WebWidgetEngine>, pub web_picker: Box<dyn WebPicker>, pub ingress: Box<dyn ClipIngress> }
// `NullWebEngine`, `NullPicker`, `NullIngress` (returning WebRuntimeInfo::Disabled / Err("unsupported")) live in pinlet-platform
// so every port and the `--no-default-features` build compile unchanged.

// controller/state.rs additions, re-exported by HAL capabilities.rs (Default = false/None → v1 semantics)
pub struct PlatformCapabilities { /* … */ pub web_widgets: bool, pub web_runtime_version: Option<String>, pub companion_ingress: bool }
// clipboard.rs
pub trait ClipboardService { fn set_image(..)->..; fn get_text(&mut self) -> Result<Option<String>, String> { Ok(None) } }
// paths.rs : PlatformPaths gains `web_profile_dir: PathBuf`, `native_host_dir: PathBuf`
```

## 1.5 How the 600-line rule is kept (mechanics, not a wish)

1. **One responsibility per file** (table §1.6). No file is allowed to be created without a row there.
2. **Budget column**: each new file lists a *target* (≤ 350) and a *hard cap* (≤ 600). CI `scripts/check-file-size.*` fails at 600 and **warns at 500**; M9 adds `--report` (top-20 longest files) to the PR template.
3. **Pre-emptive split (M9 step 0):** the existing files below are split *before* v2 code lands if they exceed 480 lines: `controller/reducer.rs` → `reducer.rs` + `reducer_widget.rs`; `app/executor.rs` → `executor.rs` + `executor_widget.rs`; `overlay/widget_proc.rs` → `widget_proc.rs` + `widget_proc_input.rs`. These are mechanical moves with **zero behaviour change**, verified by the unchanged v1 test suite.
4. **Extension JavaScript** follows a 400-line cap (`scripts/check-file-size` extended to `extension/**/*.js`).
5. **Growth hooks, not growth:** v2 never edits a v1 file by more than ~25 lines (a delegating call). New logic always lands in a new file.

## 1.6 Directory-tree delta and line budgets

```
crates/pinlet-core/src/
├── i18n/
│   ├── mod.rs                 locale resolution and string contracts                   450
│   └── {en_us,zh_cn,zh_tw,ja_jp,ko_kr,es_es,fr_fr,de_de}.rs   per-language dictionaries  220 each
├── web/
│   ├── mod.rs                 re-exports                                              target 40
│   ├── url.rs                 WebUrl, UrlError, from_clipboard_text                    260 / cap 400
│   ├── clip.rs                WebClipSpec, CssRect, SourceViewport, enums              280
│   ├── portal.rs              PortalInput/PortalGeometry, resize policy math  (§3)      420 / cap 560
│   ├── portal_css.rs          CSS injection builder (golden-string tests)               220
│   ├── input_mode.rs          WebInputMode machine, InputEffect  (§4)                   340
│   ├── cookie.rs              CookieRecord, validate_cookie_for_url, mapping rules      320
│   ├── protocol.rs            ClipCreateRequest/ClipReply, validate()  (§5.2)           360
│   ├── frame.rs               length-prefixed JSON FrameDecoder/encoder                 180
│   ├── placement.rs           estimate_placement() from browser metrics                 220
│   ├── picker.rs              PickerMachine (Browse/Select/Commit)  (§5.1)              300
│   └── persist_v2.rs          PersistedWebState + state.json v1→v2 migration (§6)       320
├── config/web.rs              WebConfig (+defaults/validate)                            140
├── controller/{web_event,web_command,web_state}.rs                                      150/160/80
└── controller/web_reducer.rs  dispatch, picker and engine state                        500 / cap 520

crates/pinlet-core/src/controller/{web_reducer_ingress.rs,web_reducer_mode.rs}           320 / 380
crates/pinlet-core/src/controller/web_reducer_ui.rs                                    130
crates/pinlet-core/src/controller/window_monitor.rs                                    420
crates/pinlet-core/src/widget/hit_test_web.rs                                          180
crates/pinlet-core/tests/v25_web_and_window_monitor.rs                                 460
crates/pinlet-core/tests/v25_window_monitor_minimize.rs                                340
crates/pinlet-core/tests/v25_widget_launcher.rs                                        220
crates/pinlet-core/tests/v25_web_audio.rs                                              320
crates/pinlet-core/tests/v25_always_on_top.rs                                          380
crates/pinlet-core/tests/web_m9.rs                                                      100
crates/pinlet-core/tests/web_m9/{model,portal,picker,cookies,wire,persist_config,
                               reducer,reducer_focus,reducer_intake,reducer_lifecycle}.rs
                                                                                       470 each / cap 520
crates/pinlet-platform/src/{web.rs, web_ingress.rs(IngressConnId, ClipReply glue)}       300 / 90
crates/pinlet-platform-windows/src/system/locale.rs                                     80
crates/pinlet-platform-windows/src/system/capture_affinity.rs                           120
crates/pinlet-platform-windows/src/system/window_cloak.rs                               500
crates/pinlet-platform-windows/src/browser_probe_clipboard.rs                           240
crates/pinlet-platform-windows/src/overlay/widget_window/native_tests/capture_affinity_tests.rs   60
crates/pinlet-app/src/persist/migration.rs                                               120

crates/pinlet-platform-windows/src/web_widget/          (module compiled only with feature "web")
├── mod.rs                     impl WebWidgetEngine for WindowsWebEngine (thin dispatch)         300
├── runtime_probe.rs           GetAvailableCoreWebView2BrowserVersionString                      120
├── env_options.rs             AdditionalBrowserArguments, language, options object              150
├── engine.rs                  EngineCore state machine, lease counter, drain timer               430
├── engine_creation.rs         environment and controller creation on the STA                    240
├── engine_lifecycle.rs        execute teardown, cookie checkpoints, and profile operations      300
├── engine_input.rs            choose the input target and execute mode commands                  180
├── engine_picker.rs           picker lease, controller creation and handoff tokens              360
├── engine_tests.rs            phase, lease, and teardown tests                                 360
├── phase.rs                   pure EnginePhaseMachine transitions and deadlines                130
├── callbacks.rs               STA completion payloads and EventSink wakeups                     100
├── lease.rs                   Lease RAII guard                                                   100
├── profile.rs                 UDF path, lock detection, clear data                               220
├── teardown.rs                ordered teardown + BrowserProcessExited wait + memtrim             210
├── host.rs                    WebWidgetHost { controller, composition ctrl, tokens }             560
├── host_input.rs              apply mode effects, config and animation deadlines                  230
├── host_events.rs             add_*/remove_* handlers, EventRegistrationToken registry           380
├── host_nav.rs                NavigationStarting/NewWindow/Download/Permission policy            290
├── composition.rs             DComp tree: root → portal clip → webview visual + chrome visual    330
├── portal_apply.rs            PortalGeometry → bounds/RasterizationScale/visual offset/clip      250
├── css_inject.rs              AddScriptToExecuteOnDocumentCreated + scroll restore               180
├── preview.rs                 WebView2 preview capture and IStream reader                      150
├── window.rs                  "PinletWebWidget" HWND creation, styles, affinity                  350
├── window_proc.rs             wndproc dispatch + Pin-mode paths (NCHITTEST, wheel, sizing)       500 / cap 580
├── window_proc_interactive.rs Interactive-mode paths: mouse/keyboard/IME/activation              380
├── input_forward.rs           SendMouseInput mapping, cursor, capture                            320
├── focus.rs                   executes InputEffect list: NOACTIVATE toggle, foreground, restore  360
├── activation.rs              classify foreground HWNDs and debounce external focus loss          260
├── chrome_render.rs           glow border, hover hairline, status badge (D2D, on chrome visual)  290
├── context_menu_web.rs        right-click menu (extends v1 items)                                230
├── cookies.rs                 CookieBridge over ICoreWebView2CookieManager                       340
├── session_cookies.rs         SessionCookiePromoter (checkpoint before teardown)                 190
├── tests.rs                   portal apply, policy, cookie, profile and token tests              480
├── web_picker_window.rs       Entry A window + phases                                            500
├── web_picker_render.rs       crosshair/HUD/toolbar drawing                                      320
├── picker_address_bar.rs      native Win32 EDIT popup address bar for built-in web preview       400
├── picker_compact_bar.rs      Spotlight-style floating capsule search bar (CompactBar mode)      560
├── picker_compact_render.rs   Direct2D capsule shadow, pill chrome and icon rendering            200
├── picker_host.rs              picker WebView2 ownership, page metrics and controller handoff     580
├── picker_start_page.rs       centered dark Pinlet search home HTML (FullWorkspace mode)         120
└── ingress/
    ├── mod.rs                 impl ClipIngress                                                   240
    ├── pipe_server.rs         pure connection state machine                                     230
    ├── pipe_io.rs             one local named-pipe instance and overlapped I/O                   250
    ├── pipe_acl.rs            current-user and SYSTEM security descriptor                       130
    ├── client_verify.rs       GetNamedPipeClientProcessId + image-path check                     130
    ├── viewport_probe.rs      foreground browser → Chrome_RenderWidgetHostHWND screen rect       230
    ├── nm_register.rs         HKCU NativeMessagingHosts keys + manifest JSON writer              240
    └── tests.rs               headless ingress, registration, SID and viewport tests            390

crates/pinlet-app/src/{web_executor.rs (380), web_executor_tests.rs (210), cli_web.rs (180),
                       native_host.rs (230), native_host_tests.rs (180), cli.rs (+25)}
crates/pinlet-core/src/i18n/tests.rs (80)
crates/pinlet-ui/src/settings/{pages/web.rs (210), pages/launcher_cards.rs (500), pages/help_tooltip.rs (280), tests/web.rs (140), tests/tooltips.rs (200)}
extension/                     manifest.json, background.js (≤400), content/selector.js (≤400), lib/geometry.js (≤200), icons/
scripts/{measure-web.ps1, serve-test-pages.ps1, check-file-size.* (+extension), nm-smoke.ps1}
docs/{architecture-v2.md, adr/0030…0037, testing-web.md, test-pages/, privacy.md (update)}
```

## 1.7 Dependencies, features, budgets, CI guards

**Cargo.** `pinlet-platform-windows/Cargo.toml`:

```toml
[features]
default = ["web"]
web = ["dep:webview2-com", "dep:tracing", "dep:serde_json",
       "windows/Win32_System_Diagnostics_ToolHelp"]

[target.'cfg(windows)'.dependencies]
webview2-com = { version = "=0.39.1", optional = true }   # PIN; must share ONE `windows` version with the workspace pin (A4)
# add to the existing windows allow-list (v1 §1.2):
#   "Win32_Globalization", "Win32_System_SystemServices" (user locale API and buffer constant in v2.1),
#   "Win32_System_Pipes", "Win32_System_IO", "Win32_Storage_FileSystem",
#   "Win32_Security_Authorization", "Win32_UI_Input_Ime"(only if M11-A needs ImmGetContext), "Win32_System_Diagnostics_ToolHelp"
```

`webview2-com-sys` links `WebView2LoaderStatic.lib` on `*-pc-windows-msvc` (no `WebView2Loader.dll` to ship). `EmbeddedBrowserWebView.dll` is loaded **by the loader at first `CreateCoreWebView2Environment…`**, never at process start (this is what makes "Cold = v1 baseline" true).

The Windows backend uses the workspace's existing `tracing` and `serde_json`
dependencies for engine diagnostics and picker metrics. The app disables
dependency defaults and forwards its own `web` feature, so
`cargo build -p pinlet-app --no-default-features`
excludes WebView2 even though the Windows backend defaults to `web`.

**Budgets (v2; replaces v1 §1.3/§8.2 where different):**

| Metric | v1 | **v2** |
|---|---|---|
| `pinlet.exe`, `--no-default-features` | ≤ 3.5 MB | ≤ 3.5 MB (**unchanged, proves compatibility**) |
| `pinlet.exe`, default features | — | ≤ 5.0 MB |
| Idle private working set, **no web widgets, companion off** | ≤ 12 MB | **≤ 15 MB** (target ≤ 10) |
| Idle, companion listening | — | ≤ 15 MB (+0.5 MB), **no extra thread** |
| Idle thread count | ≤ 4 | ≤ 4 |
| 1 web widget (typical SPA) | — | Pinlet process ≤ 60 MB; whole tree (Pinlet + `msedgewebview2.exe`) **100–300 MB**; hard warn at 500 MB |
| Each additional widget, same profile | — | +30…80 MB tree (shared browser/GPU/network processes) |
| **After last web widget closed (+10 s)** | — | **0** `msedgewebview2.exe` descendants; Pinlet private WS **≤ 15 MB** and ≤ pre-web + 3 MB; thread count back to idle; handles ±10 |
| Engine cold start → first paint | — | ≤ 2.0 s (cold), ≤ 0.5 s (warm) on the reference VM |
| Pipe ack latency (`clip.create` → `clip.ack`) | — | ≤ 300 ms excluding cold engine start |
| Max web widgets | — | `web.max_widgets = 6` (configurable 1–12) |

**CI guards (new):**
- `core-purity`: `cargo tree -p pinlet-core -e normal` must not contain `windows`, `windows-core`, `webview2-com*`; `grep -R "windows::" crates/pinlet-core` empty (v1 already; extended to `web/`).
- `no-net-imports`: `dumpbin /imports pinlet.exe` has no `ws2_32`/`winhttp`/`wininet`/`mswsock` (v1 §8.3-6 retained, now measured on the **web-enabled** build — this is a *spike item* S0 because the static loader's import table must be confirmed clean).
- `v1-regression`: `cargo build -p pinlet-app --no-default-features` + v1 tests by name.
- `unsafe-scope`: `unsafe` only under `pinlet-platform-windows`; **`pinlet-app/native_host.rs` must be unsafe-free** (it uses `std::fs::OpenOptions` on the pipe path).
- `ext-lint`: `node --test extension/` (built-in test runner, no npm).

---

# Chapter 2 — WebView2 On-Demand Engine and Persistent Login State (`pinlet-platform-windows/src/web_widget/`)

## 2.1 Runtime discovery (no installer growth)

```rust
// runtime_probe.rs
pub fn probe() -> WebRuntimeInfo {
    // GetAvailableCoreWebView2BrowserVersionString(browserExecutableFolder = null, &mut PWSTR)
    // S_OK + non-empty string ⇒ Available{version}; any failure HRESULT ⇒ Missing.
    // Pure query: does NOT load EmbeddedBrowserWebView.dll's heavy parts and creates no process.
}
```
Called **once lazily** (first web action or when Settings → Web page opens) and cached in `PlatformCapabilities.web_runtime_version`. `Missing` ⇒ every web command short-circuits with `WebError::RuntimeMissing` → one toast "Web widgets need the Microsoft Edge WebView2 Runtime (included with Windows 11)" + Settings button "Open download page" (`ShellExecuteW` to Microsoft's page; **Pinlet itself does no download**). Minimum runtime: the one that exposes `ICoreWebView2Controller3` (`RasterizationScale`) and `ICoreWebView2Environment5` (`BrowserProcessExited`) — any 2021+ runtime; enforced by `QueryInterface` at engine start (failure ⇒ `Engine("runtime too old")`).

## 2.2 Environment options and profile

```rust
// env_options.rs
pub struct EnvSpec { pub user_data_dir: PathBuf, pub args: String, pub language: Option<&'static str> }
pub fn build_env_spec(paths: &PlatformPaths, cfg: &WebConfig) -> EnvSpec;
```

`AdditionalBrowserArguments` (single string, space-separated) — **starting set, each item verified by spike S4**:

| Flag | Why |
|---|---|
| `--disable-backgrounding-occluded-windows --disable-renderer-backgrounding` | Keep timers/WebSockets at full rate when the widget is partially covered (the "real-time refresh" requirement). |
| `--disable-features=msSmartScreenProtection` | Avoid SmartScreen network checks per navigation (privacy/latency). *Optional, config `web.smartscreen=false`.* |
| `--autoplay-policy=no-user-gesture-required` | Dashboards with video; clips are muted by default so this is not audible. |
| `--hide-scrollbars` | Belt-and-braces with the CSS layer (§3.6); verified in S4 — dropped if it changes layout width. |

`AreBrowserExtensionsEnabled = false`. Pinlet v2.1 sets `Language` at environment creation for an explicit application-language choice. The System choice follows the runtime default. **One environment, one profile, for the whole process.**

**Profile directory.** `UserDataFolder = %LOCALAPPDATA%\Pinlet\WebViewProfile` (`PlatformPaths.web_profile_dir`; portable mode ⇒ `.\data\WebViewProfile`). Created lazily on first engine start (never at boot). Rules:
- `ProfileName` = `"Default"`; `IsInPrivateModeEnabled = false`.
- **Exclusivity:** single-instance gate already prevents two Pinlets. If `CreateCoreWebView2EnvironmentWithOptions` fails with `HRESULT_FROM_WIN32(ERROR_INVALID_STATE)` / `0x8007139F` (UDF in use with different options) ⇒ `WebError::ProfileLocked` → toast "Another program is using Pinlet's web profile".
- **Settings → Web**: "Clear all web data" → `ICoreWebView2Profile2::ClearBrowsingData(ALL_PROFILE)` (engine must be warm; if Cold, delete the directory instead — safe because no process owns it); per-site clear from the widget menu (`ClearSiteData`) uses `ClearBrowsingDataInTimeRange` + `CookieManager.DeleteCookiesWithDomainAndPath` for the clip's host.
- Disk growth guard: on engine start, if directory > `web.profile_max_mb` (default 1024) → toast offering "Clear cache" (cache only: `COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE | …_CACHE_STORAGE`).

## 2.3 Engine lifecycle: wake on first widget, destroy after the last

```rust
// engine.rs
pub(super) enum Phase {
    Cold,
    Warming { queued: Vec<PendingCreate> },                 // env creation in flight; widgets queued
    Warm,
    Draining { deadline: Instant },                         // lease_count == 0; grace period running
    Failed { reason: String, retry_after: Instant },
}

pub(super) struct EngineCore {
    phase: Phase,
    env: Option<ICoreWebView2Environment>,                  // dropped ONLY by teardown()
    env_exit_token: Option<EventRegistrationToken>,         // BrowserProcessExited
    leases: u32,                                            // number of live+pending widgets (+1 per picker)
    hosts: HashMap<WidgetId, WebWidgetHost>,
    sink: Arc<dyn EventSink>,
    gfx: Arc<GfxDevice>,                                    // CLONE held only while leases > 0 (v1 lazy-GPU rule)
    cfg: WebConfig,
}

impl EngineCore {
    pub fn acquire(&mut self) -> Result<Lease, WebError>;   // Cold→Warming (start env) | Draining→Warm (cancel drain) | Warm→+1
    pub fn release(&mut self);                              // leases−1; if 0 ⇒ Draining{now+idle_teardown_ms}
    pub fn on_timer(&mut self, now: Instant);               // Draining deadline → begin_teardown()
    pub fn next_deadline(&self) -> Option<Instant>;
}
```

State machine (every arrow = one unit test in `web_reducer`-independent pure helper `EnginePhaseMachine`, which is a **pure struct inside `engine.rs`** so it is testable on Windows CI without WebView2; core mirrors only the *view* `EngineView`):

```
 Cold ──acquire──► Warming ──env ok──► Warm ──release(leases→0)──► Draining ──deadline──► (teardown) ──► Cold
   ▲                  │ env fail                │ acquire                │ acquire (within grace)
   │                  ▼                         ▼                        ▼
   └──retry_after── Failed ◄──(any fatal)── Warm(+1)               Warm (drain cancelled)
```

**Rules (normative):**
1. `acquire()` is the *only* way to obtain a controller; `Lease` is RAII (`Drop` ⇒ `release()` via `Weak<RefCell<EngineCore>>`), so error paths cannot leak a reference.
2. **No nested message loops.** Never use `wait_for_async_operation`. Environment/controller creation use `webview2_com::CreateCoreWebView2EnvironmentCompletedHandler::create(Box<dyn FnOnce(HRESULT, Option<Env>)>)`; the closure only posts `AppEvent::Web(..)` (via `EventSink` + `UiWaker`) or a private `WM_APP_WEB_STEP` to the hidden window. All state mutation happens when the UI loop handles it (v1 rule R2/R3 and the `try_borrow_mut` re-entrancy guard stay valid).
3. **Queueing:** `create()` while `Warming` appends to `queued`; when the env arrives, all queued widgets are instantiated in order. A failed env creation emits `CreateFailed` for each queued widget.
4. **Grace period** `web.idle_teardown_ms` (default **3000**, 0–60000): avoids thrash on close→reopen. A `create()` during `Draining` cancels it (`Draining → Warm`).
5. **Soft limits:** `create()` when `hosts.len() >= web.max_widgets` ⇒ `WebError::LimitReached`.
6. `Failed` auto-clears after 10 s; a manual `create()` retries immediately.
7. The `Arc<GfxDevice>` clone is taken in `acquire()` (Cold→Warming) and dropped in teardown, so with *no* web widgets, *no* v1 widgets and *no* settings the D3D device is destroyed exactly as in v1.

### 2.3.1 Creation sequence (per widget)

```text
create(spec):
    check runtime / limit / URL policy (host-side re-validation, never trust the caller)
    lease = engine.acquire()?                         // may start env
    window = WebWidgetWindow::create(spec.state.frame, …)   // HWND first: ParentWindow is required
    when env ready (or immediately if Warm):
        env.CreateCoreWebView2CompositionController(window.hwnd, handler)      // async
    on controller ready:
        controller = comp.QueryInterface::<ICoreWebView2Controller>()
        c3 = controller.cast::<ICoreWebView2Controller3>()
        c3.put_ShouldDetectMonitorScaleChanges(false)                           // D25
        c3.put_RasterizationScale(k)                                            // §3.7
        controller.put_ZoomFactor(1.0); settings.put_IsZoomControlEnabled(false)
        composition.attach(comp, webview_visual)                                // comp.put_RootVisualTarget(visual)
        portal_apply::apply(&geometry)                                          // bounds, offset, clip (§3.5)
        configure_settings(); install_handlers()                                // §2.5
        css_inject::install(webview, &spec)                                     // AddScriptToExecuteOnDocumentCreated (§3.6)
        cookies::apply(spec.cookies) ; then
        webview.Navigate(url)
        ShowWindow(SW_SHOWNOACTIVATE)                                           // appear only after first NavigationCompleted OR 1.5 s
        emit WebEvent::Created{id}
```
The window is shown after the first `NavigationCompleted` (or after 1.5 s, whichever first) with the last-known title in the badge — no blank-white flash on top of the user's screen. Until then the host paints a 25 %-black placeholder with a spinner glyph on the chrome visual.

## 2.4 Per-widget host

```rust
// host.rs
pub(super) struct WebWidgetHost {
    pub id: WidgetId,
    pub lease: Lease,
    pub window: WebWidgetWindow,                        // OwnedHwnd + WindowSurface(chrome) + DComp tree
    pub controller: ICoreWebView2Controller,
    pub comp: ICoreWebView2CompositionController,
    pub webview: ICoreWebView2,                         // QI'd up to ICoreWebView2_13 where available
    pub spec: WebClipSpec,
    pub k: f32,                                         // current physical px per CSS px
    pub geometry: PortalGeometry,                       // last applied
    pub mode: WebInputMode,
    pub tokens: TokenBag,                               // every EventRegistrationToken, removed in Drop
    pub health: SourceHealth,
    pub reload_deadline: Option<Instant>,
    pub nav_retry: Backoff,                             // 5 s → 15 s → 60 s (cap)
}
impl Drop for WebWidgetHost {
    // order matters: remove all event handlers (tokens) → controller.Close() → drop comp/webview/controller COM refs
    // → drop DComp visuals/target → DestroyWindow → drop Lease (may start Draining). Event closures capture only
    //   Weak<…> + WidgetId, never a strong reference to the host (no Rc cycles ⇒ no leaked browser process).
}
```
Settings applied to every web widget (`ICoreWebView2Settings*`): `IsStatusBarEnabled=false`, `AreDevToolsEnabled=cfg!(debug_assertions)`, `AreBrowserAcceleratorKeysEnabled=false` (except F5 handled manually), `IsZoomControlEnabled=false`, `IsPinchZoomEnabled=false`, `IsSwipeNavigationEnabled=false`, `IsGeneralAutofillEnabled=false`, `IsPasswordAutosaveEnabled=false` (credentials stay in the page's own storage; Pinlet does not become a password manager), `AreDefaultContextMenusEnabled=true`, `IsBuiltInErrorPageEnabled=false` (we draw our own badge), `put_IsMuted(spec.muted)`, UA: `UserAgentKind::Desktop` ⇒ keep Edge desktop UA (never mobile). Navigation policy (`host_nav.rs`): `NavigationStarting` allows only `http`/`https`; `NewWindowRequested` ⇒ `Handled=true` + `WebCommand::OpenExternal` (system browser); `DownloadStarting` ⇒ cancel + toast; `PermissionRequested` ⇒ **deny** all kinds except `ClipboardRead`/`Clipboard-write` in Interactive mode only; `ProcessFailed` ⇒ `SourceHealth::CaptureLost{reason}` + auto `Reload` with backoff; `ServerCertificateErrorDetected` ⇒ default (block). **Hide-all** (`Ctrl+Alt+H`) ⇒ `put_IsVisible(false)` immediately and, after `web.suspend_hidden_after_s` (default 60 s, 0 = never), `ICoreWebView2_3::TrySuspend`; showing again ⇒ `Resume()` + `put_IsVisible(true)` (a suspended page does not update, hence the delay and the opt-out).

## 2.5 Persistent login state — what is shared, what is not

| Aspect | Behaviour |
|---|---|
| Shared across widgets & restarts | Everything in the one persistent profile: cookies, localStorage, IndexedDB, service workers, HTTP cache. A login performed in any widget (Interactive mode) is visible to all and survives Pinlet restarts. |
| Session cookies | **Promoted to persistent** (§2.6) for hosts that own a saved clip. |
| Per-clip isolation | Not provided (same profile by design). A future `profile_name` per clip is possible without schema change (`ProfileName` option) — non-goal v2.0. |
| Passwords/autofill | Disabled (§2.4). Users rely on the site's own "stay signed in". |
| Zoom | Never persisted by us (`ZoomFactor` pinned 1.0 and re-asserted on every `NavigationCompleted`; scale lives in `RasterizationScale`, which is not stored in the shared `HostZoomMap`). |

## 2.6 Session-cookie checkpoint (explains why a refcounted engine would otherwise log users out)

Chromium deletes session cookies when the last WebView of a profile closes. With D21 that happens every time the last widget closes. Therefore **before** the browser is released, teardown runs the **checkpoint**:

```rust
// session_cookies.rs
pub struct SessionCookiePromoter { allow_hosts: HashSet<String> /* registrable-ish suffix set from saved clips */, ttl_days: u32 }
impl SessionCookiePromoter {
    /// 1. mgr.GetCookies("")  (empty URI ⇒ all cookies in the profile)   — async, callback → step 2
    /// 2. for c in list where c.IsSession && host_matches(c.Domain, allow_hosts):
    ///        nc = mgr.CreateCookie(name,value,domain,path); copy flags; nc.Expires = now + ttl_days; mgr.AddOrUpdateCookie(nc)
    /// 3. signal `CheckpointDone` (or timeout 2 s ⇒ proceed anyway; log)
    pub fn run(&self, mgr: &ICoreWebView2CookieManager, done: Box<dyn FnOnce(CheckpointStats)>);
}
```
Properties: only hosts of *saved clips* are promoted (tracking/third-party session cookies still die → privacy-neutral); TTL `web.session_cookie_ttl_days` default 14, `0` disables; secure/HttpOnly/SameSite flags preserved (promoted cookies are re-added through the **manager**, which can write HttpOnly cookies — this is a browser-internal API, not `document.cookie`). The same routine also runs on `QuitRequested` and every `web.cookie_checkpoint_min` minutes (default 30) *while warm* (crash safety).

## 2.7 Companion cookie sync interface (`ICoreWebView2CookieManager`)

```rust
// core: web/cookie.rs (pure)
#[derive(Clone, PartialEq, Serialize, Deserialize)]          // custom Debug: value is "***"
pub struct CookieRecord {
    pub name: String, pub value: String,
    pub domain: String,                  // as in chrome.cookies: leading '.' ⇒ domain cookie; none ⇒ host-only
    pub path: String, pub secure: bool, pub http_only: bool,
    pub same_site: SameSite,             // Unspecified | NoRestriction(None) | Lax | Strict
    pub expires_unix_s: Option<f64>,     // None ⇒ session
}
pub enum CookieReject { DomainMismatch, HttpOnlyNotAllowed, BadName, BadValue, SecureOnInsecureUrl, PrefixViolation, TooLarge }
/// Pure gatekeeper, used by BOTH the extension-side filter (mirrored in JS) and Pinlet. (M9, ≥ 25 unit tests)
pub fn validate_cookie_for_url(c: &CookieRecord, url: &WebUrl, policy: CookiePolicy) -> Result<(), CookieReject>;
pub fn filter_cookies(list: Vec<CookieRecord>, url: &WebUrl, policy: CookiePolicy, max: usize) -> (Vec<CookieRecord>, u32 /*rejected*/);
```
Validation rules: domain must **suffix-match** the clip host (RFC 6265 domain-match; public-suffix check is *not* attempted — `domain == "com"`/`".com"` and single-label domains are rejected); `__Host-` ⇒ host-only + `Secure` + `path=/`; `__Secure-` ⇒ `Secure`; `Secure` cookies only for `https` clips; name/value ≤ 4096 bytes, no control chars/`;`; ≤ 200 cookies per request; `HttpOnly` rejected unless policy is `All`.

```rust
// web_widget/cookies.rs
pub(super) struct CookieBridge { mgr: ICoreWebView2CookieManager }      // from ICoreWebView2_2::CookieManager (or Profile)
impl CookieBridge {
    pub fn apply(&self, cookies: &[CookieRecord], url: &WebUrl) -> CookieApplyReport {
        // for each (already core-validated) record:
        //   let c = mgr.CreateCookie(name, value, domain_for_webview2(&rec), path)   // host-only ⇒ no leading '.'
        //   c.SetIsSecure/IsHttpOnly/SameSite(map)/Expires(Option→ set; None ⇒ session, then promoter handles it)
        //   mgr.AddOrUpdateCookie(&c)           // synchronous; no callback
    }
    pub fn delete_site(&self, host: &str);                              // DeleteCookiesWithDomainAndPath
}
```
Rules: **one-way** (browser → Pinlet), applied **at clip creation** and on explicit re-sync. Pinlet cannot pull cookies from the browser (an extension needs a user gesture, and Pinlet has no channel to initiate one), so *Re-sync login* (menu → `WebWidgetAction::ResyncLogin`) shows the toast "Click the Pinlet extension on that site to refresh the login"; the extension then sends `clip.refresh_cookies` (§5.2.5), which the reducer routes to every widget whose host matches (row t66). Cookies are applied **before the first `Navigate`**. Values are **never logged** (custom `Debug`; `tracing` fields use `name` + length only), never persisted by Pinlet outside Chromium's own profile, and zeroized from the in-memory request (`Vec<CookieRecord>` is dropped right after `apply`, strings overwritten via a small `Drop` that writes zeros — `zeroize` crate **not** added; a 10-line manual overwrite is used).

## 2.8 Teardown and memory reclamation (normative sequence)

```text
begin_teardown():                                        // Draining deadline reached, or Quit
  1. phase = Warm→(closing); refuse new create() for the duration (they queue behind a re-Warming)
  2. SessionCookiePromoter::run(...)  (≤ 2 s)          // §2.6; skipped on Quit if ttl=0
  3. for any remaining hosts: drop(host)               // normally none; Quit path closes all
  4. env.remove_BrowserProcessExited(token_old); env.add_BrowserProcessExited(once)   // arm the confirmation
  5. drop(env)                                         // last COM reference ⇒ browser process group is told to exit
  6. wait for BrowserProcessExited  — NON-BLOCKING: handler posts WM_APP_WEB_STEP; timeout 5 s
        (on timeout: log "browser process lingering", proceed; the acceptance gate G-MEM-1 will catch it)
  7. drop(Arc<GfxDevice> clone), drop(DComp objects owned by the engine)
  8. memtrim::trim()                                   // HeapCompact + K32EmptyWorkingSet (v1)
  9. phase = Cold; emit WebEvent::Engine(Cold)
```
`Quit` path = same sequence executed with a 2 s total cap, synchronously, from `WebWidgetEngine::shutdown()` (R6 ordering: workers → hosts → windows → GfxDevice).

**Residue guard (acceptance gates, enforced by `scripts/measure-web.ps1`, §7.6):** G-MEM-1 *process tree empty*, G-MEM-2 *private WS ≤ 15 MB / ≤ baseline + 3 MB*, G-MEM-3 *threads/handles back to idle*. If G-MEM-2 fails only because `EmbeddedBrowserWebView.dll` data stays resident in-process, **D30 applies**: the engine moves behind `pinlet.exe --web-host` (child process) with the *unchanged* `WebWidgetEngine` trait; no other chapter changes.


---

# Chapter 3 — Precise Viewport Mapping and Local-Region Clipping

## 3.1 The problem in three failure modes

| # | Failure | Cause | v2 answer |
|---|---|---|---|
| F1 | **Responsive reflow** — the widget is 640 px wide, so the page switches to its mobile layout and the clipped region shows something else. | The layout viewport of a WebView2 equals its *bounds*. | **Lock** the layout viewport to the source's `viewport_width × viewport_height` CSS px (D24). The widget never changes the page's viewport; it only moves/clips/scales a *porthole*. |
| F2 | **Overlay interference** — sticky headers, `position:fixed` chat bubbles, cookie banners, `100vh` containers shift when the viewport or scroll offset differs from the source. | Different viewport height / scroll origin / DPR. | Same viewport **in both axes**, `scroll` restored (§3.8), optional per-clip `hide_selectors`, fixed elements keep their viewport-relative positions because the whole viewport is rendered and merely translated. |
| F3 | **Scrollbars** — a visible scrollbar appears inside the porthole, or hiding it widens the layout by ~15 px and reflows fluid blocks. | Scrollbar takes layout width in classic mode. | `ScrollbarPolicy::TransparentGutter` (default): the gutter keeps its exact width but is painted transparent (§3.6). `Hide` and `Native` exist as alternatives. |

## 3.2 Three-layer design and why the compositor does the translate

| Layer | Mechanism | Owns |
|---|---|---|
| **L1 Layout lock** | `controller.Bounds = ceil(V·k)` physical px, `RasterizationScale = k`, `ZoomFactor = 1.0` ⇒ layout viewport = `V` CSS px exactly | no reflow, DPR = k |
| **L2 Clip & offset** | DComp tree: *clip visual* (`RectangleClip = client rect`) ⊃ *webview visual* translated by `(−ox, −oy)` | which rectangle of the page is visible, hit-test mapping |
| **L3 CSS safety net** | Document-start script: scrollbar policy, `overscroll-behavior`, `hide_selectors`, scroll restore | cosmetic parity with the source |

| Strategy | Layout lock | Clip | DOM mutated? | GPU raster cost | Hit-testing | Verdict |
|---|---|---|---|---|---|---|
| **`VisualOffset` (default, M10)** | bounds = V·k | DComp translate + clip | **No** (only L3 cosmetics) | Whole viewport V·k is rasterized (e.g. 1920×1080 viewport, 640×360 porthole ⇒ ~9× the porthole area) | Exact: `p = client + offset` | **Robust.** |
| `CssTransform` (opt-in, M11-B, **only if spike S7 passes**) | CDP `Emulation.setDeviceMetricsOverride` (width/height = V, `deviceScaleFactor = k`) on a **porthole-sized** controller | `html{transform:translate(-rx,-ry)}` | Yes (`html` transform) | Only the porthole is rasterized (the whole point) | Browser-native | Experimental, lower memory. |
| *Rejected:* shrink bounds to the porthole and rely on `window.scrollTo` | none (reflows) | scroll | no | low | — | Fails F1 and every nested-scroller app (chat boxes, dashboards). |

> **Why this satisfies the brief's formula.** `translate(-offset_x, -offset_y)` on the document and a `translate` on the visual that *contains* the document are the same affine map; `VisualOffset` applies it one level up (in the compositor), which is why `position:fixed` descendants, sticky headers and `vh` units behave identically to the source. The CSS form is still implemented (strategy B and `css_translate` is emitted by `PortalGeometry` for both).

## 3.3 Definitions and invariants

All quantities are **pure data in `pinlet-core::web::portal`** (no OS). *Physical* = device pixels in the widget's own coordinate space (v1 convention).

| Symbol | Meaning | Source |
|---|---|---|
| `V = (vw, vh)` | source layout viewport, CSS px | `WebClipSpec.viewport` |
| `R = (rx, ry, rw, rh)` | clipped region, viewport-relative CSS px | `WebClipSpec.region` (clamped inside V) |
| `F = (fw, fh)` | widget client size, physical px | `WidgetState.frame` |
| `k = fw / rw` | **physical px per CSS px** of the widget | derived; replaces v1 `scale` for web (`scale = k / k0`) |
| `k0` | k at creation = `frame.w / region.w` | `source_size.w / rw` |
| `k_max` | largest *renderable* k | `min(16384/max(vw,vh), sqrt(MAX_PORTAL_PIXELS/(vw·vh)), K_ABS_MAX)` with `MAX_PORTAL_PIXELS = 24e6`, `K_ABS_MAX = 8.0` |
| `render_k = clamp(k, K_MIN, k_max)`, `K_MIN = 0.25` | scale actually rasterized | |
| `s = k / render_k` | residual visual scale (1.0 except live-resize or over-zoom; > 1 ⇒ blurry but safe) | |

Invariants (property-tested, `p01…p14`):
1. **I1 viewport lock:** `bounds_w / render_k ∈ [vw, vw + 1/render_k)` and same for height — the layout viewport in CSS px never drops below `V` (ceil, not round: a `min-width: 768px` breakpoint must not flip at `vw = 768`).
2. **I2 region alignment:** the region's top-left maps to client `(0,0)` exactly; its bottom-right maps to `(rw·k, rh·k) ± 1 px`.
3. **I3 resize invariance:** for any `F`, the pair `(bounds, offset)` depends on `render_k` only — resizing at constant `k` (Shift-reveal, §3.7) never changes `bounds` or `RasterizationScale`.
4. **I4 integer snapping:** `offset` components are integers (no sub-pixel blur); the snapping error is ≤ 0.5 px and is *not* accumulated (always computed from `R`, never incrementally).

## 3.4 The algorithm (normative)

```rust
// pinlet-core/src/web/portal.rs
pub const K_MIN: f32 = 0.25;
pub const K_ABS_MAX: f32 = 8.0;
pub const MAX_PORTAL_PIXELS: u64 = 24_000_000;
pub const MAX_PORTAL_SIDE: u32 = 16_384;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PortalInput {
    pub viewport: SourceViewport,
    pub region: CssRect,
    pub client: PhysSize,                 // widget client size (== frame size; widgets have no non-client area)
    pub strategy: ClipStrategy,
    pub live: bool,                       // true while the user is dragging a resize edge (§3.7)
    pub committed_k: Option<f32>,         // k last pushed to Chromium (needed only when `live`)
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PortalGeometry {
    pub k: f32,                           // window-space physical px per CSS px
    pub render_k: f32,                    // == RasterizationScale pushed to WebView2
    pub visual_scale: f32,                // s = k / render_k (DComp scale transform; 1.0 normally)
    pub bounds: PhysSize,                 // controller bounds = ceil(V * render_k)
    pub offset: PhysPoint,                // translate of the webview visual: (-ox, -oy) in render space, ints
    pub clip: ScreenRect,                 // (0,0,fw,fh) in window client space
    pub css_translate: CssPoint,          // (-rx, -ry) — used by CssTransform and by the L3 script
    pub zoom_fallback: Option<f32>,       // z = render_k / monitor_scale, only when ZoomFactor mode is selected (§3.7)
    pub degrade: Option<DegradeReason>,   // TooLarge (area/side clamp hit) | KClamped
}

pub fn compute(inp: &PortalInput) -> PortalGeometry;                 // total function, never panics, never returns NaN
pub fn k_for_frame(region: &CssRect, frame_w: u32) -> f32;           // fw / rw, clamped to (0, ∞)
pub fn frame_for_k(region: &CssRect, k: f32) -> PhysSize;            // round(rw*k), round(rh*k), min 1
pub fn reveal_resize(inp: &PortalInput, new_client: PhysSize, edge: ResizeEdge) -> CssRect; // Shift-resize (§3.7)
```

```text
compute(inp):
    (vw, vh) = viewport;  R = region.clamp_inside(viewport)                    // never empty (min 8×8 CSS px)
    k_raw   = max(client.w, 1) / R.w                                           // physical px per CSS px
    k_cap   = min( MAX_PORTAL_SIDE / max(vw, vh),
                   sqrt(MAX_PORTAL_PIXELS / (vw * vh)),
                   K_ABS_MAX )
    render_k = clamp( if inp.live { inp.committed_k.unwrap_or(k_raw) } else { k_raw }, K_MIN, k_cap )
    s        = k_raw / render_k                                                // 1.0 when !live and within caps
    bounds   = ( ceil(vw * render_k), ceil(vh * render_k) )
    offset   = ( -round(R.x * render_k), -round(R.y * render_k) )              // render space; the DComp visual
                                                                               // transform multiplies by s
    clip     = ScreenRect(0, 0, client.w, client.h)
    css_tr   = ( -R.x, -R.y )
    degrade  = (render_k < k_raw && !inp.live) ? Some(KClamped/TooLarge) : None
    return { k: k_raw, render_k, visual_scale: s, bounds, offset, clip, css_translate: css_tr, … }
```

**Worked example (reference numbers verified in `p01`).** Source: Chrome at 125 % OS scale, `innerWidth = 1536`, `innerHeight = 730`, `dpr = 1.25`. Region `R = (420, 96, 640, 360)`. Initial widget frame (pin-in-place): `fw = 800 = 640·1.25`, `fh = 450`. ⇒ `k = k0 = 1.25`, `render_k = 1.25`, `bounds = (1920, 913)` (`ceil(912.5)`), `offset = (−525, −120)`, `clip = (0,0,800,450)`. The user Ctrl+wheels the widget to 960×540 ⇒ `k = 1.5`, `bounds = (2304, 1095)`, `offset = (−630, −144)`; **layout viewport is still 1536×730 CSS px ⇒ no reflow, no `resize` event.**

## 3.5 DirectComposition tree and apply order (`composition.rs`, `portal_apply.rs`)

```
IDCompositionTarget(hwnd)
 └─ root_visual            (opacity ← IDCompositionVisual3::SetOpacity  — v1 wheel-opacity path, unchanged)
     ├─ clip_visual        (SetClip(RectangleClip: 0,0,fw,fh [+ rounded radius on Win10, v1 rule]))
     │   └─ web_visual     (SetOffsetX/Y(offset)  [+ ScaleTransform(s) when s != 1])   ← comp.put_RootVisualTarget(web_visual)
     └─ chrome_visual      (flip-model premultiplied swap chain: glow border, hover hairline, status badge, loading placeholder)
```
`chrome_visual` is **above** `web_visual`, transparent, never hit-testable (DComp visuals do not take input; the HWND does). In v1 the swap-chain visual *was* the content; here it is overlay chrome only, so it is redrawn **only on state changes** (hover, mode, health), costing nothing while the page animates.

The M10 host keeps these geometry outputs and sets the controller's
logical layout bounds once. It uses WebView2 desktop metrics to
prevent transient viewport-size changes between raster updates.
The controller still computes the physical render size from
`RasterizationScale`. [M10 viewport decision and observations](adr/0034-viewport-portal.md)

```text
portal_apply::apply(host, g: PortalGeometry, commit: GeometryCommit):
    if commit == Final:                                   // order avoids a one-frame stretched flash (spike S5)
        c3.put_RasterizationScale(g.render_k)             // 1. scale
        controller.put_Bounds(RECT{0,0,g.bounds.w,g.bounds.h})   // 2. layout viewport (stays V in CSS px)
    web_visual.SetOffsetX(g.offset.x as f32); web_visual.SetOffsetY(g.offset.y as f32)           // 3.
    if g.visual_scale != 1.0 { web_visual.SetTransform(ScaleTransform(s, s)) } else { SetTransform(identity) }
    clip_visual.SetClip(RectangleClip(0,0,fw,fh))
    dcomp_device.Commit()                                 // 4. single commit ⇒ atomic on screen
    chrome.resize(fw, fh)                                 // ResizeBuffers + redraw only if size changed (v1 flicker rules)
```

## 3.6 Layer-3 CSS/JS injection (`portal_css.rs` builds, `css_inject.rs` installs)

Installed with `ICoreWebView2::AddScriptToExecuteOnDocumentCreated` **before** the first `Navigate` (runs in every frame at document start; we guard with `if (window !== window.top) return;`). The builder is a **pure function with golden-string tests**:

```rust
pub fn build_injection(spec: &WebClipSpec, geometry_css_translate: CssPoint) -> String;
```

```js
(()=>{ if (window!==window.top) return;
 const css = `
  html{overscroll-behavior:none !important}
  /* ScrollbarPolicy::TransparentGutter — keep exact gutter width, paint nothing */
  html::-webkit-scrollbar,body::-webkit-scrollbar,*::-webkit-scrollbar{width:${W}px;height:${W}px;background:transparent}
  *::-webkit-scrollbar-thumb,*::-webkit-scrollbar-track,*::-webkit-scrollbar-corner{background:transparent;border:0}
  *::-webkit-scrollbar-button{display:none}
  /* ScrollbarPolicy::Hide instead emits:  html,body,*{scrollbar-width:none!important} *::-webkit-scrollbar{display:none!important} */
  ${hide_selectors.map(s=>s+'{display:none!important}').join('')}
  /* ClipStrategy::CssTransform additionally emits: html{transform:translate(${tx}px,${ty}px)!important;transform-origin:0 0!important;
        width:${vw}px!important;height:${vh}px!important;overflow:hidden!important} */`;
 const st=document.createElement('style'); st.id='__pinlet'; st.textContent=css;
 (document.head||document.documentElement).appendChild(st);
 /* scroll restore: §3.8 */
})();
```
Notes: (a) if `scrollbar_w_css == 0` (overlay scrollbars at the source) the gutter rules are omitted and nothing reserves space — layout parity is automatic; (b) `scrollbar-width` is **not** set under `TransparentGutter` because Chromium ≥ 121 gives it precedence over `::-webkit-scrollbar` and would remove the gutter; (c) the `--hide-scrollbars` browser flag is only active if spike S4 shows it does **not** alter layout width (otherwise it is dropped from `env_options.rs`); (d) `hide_selectors` are user data → length-capped (≤ 16 selectors × 200 chars) and inserted via `textContent` only (never `innerHTML`), selectors containing `{`, `}` or `</` are rejected by `WebClipSpec::validated`.

## 3.7 ZoomFactor / scale synchronisation when the mini-window is resized

**Rule:** the window's physical size is the single source of truth (v1 invariant); `k = fw / rw` is *recomputed* from it on every geometry event — there is no separate "zoom state" to drift.

| User gesture (v1 mechanics reused) | `WidgetEvent` | `k` | Region `R` | Page viewport |
|---|---|---|---|---|
| Edge/corner drag (aspect lock on, default) — `constrain_aspect` with `aspect = R.w / R.h` | `Resized` | **changes** (`k = fw/rw`) | unchanged | unchanged (V) |
| **Shift + edge drag** ("reveal", web-only; v1 meaning "ignore aspect") | `Resized` | **constant** | `R.w/R.h` change; for left/top edges `R.x/R.y` change too (`reveal_resize`) | unchanged (V) |
| Ctrl + wheel (v1 `scaled_frame`, centre-anchored) | `ScaleWheel` | changes | unchanged | unchanged |
| Double-click ⇒ *Reset size* (v1) | `ContextAction(ResetScale)` | `k0` | unchanged | unchanged |
| Move between monitors of different DPI | (ignored `WM_DPICHANGED`, v1 §4.1.3) | **unchanged** | unchanged | unchanged — `ShouldDetectMonitorScaleChanges = false` makes WebView2 ignore the monitor too |

**Two-speed commit (mirrors v1's interpolation-quality rule):**
- **Live** (`WM_ENTERSIZEMOVE … WM_EXITSIZEMOVE`, and each `WM_SIZING`): `PortalInput.live = true` ⇒ `render_k` frozen at `committed_k`, only `clip` and `visual_scale = k_now / committed_k` change — one DComp commit, **no Chromium work** (bilinear-scaled, slightly soft).
- **Final** (on `WM_EXITSIZEMOVE`, or 120 ms after the last `ScaleWheel`): `GeometryCommit::Final` ⇒ `RasterizationScale = render_k`, `Bounds`, offset, `visual_scale = 1` (crisp).
- Controller re-assertion on every `NavigationCompleted`: `put_ZoomFactor(1.0)` (defeats any persisted per-origin zoom in the shared profile).

**ZoomFactor fallback (only if spike S2 shows `RasterizationScale` is ignored in visual hosting on some runtime):** let `r = GetDpiForWindow(hwnd)/96` be fixed at creation (`RasterizationScale = r`, `ShouldDetectMonitorScaleChanges = false`); then
`z = render_k / r`, clamped to WebView2's `[0.25, 5.0]`; `bounds` unchanged (`ceil(V·render_k)`), because layout width in CSS px = `bounds / (r·z) = bounds / render_k = V`. The pure function exposes this as `PortalGeometry.zoom_fallback`.

## 3.8 Scroll restoration (best-effort, documented limitation)

`scroll` (document scroll at capture) is restored by the injected script: after `DOMContentLoaded`, `rAF`-poll up to 3 s — each frame `if (document.documentElement.scrollHeight - innerHeight >= sy && scrollWidth-innerWidth >= sx) { scrollTo(sx, sy); stop }`; any `wheel`/`keydown`/`pointerdown` cancels it. Apps whose content lives in **nested scroll containers** (chat panes, dashboards) restore *their own* scroll (they usually pin to the bottom/latest) — the viewport lock guarantees the container is the same size as in the source. **Limitation (shown in the docs):** the widget is a *fresh page load*; ephemeral client state (typed text, transient modals) is not reproduced unless Entry A's handoff (§5.1.4) reuses the live WebView.

## 3.9 Mouse mapping (used only in Interactive mode, `input_forward.rs`)

Client point `c` (from signed `GET_X/Y_LPARAM`; **`WM_MOUSEWHEEL`/`WM_MOUSEHWHEEL` carry *screen* coordinates ⇒ `ScreenToClient` first**) → webview point
`p = ( round(c.x / s) − offset.x, round(c.y / s) − offset.y )` (`offset` is negative, so `p = c/s + (ox, oy)`); in Interactive mode `s = 1` always (a pending Live resize forces a Final commit first). Pure function `portal::client_to_webview(&PortalGeometry, PhysPoint) -> PhysPoint` + inverse for `ScreenToClient` of caret/IME rectangles.

## 3.10 Edge cases (each has a `p`-numbered test)

| Case | Rule |
|---|---|
| Region extends beyond the viewport (extension rounding, resized window) | `CssRect::clamp_inside`; never smaller than 8×8 CSS px. |
| `V` very large (4K, dpr 2 ⇒ 7680×4320 at k = 2) | `k_cap` lowers `render_k`; `visual_scale > 1`; badge "Reduced quality" (`DegradeReason::TooLarge`). Optional `web.height_trim` (default off): shrink `vh` to `ceil(ry + rh)` — **breaks `100vh` layouts**, hence off. |
| `rw` tiny (< 8 CSS px) | rejected at creation (`ClipError::RegionTooSmall`). |
| `k` below `K_MIN` | `render_k = K_MIN`, `s < 1` (supersampled-down, still correct). |
| NaN/∞/negative from a hostile or buggy sender | `WebClipSpec::validated` rejects non-finite/negative values before geometry is ever computed. |
| Browser zoom ≠ 100 % at the source | `dpr` already includes it; `k0 = measured physical viewport width / innerWidth` (§5.2.5) keeps pin-in-place pixel-accurate. |
| Page changes its own `devicePixelRatio`-dependent canvas size on `k` change | Final commit changes DPR (`matchMedia('(resolution)')` fires); well-behaved chart libraries re-render. Documented. |
| Window straddles monitors / moves across DPI | No change (above). |

---

# Chapter 4 — Dual-Mode Window and Focus State Machine (Pin ⇄ In-Place Interactive)

## 4.1 The two modes

| Aspect | **Pin mode** (default, always after restore) | **Interactive mode** |
|---|---|---|
| Win32 ex-style | `WS_EX_TOPMOST \| WS_EX_TOOLWINDOW \| WS_EX_NOACTIVATE \| WS_EX_NOREDIRECTIONBITMAP` (identical to v1 `PinletWidget`) | same **minus `WS_EX_NOACTIVATE`** (`TOPMOST`/`TOOLWINDOW` kept: still no taskbar/Alt-Tab entry, still above other windows) |
| `WM_NCHITTEST` | v1 `hit_test()`: body ⇒ `HTCAPTION` (drag-move), edges/corners ⇒ `HTLEFT…`; `Locked` ⇒ `HTCLIENT` | **edges/corners unchanged** (resize still works); body ⇒ `HTCLIENT` (mouse reaches the page); **Alt + body ⇒ `HTCAPTION`** (move without leaving the mode) |
| Mouse | handled natively by our HWND; **never forwarded** to WebView2 (no hover effects, no clicks reach the page) | forwarded: `SendMouseInput` (§3.9); `SetCapture` while a button is down; `WM_SETCURSOR` ← `CompositionController.Cursor` |
| Wheel | opacity ±step (v1), Ctrl+wheel ⇒ scale (v1) | forwarded to the page (vertical + horizontal) |
| Keyboard | none (never focused) | full: WebView2 owns focus; **Chinese IME works** (TSF through the focused top-level) ; Ctrl+C/V/X/A, etc. native |
| Right-click | Pinlet context menu (v1 items + web items) | **page's own context menu** (copy/paste/inspect-less); Pinlet menu via the glow border strip (edge zone) or `Ctrl+Alt+I` |
| Focus | never steals foreground | `SetForegroundWindow` + `MoveFocus(PROGRAMMATIC)` |
| Visual | hover hairline only | **cyan active glow** (§4.6) |
| Persisted | n/a | **never** (restart ⇒ Pin) |
| Allowed with | `Normal`, `Locked`, `ClickThrough` | `Normal`, `Locked` only (`ClickThrough` and `Interactive` are mutually exclusive) |

Entering: right-click menu **"Interactive mode"** (check item), global hotkey `Ctrl+Alt+I` (`HotkeyAction::ToggleWebInteractive`, acts on the web widget under the cursor, else the most recently hovered web widget within 10 s), tray → *Widgets ▸ name ▸ Interactive*, and automatically after Entry A's "pin" if `web.interactive_after_pick = true` (default **false**).
Leaving: `Esc`, **click outside** (activation loss), the same menu/hotkey toggle, enabling click-through, hide-all, closing the widget, engine loss, or another web widget entering interactive mode.

## 4.2 Pure state machine (`pinlet-core/src/web/input_mode.rs`, signatures in §1.3)

Per-widget state `WebInputMode ∈ {Pin, Interactive}`; at most **one** widget Interactive (`WebState.interactive`). Transition table (**one unit test per row, names `t30…t45`**; `ctx` = `InputCtx`):

| # | Mode | Request | Guard | Next | Effects (in order) |
|---|---|---|---|---|---|
| t30 | Pin | `Enter(via)` | interaction ∈ {Normal, Locked} ∧ visible ∧ health_ok | Interactive | `DropNoActivate, RequestForeground, FocusWeb, GlowOn` |
| t31 | Pin | `Enter` | interaction = ClickThrough | Pin | — (reducer toasts "Turn off click-through first") |
| t32 | Pin | `Enter` | ¬visible | Pin | — |
| t33 | Pin | `Enter` | ¬health_ok | Pin | — |
| t34 | Pin | `Enter` | `other_interactive = Some(x)` | Interactive | reducer first emits `Exit(OtherWidgetEntered)` for *x* in the **same** reduction, then t30 for this widget |
| t35 | Interactive | `Exit(EscKey)` | ¬ime_composing | Pin | `SendMouseLeave, ReleaseMouseCapture, BlurWeb, GlowOff, RestoreNoActivate, RestorePreviousForeground` |
| t36 | Interactive | `Exit(EscKey)` | ime_composing | Interactive | — (Esc belongs to the IME candidate window) |
| t37 | Interactive | `Exit(FocusLost)` | — | Pin | same as t35 **without** `RestorePreviousForeground` (user chose another window) |
| t38 | Interactive | `Exit(MenuToggle \| HotkeyToggle)` | — | Pin | as t35 |
| t39 | Interactive | `Exit(ClickThroughEnabled \| Hidden \| WidgetClosing \| EngineLost \| OtherWidgetEntered)` | — | Pin | as t37 |
| t40 | Interactive | `ForegroundAcquired` | — | Interactive | — |
| t41 | Interactive | `ForegroundDenied` | — | Pin | `GlowOff, BlurWeb, RestoreNoActivate` (+ reducer toast "Couldn't focus the widget") |
| t42 | Pin | `ForegroundAcquired \| ForegroundDenied` | — | Pin | — (stale) |
| t43 | Pin | `Exit(_)` | — | Pin | — (idempotent) |
| t44 | any | `ImeComposing(b)` | — | same | — (reducer updates `WebState.ime_composing`) |
| t45 | Interactive | `Enter` | — | Interactive | — (toggle callers translate to `Exit(MenuToggle)` first) |

Reducer-level rows that surround the pure function (**t46–t49**): t46 `Hotkey(ToggleWebInteractive)` ⇒ `WebCommand::ToggleInteractiveAtCursor`; t47 `Web(Mode{id,req})` ⇒ `next_mode` ⇒ `WebCommand::SetInputMode{id,mode,effects}` + registry/`WebState` update; t48 `Widget{id, ContextAction(SetInteraction(ClickThrough))}` or `Hotkey(ToggleClickThroughAll)` ⇒ for every Interactive widget first `Exit(ClickThroughEnabled)`; t49 `Hotkey(ToggleVisibilityAll)` hiding ⇒ `Exit(Hidden)` for the interactive widget.

## 4.3 Win32 effect execution (`web_widget/focus.rs`) — dynamic style switching

```text
Effect::DropNoActivate:
    ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);   SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !WS_EX_NOACTIVATE)
    SetWindowPos(hwnd, 0, 0,0,0,0, SWP_NOMOVE|SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE|SWP_FRAMECHANGED)   // apply the style change
    // belt and braces: WM_MOUSEACTIVATE returns MA_ACTIVATE iff mode == Interactive else MA_NOACTIVATE
Effect::RequestForeground:
    host.prev_foreground = GetForegroundWindow()                  // remembered for RestorePreviousForeground (if not ours)
    ok = SetForegroundWindow(hwnd) && GetForegroundWindow() == hwnd
    if !ok: ok = AttachThreadInput(cur_tid, fg_tid, TRUE); SetForegroundWindow(hwnd); AttachThreadInput(…, FALSE);  // fallback #1
    emit Web(Mode{id, if ok {ForegroundAcquired} else {ForegroundDenied}})
Effect::FocusWeb:     SetFocus(hwnd); controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
Effect::GlowOn/Off:   chrome.set_glow(bool)  — 120 ms tween on the v1 animating-mode loop; loop returns to INFINITE afterwards
Effect::ReleaseMouseCapture: if GetCapture()==hwnd { ReleaseCapture() }
Effect::SendMouseLeave: comp.SendMouseInput(LEAVE, 0, 0, last_point)   // clears :hover in the page
Effect::BlurWeb:      // nothing to call: focus leaves with the window; additionally webview.ExecuteScript("document.activeElement&&document.activeElement.blur()")
Effect::RestoreNoActivate: ex |= WS_EX_NOACTIVATE (same SetWindowLongPtrW + SWP_FRAMECHANGED)
Effect::RestorePreviousForeground: if IsWindow(prev) && prev != hwnd { SetForegroundWindow(prev) }  // best effort; never fatal
```
`SetForegroundWindow` is permitted here because entry always follows *our own* input event (context-menu command, a hotkey we just received, a tray click) — the same justification v1 uses for the selection overlay. Failure after both attempts ⇒ `ForegroundDenied` (t41): the widget stays in Pin mode and a one-time-per-cause toast explains it.

## 4.4 Exit detection (all produce `Web(Mode{id, Exit(..)})`; none mutate state in the wndproc)

| Trigger | Detection | Details |
|---|---|---|
| **Esc** | `controller.add_AcceleratorKeyPressed`: `KeyEventKind` = KEY_DOWN/SYSTEM_KEY_DOWN, `VirtualKey == VK_ESCAPE` | `put_Handled(true)` (also for the matching key-up). **IME safety:** while composing, the IME consumes Esc and the accelerator sees `VK_PROCESSKEY (0xE5)`, so Esc never fires; additionally `ime_composing` (tracked from `WM_IME_STARTCOMPOSITION/ENDCOMPOSITION` on the host window and from the key-down heuristic) makes t36 a no-op. |
| **Click outside / focus loss** | `WM_ACTIVATE` with `WA_INACTIVE` | Classify `lParam` (new foreground HWND): *ignore* (stay interactive) if it belongs to the WebView2 browser process tree (`GetWindowThreadProcessId` ∈ {`BrowserProcessId` and its children via `ToolHelp32`}), has class `Chrome_WidgetWin_*`, or is an IME/TSF window (`IME`, `MSCTFIME UI`, `Windows.UI.Core.CoreWindow` candidate UI). Otherwise re-check after a 150 ms debounce (`GetForegroundWindow()` still not ours ⇒ `Exit(FocusLost)`). This keeps the page's own context menu, `<select>` popups, file dialogs and the IME candidate list from dropping the mode. |
| Menu / hotkey toggle | context-menu command, `Ctrl+Alt+I` | `Exit(MenuToggle \| HotkeyToggle)` |
| Click-through, hide-all, close, engine failure | reducer rows t48/t49, `WM_CLOSE`, `ProcessFailed`/engine `Failed` | as in the table |

## 4.5 IME / Chinese input checklist (spike **S3**, required before M11-A is accepted)

1. After `RequestForeground` + `FocusWeb`, typing with Microsoft Pinyin produces a composition string **inside the page** and the candidate window appears **next to the caret** (not at `(0,0)`).
2. Switching IME mode (Shift) and `Ctrl+Space` work while the widget is foreground.
3. Esc during composition cancels composition only (t36).
4. Works at 100/125/150 % with `RasterizationScale = k ≠ monitor scale` and with a non-zero visual offset (the caret rectangle is reported in webview space; Windows maps it through the HWND — the offset is purely in DComp, so the candidate window may be misplaced by `offset`. **If observed**, the mitigation is to set `ICoreWebView2CompositionController` visual offset into the *HWND client origin* by also moving the (invisible) WebView2 input child via `put_Bounds` origin `(offset.x, offset.y)` instead of a pure DComp translate **for Interactive mode only** — `portal_apply` already centralises this decision).
5. Fallback if S3 fails outright: Interactive mode switches that widget to `HostingMode::Windowed` (a child HWND WebView2 with `Bounds = (offset, size)`, the DComp tree reduced to chrome only). The `WebWidgetHost` abstracts hosting behind `trait PortalHost { attach(), apply(&PortalGeometry), set_input_mode() }` with two impls; **only `Composition` is built in M10**, `Windowed` is built in M11-A **iff S3 fails**.

## 4.6 Active glow (`chrome_render.rs`)

`chrome_visual` draws (Direct2D on the premultiplied swap chain, DIPs scaled by the window DPI like v1 hairlines): a 2 DIP stroke in the **glow colour** (`web.glow_hex`, default `#00E5FF` cyan), a 10 DIP inner gradient (`α 0.35 → 0`) on all four edges, and the 8 resize grips' hit areas lightly highlighted. It repaints on mode change and window resize only. Pin mode draws nothing (pure content) except the v1 hover hairline and status badge.

## 4.7 Foreground/z-order sanity rules

- The widget stays `TOPMOST`; becoming foreground never lowers it.
- **No focus theft ever happens in Pin mode:** `WM_MOUSEACTIVATE ⇒ MA_NOACTIVATE`; v1 acceptance test "type into Notepad while dragging the widget" is re-run for web widgets (M10).
- At most one interactive widget (t34); Pinlet's own overlays (selection, picker, settings) take precedence: starting a selection exits interactive mode (`Exit(OtherWidgetEntered)` reused as the generic "superseded" reason).


---

# Chapter 5 — Dual-Entry Workflow

Both entries converge on **one** reducer path: *validated `WebClipSpec` + placement rect + cookies ⇒ `WebCommand::Create`*. Everything after that (engine, portal, modes, persistence) is entry-agnostic.

```
 Entry A (in-app picker)                                   Entry B (browser extension)
 tray / Ctrl+Alt+W                                         toolbar button / Ctrl+Q in Chrome|Edge
   │ ReadClipboardForPicker                                  │ content script: drag a region, collect metrics
   ▼                                                         │ background SW: cookies (policy-filtered), tab zoom, window rect
 WebPicker (WebView2 + crosshair)                            ▼ chrome.runtime.sendNativeMessage("com.pinlet.webclip")
   │ PickerOutcome::Completed{clip,frame,k0,handoff}       pinlet.exe (relay mode, argv[1]=chrome-extension://…)
   ▼                                                         │ length-prefixed JSON over \\.\pipe\PinletWebClip
 ┌───────────────────── AppController (pure) ──────────────────────────────┐
 │  validate → alloc WidgetId → WidgetState::from_web_clip → WebCommand::Create → Persist/Tray │
 └──────────────────────────────────────────────────────────┬──────────────┘
                                                             ▼
                                   WebWidgetEngine.create → engine lease → PinletWebWidget window (Pin mode)
```

## 5.1 Entry A — built-in web region picker (`web_picker_window.rs`)

### 5.1.1 User flow
1. Tray ▸ **Pin web region…** (or `Ctrl+Alt+W`, `HotkeyAction::BeginWebSelection`).
2. Pinlet reads the clipboard (`ClipboardService::get_text`, only now, only on this explicit action) and runs `WebUrl::from_clipboard_text`. No URL ⇒ toast *"Copy a page URL first, then choose Pin web region"*; runtime missing ⇒ the §2.1 toast.
3. A **picker window** covering the work area of the monitor under the cursor opens and loads the URL. The page behaves like a normal maximised browser (full interaction: log in, scroll, navigate, dismiss banners).
4. Toolbar (top 36 DIP strip, drawn by `web_picker_render.rs`; it is **not** over the page): `↻ Reload` · `✂ Select region` · `✕ Cancel`. `Esc` cancels. `Ctrl+V` re-reads the clipboard and navigates.
5. **Select region** ⇒ crosshair mode (page stops receiving mouse input, dim layer + cut-out + HUD `"{w} × {h} CSS px · viewport {vw}×{vh}"` — identical visual language to v1 §4.2.2). Drag, release ⇒ **pin** (v1 D9: release = pin). `Ctrl` at release copies the region image to the clipboard, `Shift` saves it (reuses v1 export via `CapturePreview`) — optional in M11-A, off by default.
6. The picker closes; a web widget appears **exactly over the pixels that were selected** (pin-in-place).

### 5.1.2 Pure model (`pinlet-core/src/web/picker.rs`)

```rust
pub enum PickerPhase { Loading, Browse, Select { anchor: Option<PhysPoint>, current: PhysPoint }, Committing, Done }
pub struct PickerGeometry {            // all physical px, picker client space
    pub toolbar_h: u32,                // round(36 * dpi/96)
    pub viewport_origin: PhysPoint,    // (0, toolbar_h)
    pub viewport_phys: PhysSize,       // work area minus toolbar
    pub monitor_scale: f32,            // m = dpi/96  (the picker's k)
}
impl PickerGeometry {
    pub fn viewport_css(&self) -> (u32, u32);                       // floor(phys / m)
    pub fn selection_to_css(&self, sel: ScreenRect /*client*/) -> CssRect;  // (sel - viewport_origin) / m, clamped inside viewport
    pub fn selection_to_screen(&self, sel: ScreenRect, work_origin: PhysPoint) -> ScreenRect;  // frame for pin-in-place
}
pub struct PickerMachine { /* phase, geometry, drag min size = 8 css px */ }
impl PickerMachine {
    pub fn on_nav_done(&mut self); pub fn on_select_clicked(&mut self);
    pub fn on_pointer_down(&mut self, p: PhysPoint); pub fn on_pointer_move(&mut self, p: PhysPoint);
    pub fn on_pointer_up(&mut self, mods: Modifiers) -> PickerStep;   // Stay | Commit(ScreenRect) | Reset (too small)
    pub fn on_cancel(&mut self);
}
```
**Coordinates:** picker `k = m` (monitor scale), viewport CSS size `floor(viewport_phys/m)`, so the page looks exactly like a maximised browser and *k0 = m*. At release the platform asks the page for `{scrollX, scrollY, innerWidth, innerHeight, clientWidth}` (one `ExecuteScript`, JSON) to fill `SourceViewport.width_css/height_css/scrollbar_w_css` and `scroll` — measured values override the computed ones so Entry A and Entry B produce the same spec shape.

```rust
pub enum PickerOutcome {
    Completed { clip: Box<WebClipSpec>, frame: ScreenRect, k0: f32, handoff: Option<HandoffToken>, modifiers: Modifiers },
    Cancelled, Failed(String),
}
```

### 5.1.3 Picker window (platform)
`PinletWebPicker` class; `WS_POPUP`, ex `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP` (**no** `NOACTIVATE`: the user must type/log in), display affinity from `general.exclude_from_capture`, sized to the monitor work area; same DComp tree as §3.5 with `clip_visual` = viewport rect and `chrome_visual` hosting toolbar/crosshair/HUD. The picker holds **one engine lease** and the picker's WebView is created through the same `acquire()` path (so Cold→Warm happens when the picker opens, and Warm→Draining→Cold when it closes without a widget). Phase `Loading` shows a spinner on the chrome visual; the wait for `NavigationCompleted` is capped at 8 s (then `Browse` anyway).

### 5.1.4 Zero-reload handoff (`HandoffToken`)
On commit, instead of creating a second WebView and reloading the URL (losing SPA state — e.g. a half-typed message or form input or an open conversation), the picker's controller is **reparented** into the new widget window: `controller.put_ParentWindow(new_hwnd)`, `comp.put_RootVisualTarget(new_web_visual)`, then `portal_apply` with the widget geometry (the viewport is unchanged ⇒ **no reflow**; only `Bounds`/offset/clip change). The page therefore *keeps running* with its state. **Spike S6**: if reparenting is unsupported/unstable in composition mode on the target runtime, `handoff = None` and the widget reloads the URL + restores scroll (§3.8) — functionally correct, state-lossy. The token is an opaque `u64` into the engine's `pending_handoffs` map; unused tokens are destroyed on `PickerOutcome` resolution.

### 5.1.5 Entry A reducer rows (**t50–t58**)

| # | State | Event | Guard | Next | Commands |
|---|---|---|---|---|---|
| t50 | Running ∧ picker Idle ∧ ¬Selecting | `Tray(PinWebRegion)` / `Hotkey(BeginWebSelection)` | `caps.web_widgets` | same | `Web(ReadClipboardForPicker)` |
| t51 | same | `Web(ClipboardText(Some(t)))` | `WebUrl::from_clipboard_text(t)` is `Some` ∧ runtime ok | picker Active | `Web(BeginPicker{url})` |
| t52 | same | `Web(ClipboardText(_))` | no URL | same | `Toast(Warn, "Copy a page URL first…")` |
| t53 | same | t50 | runtime Missing / `web.enabled=false` | same | `Toast(Warn, …)` (once per session) |
| t54 | picker Active | `Web(PickerOutcome::Completed{..})` | `web_live < max_widgets` | Idle | alloc id; `Web(Create)`; `PersistWidgets`; `UpdateTray`; `UpdateSettingsWidgets?` |
| t55 | picker Active | `PickerOutcome::Cancelled` | — | Idle | — (lease released by platform ⇒ may start Draining) |
| t56 | picker Active | `PickerOutcome::Failed(e)` | — | Idle | `Toast(Error, e)` |
| t57 | picker Active | `Hotkey(BeginSelection)` (v1 screen selection) | — | Idle | `Web(CancelPicker)` (second press = cancel, v1 row 6 semantics) |
| t58 | picker Active | `DisplaysChanged` | — | Idle | `Web(CancelPicker)` (geometry stale; v1 row 28 analogue) |

Mutual exclusion: `Selecting` (v1) and picker `Active` can never both hold: t5 (v1 `Hotkey(BeginSelection)` from Idle) is guarded by `picker == Idle`; otherwise t57 applies.

## 5.2 Entry B — browser companion (Chrome/Edge extension → Native Messaging relay → `\\.\pipe\PinletWebClip`)

### 5.2.1 Topology and why there is a relay

```
 Chrome / Edge                                                           Pinlet
┌──────────────────────────────┐   stdio (4-byte LE length + UTF-8 JSON)  ┌───────────────────────────┐   \\.\pipe\PinletWebClip    ┌─────────────────────┐
│ MV3 extension                │ ───────────────────────────────────────► │ pinlet.exe  (relay mode)  │ ═══ same framing ═════════► │ pinlet.exe (running) │
│ content script + service wkr │ ◄─────────────────────────────────────── │ started by the browser    │ ◄═══════════════════════════ │ PipeServer on UI loop │
└──────────────────────────────┘     sendNativeMessage reply              └───────────────────────────┘                              └─────────────────────┘
```
Extensions have **no** pipe/socket API; Native Messaging is the browser-sanctioned channel. The relay is `pinlet.exe` itself (no second binary): the browser launches the registered path with `argv[1] = "chrome-extension://<id>/"` (Chrome and Edge both), and `main.rs` branches **before** DPI, single-instance and tray initialisation: `if native_host::is_native_host_launch(&args) { return native_host::run(); }`. The relay is **std-only and `unsafe`-free**: Rust's `std::fs::OpenOptions` opens `\\.\pipe\…` byte-mode pipes as files.

### 5.2.2 Extension (MV3, no build step, no npm; `extension/`)

```json
{ "manifest_version": 3, "name": "Pinlet Web Clip", "version": "2.0.0", "minimum_chrome_version": "110",
  "key": "<PUBLIC KEY — fixes the extension ID so allowed_origins is deterministic>",
  "permissions": ["activeTab", "scripting", "nativeMessaging", "cookies", "storage"],
  "optional_host_permissions": ["https://*/*", "http://*/*"],
  "background": { "service_worker": "background.js" },
  "action": { "default_title": "Pin region to desktop (Pinlet)" },
  "commands": { "_execute_action": { "suggested_key": { "default": "Ctrl+Q" } } },
  "options_page": "options.html", "icons": { "16": "icons/16.png", "48": "icons/48.png", "128": "icons/128.png" } }
```
`extension/{manifest.json, background.js (≤400 lines), content/selector.js (≤400), lib/geometry.js (≤200, pure, node-tested), lib/cookies.js (mirrors core `validate_cookie_for_url`), options.html/js, icons/}`.

Flow (pseudo-JS):

```js
// background.js
chrome.action.onClicked.addListener(async (tab) => {                       // user gesture ⇒ permissions.request allowed
  await chrome.scripting.executeScript({ target:{tabId:tab.id}, files:['content/selector.js'] });
});
chrome.runtime.onMessage.addListener(async (msg, sender) => {
  if (msg.type !== 'region' || sender.id !== chrome.runtime.id || !sender.tab) return;
  const {page, region} = msg;                                   // page: url,title,innerWidth/Height,clientWidth,dpr,scrollX/Y
  const [zoom, win] = await Promise.all([chrome.tabs.getZoom(sender.tab.id), chrome.windows.get(sender.tab.windowId)]);
  const policy = (await chrome.storage.sync.get({cookie_policy:'non_http_only'})).cookie_policy;
  let cookies = [];
  if (policy !== 'off' && await ensureOriginPermission(page.url, policy)) {      // 'all' ⇒ per-origin consent dialog (stored)
    cookies = filterCookies(await chrome.cookies.getAll({url: page.url}), page.url, policy, 200);   // lib/cookies.js
  }
  const req = buildClipCreate({page, region, zoom, win, cookies, policy, browser: detectBrowser()});   // §5.2.5
  chrome.runtime.sendNativeMessage('com.pinlet.webclip', req, (reply) => reportResult(sender.tab.id, reply, chrome.runtime.lastError));
});
```
`selector.js` runs in an **isolated world**, builds a closed shadow-DOM overlay (`position:fixed; inset:0; z-index:2147483647`), dims the page, shows crosshair + size HUD, captures pointer events in the capture phase, `Esc`/right-click cancels, min 16×16 CSS px. It reports **viewport-relative** CSS coordinates (`getBoundingClientRect` space) and `scrollX/scrollY`; it never sends page content. Results: success ⇒ badge `✓` + a transient in-page toast; `lastError` *"Specified native messaging host not found"* ⇒ *"Enable Browser companion in Pinlet ▸ Settings ▸ Web"*; reply `clip.error` ⇒ its `message`.

### 5.2.3 Native-messaging registration (`ingress/nm_register.rs`, runs when the companion is enabled)

```text
manifest  = %LOCALAPPDATA%\Pinlet\nm\com.pinlet.webclip.json    (portable: .\data\nm\…)
{ "name":"com.pinlet.webclip", "description":"Pinlet WebClip bridge",
  "path":"C:\\Users\\…\\Pinlet\\pinlet.exe", "type":"stdio",
  "allowed_origins":[ "chrome-extension://<PINLET_EXT_ID>/", …web.companion.extension_ids ] }
registry  = HKCU\Software\Google\Chrome\NativeMessagingHosts\com.pinlet.webclip   (default = manifest path)
            HKCU\Software\Microsoft\Edge\NativeMessagingHosts\com.pinlet.webclip  (default = manifest path)
```
Per-user only (no admin). Re-written on every start when enabled and the exe path changed. Disabling the companion (or `pinlet.exe --unregister-native-host`, called by the installer's uninstaller) deletes both keys and the manifest. `PINLET_EXT_ID` is a build-time constant derived from the extension `key` by `cargo xtask ext-id`.

### 5.2.4 Relay mode (`pinlet-app/src/native_host.rs`, ≤ 230 lines, std only)

```rust
pub fn is_native_host_launch(args: &[String]) -> bool { args.get(1).is_some_and(|a| a.starts_with("chrome-extension://")) }
pub fn run() -> i32 {
    // loop { frame = read_frame(stdin)?;  match relay_one(&frame) { Ok(rep) => write_frame(stdout, rep), Err(e) => write_frame(stdout, synth_error(e)) } }
    // EOF on stdin ⇒ exit 0 (the browser closed the port).
}
fn relay_one(frame: &[u8]) -> Result<Vec<u8>, RelayError> {
    // 1. connect(): OpenOptions::new().read(true).write(true).open(r"\\.\pipe\PinletWebClip")
    //      NotFound  ⇒ spawn `current_exe() --no-splash` detached (creation_flags CREATE_NO_WINDOW|DETACHED_PROCESS), retry every 150 ms up to 6 s
    //      ERROR_PIPE_BUSY (os error 231) ⇒ retry every 100 ms up to 3 s
    //      still failing ⇒ RelayError::Unavailable ⇒ synthesized {"type":"clip.error","code":"declined","message":"Enable Browser companion in Pinlet settings"}
    // 2. write 4-byte LE length + frame;  3. read one reply frame (helper thread + recv_timeout 15 s);  4. drop pipe (server disconnects)
}
```
Framing is the **same** codec as the pipe (`pinlet-core::web::frame`: `FrameDecoder::push(&[u8]) -> Vec<Result<Vec<u8>, FrameError>>`, `encode_frame`). Limits: ≤ 1 MiB per frame (browser→host allows far more; host→browser is capped at 1 MiB by Chrome), zero-length ⇒ error. `native_host.rs` does **no** JSON parsing beyond what it must (it forwards bytes), so it cannot be a parsing attack surface.

### 5.2.5 Wire protocol v1 (JSON; implemented by `pinlet-core::web::protocol`)

```json
// extension → Pinlet
{ "v":1, "type":"clip.create", "req_id":"c3f9…", "browser":"chrome", "ext_version":"2.0.0",
  "page":   { "url":"https://exchange.example/trade/BTC-USDT", "title":"BTC/USDT",
              "inner_w":1536, "inner_h":730, "client_w":1521, "dpr":1.25, "zoom":1.0, "scroll_x":0, "scroll_y":240 },
  "region": { "x":420.0, "y":96.0, "w":640.0, "h":360.0 },
  "window": { "left":120, "top":40, "width":1552, "height":850 },
  "cookie_policy":"non_http_only",
  "cookies":[ { "name":"theme","value":"dark","domain":".exchange.example","path":"/","secure":true,
                "http_only":false,"same_site":"lax","expires":1799999999.0 } ] }
// other client messages:  {"v":1,"type":"hello","browser":"chrome","ext_version":"2.0.0"}
//                         {"v":1,"type":"clip.refresh_cookies","req_id":"…","url":"https://…","cookie_policy":"…","cookies":[…]}
//                         {"v":1,"type":"ping","req_id":"…"}
// Pinlet → extension
{ "v":1, "type":"clip.ack",   "req_id":"c3f9…", "widget_id":"w-0007" }
{ "v":1, "type":"clip.error", "req_id":"c3f9…", "code":"runtime_missing", "message":"…" }   // invalid|declined|runtime_missing|busy|engine_failed|version_mismatch|too_large
{ "v":1, "type":"clip.refresh_cookies.ack", "req_id":"c3f9…", "count":3 }
{ "v":1, "type":"hello.ack",  "app_version":"2.0.0", "web_runtime":"131.0.2903.51" }
{ "v":1, "type":"pong" }
```

```rust
// web/protocol.rs
#[derive(Deserialize)] #[serde(tag = "type")]
pub enum ClientMsg {
    #[serde(rename = "hello")]               Hello { v: u32, browser: BrowserKind, ext_version: String },
    #[serde(rename = "clip.create")]         ClipCreate(Box<ClipCreateRequest>),
    #[serde(rename = "clip.refresh_cookies")] RefreshCookies(Box<RefreshCookiesRequest>),
    #[serde(rename = "ping")]                Ping { v: u32, req_id: String },
}
#[derive(Deserialize)] pub struct ClipCreateRequest { pub v: u32, pub req_id: String, pub browser: BrowserKind, pub ext_version: String,
    pub page: PageInfo, pub region: CssRect, pub window: BrowserWindowInfo,
    #[serde(default)] pub cookies: Vec<CookieRecord>, #[serde(default)] pub cookie_policy: CookiePolicy }
#[derive(Serialize)] #[serde(tag = "type")] pub enum ClipReply {
    #[serde(rename = "clip.ack")] Ack { v: u32, req_id: String, widget_id: String },
    #[serde(rename = "clip.error")] Error { v: u32, req_id: String, code: ErrCode, message: String },
    #[serde(rename = "hello.ack")] HelloAck { v: u32, app_version: String, web_runtime: Option<String> },
    #[serde(rename = "clip.refresh_cookies.ack")] RefreshAck { v: u32, req_id: String, count: u32 },
    #[serde(rename = "pong")] Pong { v: u32 } }

/// Everything the reducer needs; produced ONLY by validate(), so the reducer never sees raw input.
pub struct ValidatedClip { pub spec: WebClipSpec, pub browser_window: BrowserWindowInfo, pub cookies: Vec<CookieRecord>, pub rejected_cookies: u32, pub req_id: String }
impl ClipCreateRequest { pub fn validate(self, caps: &ProtocolLimits) -> Result<ValidatedClip, ProtocolError>; }
```
Validation (`ProtocolError → ErrCode::Invalid|TooLarge|VersionMismatch`): `v == 1`; `req_id` ≤ 64 ASCII; `WebUrl::parse(page.url)`; `inner_w ∈ [200, 16384]`, `inner_h ∈ [120, 16384]`, `client_w ≤ inner_w`, `dpr ∈ [0.5, 8]`, `zoom ∈ [0.25, 5]`, all floats finite, region inside the viewport (clamped, error if < 8×8 CSS px after clamping), `scroll_*` finite ≥ 0, ≤ 200 cookies passed through `filter_cookies` (§2.7), frame ≤ 1 MiB and JSON ≤ 256 KiB. Unknown JSON fields are **ignored** (forward compatibility); a higher `v` ⇒ `version_mismatch`.

### 5.2.6 Pipe server (`ingress/pipe_server.rs`) — security-first, no thread

```text
CreateNamedPipeW( r"\\.\pipe\PinletWebClip",
    PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,     // first-instance ⇒ no squatting by another process
    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,   // never reachable over SMB
    nMaxInstances = 1, out/in buffer = 64 KiB, default timeout 0,
    SECURITY_ATTRIBUTES{ DACL = "D:P(A;;GA;;;<current-user-SID>)(A;;GA;;;SY)" } )   // built via ConvertStringSecurityDescriptorToSecurityDescriptorW
```
State machine (all on the UI thread; the overlapped `OVERLAPPED.hEvent` is the extra wait handle in `MsgWaitForMultipleObjectsEx` — **no new thread, 0 % idle CPU**):

```
 Listening ──ConnectNamedPipe signaled──► Verifying ──client ok──► Reading ──full frame──► Dispatched ──ReplyIngress──► Writing ──done──► Reset→Listening
                                              │ reject                │ stall 5 s / oversize / bad frame      │ no reply in 15 s
                                              └────────────► Disconnect + log ◄────────────────────────────────┘
```
- **Client verification (`client_verify.rs`):** `GetNamedPipeClientProcessId` → `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` → `QueryFullProcessImageNameW` must equal Pinlet's own exe path (case-insensitive, canonicalised). Only the relay (our exe) is accepted. (Defence in depth on top of the user-only DACL.)
- **Rate limit:** ≥ 1 s between accepted `clip.create`; ≤ 1 pending request.
- **Lifecycle:** the server exists **only** while `web.companion.enabled = true` (`SetCompanion{enabled}`); when disabled, the pipe does not exist (no listener, no handle, no cost). Enabling also runs `nm_register`; disabling runs `unregister`.
- **Logging:** `req_id`, `browser`, URL **host only**, cookie *count* — never paths, query strings, cookie names or values.

### 5.2.7 Placement: "generate the mini-window in place" (`placement.rs` + `viewport_probe.rs`)

Goal: put the widget exactly over where the region was on screen. Two sources, preferred first:

1. **Native probe (exact).** At request time the browser is the foreground window. `viewport_probe::probe()`: `GetForegroundWindow()` → class starts with `Chrome_WidgetWin_` → `EnumChildWindows` for `Chrome_RenderWidgetHostHWND` → `ClientToScreen(0,0)` + `GetClientRect` ⇒ `vp_origin` and `vp_phys` (**physical** px). Then **`k0 = vp_phys.w / inner_w`** (measured physical px per CSS px — absorbs OS scale, browser zoom and rounding) and
   `frame = ScreenRect( vp_origin.x + round(region.x·k0), vp_origin.y + round(region.y·k0), round(region.w·k0), round(region.h·k0) )`.
2. **Heuristic (fallback if no foreground browser or class mismatch).** `os_scale = dpr / zoom`; `win_left/top` (from `chrome.windows.get`, DIPs) `× os_scale`; `chrome_h = (outer_h·os_scale) − inner_h·dpr − bottom_border(≈ 8·os_scale unless maximised)`; `vp_origin ≈ (win_left·os_scale + border, win_top·os_scale + chrome_h)`; `k0 = dpr`. Placement error is typically a few pixels; the widget is draggable anyway.
Both paths end with `VirtualDesktop::clamp_rect_visible` (v1) and the monitor chosen by `monitor_for_rect`. `placement.rs` is a **pure function** over `(ProbeResult | HeuristicInput, region, desktop)` with unit tests for negative-origin monitors and mixed DPI; only `probe()` itself is Win32.

### 5.2.8 Threat model (summary)

| Threat | Control |
|---|---|
| Another local process talks to the pipe | Opt-in listener; DACL = current user + SYSTEM; `FIRST_PIPE_INSTANCE`; `REJECT_REMOTE_CLIENTS`; client image path must be Pinlet's own exe |
| Another extension impersonates ours | NM manifest `allowed_origins` pins the extension ID (key-derived); relay mode ignores other origins (`argv[1]` check) |
| Web page tries to trigger a clip | Pages cannot call NM; selector runs in an isolated world and the SW checks `sender.id`/`sender.tab` |
| Cookie leakage / injection | Policy default `NonHttpOnly`; `All` needs per-origin consent; `validate_cookie_for_url` domain-match gate in both JS and Rust; values never logged, wiped after apply; one-way flow |
| Malicious URL scheme / SSRF-like abuse | `WebUrl` allows only `http(s)`; `NavigationStarting` re-enforces; `NewWindowRequested` opens the *system browser*, never a new in-process window; downloads cancelled; all permissions denied by default |
| Resource exhaustion | frame ≤ 1 MiB, JSON ≤ 256 KiB, ≤ 200 cookies, 1 clip/s, `max_widgets` |
| Tampered NM manifest | HKCU-writable only by the same user (already a full compromise of that account); re-written from trusted code on each start |

## 5.3 Shared reducer rows for both entries (**t59–t75**)

| # | Event | Guard | Commands |
|---|---|---|---|
| t59 | `Web(ClipRequested{conn, req})` | companion enabled ∧ validate ok ∧ runtime ok ∧ below limit | alloc id; `placement` ⇒ `WidgetState::from_web_clip`; `Web(Create{cookies})`; `pending_clips[conn] = id` |
| t60 | `ClipRequested` | `validate` fails | `Web(ReplyIngress{conn, Error{invalid|too_large|version_mismatch}})` |
| t61 | `ClipRequested` | runtime Missing | reply `runtime_missing` + toast (once) |
| t62 | `ClipRequested` | `web_live ≥ max_widgets` | reply `busy` |
| t63 | `ClipRequested` | companion disabled / rate-limited | reply `declined` |
| t64 | `Web(Created{id})` | `pending_clips` has `id` | `Web(ReplyIngress{conn, Ack{widget_id}})`; `UpdateTray`; `PersistWidgets` |
| t65 | `Web(CreateFailed{id, e})` | — | remove from registry; reply `engine_failed` if pending; `Toast(Error, …)`; `UpdateTray` |
| t66 | `Web(RefreshCookies{conn, url, cookies})` | a widget with matching host exists | `Web(SyncCookies{id,…})` for each; reply ack(count) — else reply `invalid` |
| t67 | `SettingsChanged` altering `web.companion.enabled` | — | `Web(SetCompanion{enabled})`; `PersistConfig` |
| t68 | `Web(CompanionState(s))` | — | `UpdateSettingsWidgets` (status line) ; `Toast` on `Error` (once per cause) |
| t69 | `Web(Page{id, ProcessFailed\|Crashed})` | — | `ApplyWidgetPatch{health = CaptureLost{reason}}`; engine auto-reloads with backoff |
| t70 | `Web(Page{id, Title(t)})` | title not user-edited | registry title; `PersistWidgets` (debounced); `UpdateTray` |
| t71 | `Web(Engine(Failed{reason}))` | — | `Toast(Error)` once per reason; mirrors `WebState.engine` |
| t72 | `Web(Engine(other))` | — | mirror `WebState.engine`; `UpdateSettingsWidgets` (e.g. "Web engine: warm — 3 widgets") |
| t73 | `Widget{id, Close…}` / `Tray(CloseWidget)` for a web widget | — | if interactive ⇒ `Exit(WidgetClosing)`; v1 `DestroyWidget(id)` (executor routes to the web engine); `PersistWidgets`; `UpdateTray` |
| t74 | `Widget{id, ContextAction(CopyToClipboard\|SaveToFile)}` for a web widget | — | `Web(CapturePreview{id, request_id})`; on `Web(Preview{…})` ⇒ crop to `region·render_k` (pure) ⇒ v1 `Export` with new `ExportSource::Image(Box<CpuImage>)` (additive variant) |
| t75 | `QuitRequested` | any web widget / picker / companion | prepend `Web(CancelPicker)`, `Web(SetCompanion{false})`-without-persist, interactive exit; v1 shutdown sequence then `Web(shutdown)` before `Quit` (platform `shutdown()` runs §2.8 with a 2 s cap) |

---

# Chapter 6 — Persistent State: `state.json` Schema v2 and Migration

## 6.1 File layout

```json
{
  "schema_version": 2,
  "saved_by": "2.0.0",
  "snapshots": [],
  "widgets": [
    { /* every v1 entry — byte-for-byte what v1 wrote: ScreenRegion / Window / Snapshot */ },
    {
      "id": 7,
      "title": "BTC/USDT",
      "mode": { "kind": "web_clip", "spec": {
          "url": "https://exchange.example/trade/BTC-USDT",
          "viewport": { "width_css": 1536, "height_css": 730, "dpr": 1.25, "scrollbar_w_css": 15 },
          "region":   { "x": 420.0, "y": 96.0, "w": 640.0, "h": 360.0 },
          "scroll":   { "x": 0.0, "y": 240.0 },
          "strategy": "VisualOffset", "scrollbar": "TransparentGutter", "cookie_policy": "NonHttpOnly",
          "origin": "Chrome", "muted": true, "reload_every_s": null, "user_agent": "Desktop",
          "title_hint": "BTC/USDT", "hide_selectors": [] } },
      "frame": { "x": 120, "y": 80, "w": 800, "h": 450 },
      "source_size": { "w": 800, "h": 450 },
      "scale": 1.0, "opacity": 0.85, "always_on_top": true, "interaction": "Normal", "lock_aspect": true,
      "refresh": "manual", "visible": true, "created_at_unix_ms": 1796608000000
    }
  ],
  "web": { "profile_epoch": 1 }
}
```
The modes in `PersistedWidgetMode` keep their v1 `kind` tags. The snapshot
index keeps its v1 shape. The additional `web_clip` mode stores a `WebClipSpec`
under `spec`. As in v1, `health` is transient.

## 6.2 Field contract for the `WebClip` entry

| Field | Type | Req. | Default | Range / validation (`WebClipSpec::validated`, repairs where possible, else drops the entry) |
|---|---|---|---|---|
| `url` | string | **yes** | — | `WebUrl::parse`; http/https; ≤ 2048 B |
| `viewport.width_css` / `height_css` | u32 | **yes** | — | 200..=16384 / 120..=16384 |
| `viewport.dpr` | f32 | **yes** | — | 0.5..=8 (repair: clamp) |
| `viewport.scrollbar_w_css` | u16 | no | 0 | 0..=40 |
| `region.{x,y,w,h}` | f32 CSS px | **yes** | — | finite, ≥ 0, clamped inside viewport, `w,h ≥ 8` (else drop) |
| `scroll.{x,y}` | f32 | no | 0 | finite, ≥ 0, ≤ 1e7 |
| `strategy` | enum | no | `VisualOffset` | unknown ⇒ `VisualOffset` |
| `scrollbar` | enum | no | `TransparentGutter` | unknown ⇒ default |
| `cookie_policy` | enum | no | `NonHttpOnly` | unknown ⇒ `Off` (fail closed) |
| `origin` | enum | no | `Debug` | unknown ⇒ `Debug` |
| `muted` | bool | no | `true` | — |
| `reload_every_s` | u32? | no | `null` | `null` or 5..=86400 |
| `user_agent` | enum | no | `Desktop` | — |
| `title_hint` | string | no | `""` | ≤ 128 chars |
| `hide_selectors` | [string] | no | `[]` | ≤ 16 items × 200 chars; no `{ } </` |
| **`frame`** (widget level) | `ScreenRect` | **yes** | — | position **and** size of the mini-window; clamped onto the current `VirtualDesktop` on restore (v1 rule) |
| **`opacity`** (widget level) | `Opacity` | no | 1.0 | 0.20..=1.00 (the type clamps) |
| `source_size`, `scale` | | | | `scale` recomputed on load; `k = frame.w / region.w` is **derived**, never stored |

Not persisted (by design): input mode (restart ⇒ **Pin**), health, cookies (they live only in Chromium's profile), engine state, picker state, handoff tokens, any page content.

## 6.3 Backward-compatible migration (`web/persist_v2.rs`, pure, runs on Linux CI)

```rust
pub const STATE_SCHEMA_CURRENT: u32 = 2;
pub enum LoadOutcome {
    Loaded { state: serde_json::Value, report: MigrationReport },     // already migrated to v2 in memory
    Future { found: u32 },                                            // file written by a newer Pinlet
    Corrupt { error: String },
}
pub struct MigrationReport { pub from: u32, pub to: u32, pub dropped: Vec<DroppedEntry>, pub repaired: Vec<String>, pub needs_backup: bool }
pub fn load_state(bytes: &[u8]) -> LoadOutcome;
pub fn migrate_state(v: serde_json::Value) -> Result<(serde_json::Value, MigrationReport), StateError>;   // operates on Value, not on typed structs
```

| From | To | Operation |
|---|---|---|
| bare array (pre-versioned) | 1 | wrap as `{ "schema_version":1, "widgets":[…] }` |
| **1** | **2** | set `schema_version = 2`; add `"saved_by"`; add `"web": { "profile_epoch": 1 }`; **do not touch any existing widget** (the `WebClip` variant is purely additive); then run `WebClipSpec::validated` over any `WebClip` entries (none exist in v1 data, but the same pass is used for every future load) |
| 2 | 2 | validate entries; drop/repair per §6.2; report |
| > 2 | — | `LoadOutcome::Future`: file is renamed to `state.json.future-<ver>-<unix>`, Pinlet starts with an empty registry and toasts once (never overwrites newer data) |

Rules:
1. **Never lose v1 data:** before the **first write** after a `1 → 2` migration, copy `state.json` → `state.json.v1.bak` (atomic copy; never overwrite an existing `.bak`). This is also the downgrade path (the documented way back to v1.x; a v1 binary may skip unknown `WebClip` entries but will not delete the `.bak`).
2. **Atomic writes** (v1 store: tmp + fsync + rename), debounced 500 ms (v1).
3. **Entry-level isolation:** one corrupt widget never prevents others from loading (v1 M7 rule, kept): dropped entries are listed in the log (host only for URLs) and in a one-time toast "N widgets could not be restored".
4. `config.toml` schema 1 → 2 is additive (`config/migrate.rs`: set `schema_version = 2`; new keys come from `#[serde(default)]`; hotkey conflicts for the two new defaults are handled by v1's conflict path — toast + tray "unavailable").
5. Snapshot cache (`cache/snapshots/`) is **not** used for web clips (no frame is stored; the page is the source of truth).

## 6.4 Restore semantics

| `general.restore_widgets_on_start` | `web.restore_mode` | Behaviour for web widgets |
|---|---|---|
| false | — | Not restored (v1 semantics). |
| true | `immediate` (default) | Created at boot like v1 live widgets ⇒ engine starts at boot (this *is* "web component enabled", so the ≤ 15 MB idle budget does not apply to this configuration). Loaded **after** tray/hotkeys/splash, one at a time with 150 ms spacing to avoid a launch storm. |
| true | `dormant` | Entries are registered with `health = PausedByUser`, **no lease, no engine, no window**; the tray lists "Load ‘title’"; the first load starts the engine. Keeps the ≤ 15 MB idle promise after reboot. |
Missing engine/runtime at boot ⇒ entries become dormant + one toast. Monitor topology repair uses v1 `clamp_rect_visible`. Placeholders never persist `interaction = ClickThrough`+`Interactive` combos (guarded in `validated`).

## 6.5 `config.toml` additions (schema 2)

```toml
schema_version = 2

[general]
language = "System"                 # v2.1. Missing keys in existing files use the same default.
exclude_from_capture = true         # v2.1. Applies to Pinlet's visible top-level window classes.

[hotkeys]
begin_web_selection  = "Ctrl+Alt+W"      # hotkey id 5
toggle_web_interactive = "Ctrl+Alt+I"    # hotkey id 4

[web]
enabled = true
max_widgets = 6                    # 1..=12
idle_teardown_ms = 3000            # 0..=60000   (engine grace period, §2.3)
restore_mode = "immediate"         # "immediate" | "dormant"
interactive_after_pick = false
glow_hex = "#00E5FF"
mute_by_default = true
allow_clipboard_read = false       # Interactive mode only: lets pages read the clipboard (clipboard-write is always allowed in Interactive)
session_cookie_ttl_days = 14       # 0 disables promotion (§2.6)
cookie_checkpoint_min = 30
profile_max_mb = 1024
suspend_hidden_after_s = 60        # hide-all ⇒ IsVisible=false, then TrySuspend after N s; 0 = never suspend (pages keep updating while hidden, costs CPU/RAM)
height_trim = false                # see §3.10
smartscreen_checks = true

[web.companion]
enabled = false                    # opt-in: creates the pipe + registers native messaging
cookie_policy = "non_http_only"    # "off" | "non_http_only" | "all"
extension_ids = []                 # extra (development) extension IDs appended to allowed_origins
```
`WebConfig::validated()` clamps/repairs (never fails), `docs/config-reference.md` gains every key (the v1 test "every config key appears in the reference" covers it).

In v2.1, changing `general.exclude_from_capture` applies the current display
affinity to existing image widgets, web widgets, Settings, the splash and the
selection overlays through the Windows UI thread. Newly created windows in
these classes inherit the setting. This edit queues an atomic config write
without the general settings debounce.


---

# Chapter 7 — Phased Milestones (M9 → M11-B) and Acceptance Test Matrix

## 7.1 Overview

| Step | Name | Platform | Deliverable (one sentence) | Depends on |
|---|---|---|---|---|
| **M9** | Pure domain, contracts, persistence | any OS (no WebView2) | Core model + reducer rows + HAL traits + `state.json` v2 migration, fully unit-tested; app behaves exactly like v1 | v1 |
| **M10** | WebView2 engine + portal + Pin-mode widgets | Windows | Lazy lease-counted engine, shared profile, viewport-locked clipped widgets that behave like v1 widgets, restore, memory reclamation | M9 |
| **M11-A** | Interactive mode + in-app picker (Entry A) | Windows | Pin⇄Interactive focus machine with IME, glow, tray/hotkey/menu entry, `Pin web region…` picker with handoff | M10 |
| **M11-B** | Browser companion (Entry B) + cookies + hardening | Windows + Chrome/Edge | MV3 extension → NM relay → named pipe → in-place widget, cookie bridge, installer/privacy docs, budget audit & soak | M10 |

Test-name prefixes (all headless unless stated): `t30…t75` reducer rows · `p01…p14` portal · `css01…` CSS builder · `u01…` URL · `cl01…` clip validation · `c01…c25` cookies · `f01…f10` frame codec · `pr01…pr16` protocol · `pl01…pl08` placement · `pk01…pk10`/`pg01…pg08` picker · `m01…m12` state migration · `cfg01…` config · `hk01…` hotkeys · `e01…` engine phase · `l01…` lease · `td01…` teardown plan · `pa01…` portal-apply plan · `ht01…` hit-test (web) · `af01…` foreground classification · `fx01…` focus plan · `nh01…` native host · `nm01…` registration · `ps01…` pipe FSM · `js01…` extension (node).

---

## 7.2 M9 — Pure domain, contracts and persistence (headless)

**Objective / verifiable effect:** `cargo test --workspace` is green on Windows **and** Linux; the app binary built from M9 behaves **exactly** like v1 (web commands log "not available yet" and show one toast). No `webview2-com` in the tree.

**Step 0 — reconcile & make room (mandatory first commit):** (a) produce `docs/adr/0030-v2-reconciliation.md` (document-name → repo-name table, A0–A4 outcomes); (b) run `scripts/check-file-size --report`; split `reducer.rs`, `executor.rs`, `widget_proc.rs` if > 480 lines (behaviour-neutral; v1 tests unchanged); (c) extend `check-file-size` to `extension/**/*.js` (cap 400).

**Deliverables (files):** everything under `pinlet-core/src/web/*`, `config/web.rs`, `controller/{web_event,web_command,web_state,web_reducer}.rs`, `widget/state.rs` (`WebClip`), `hotkey` additions, `config/migrate.rs` 1→2, `pinlet-platform/src/{web.rs,web_ingress.rs}` + `Null*` impls + `Platform` fields + `PlatformCapabilities`/`PlatformPaths` additions + `ClipboardService::get_text`, `pinlet-app` executor routing stubs for `AppCommand::Web`, `docs/{adr/0030,testing-web.md(skeleton)}`, CHANGELOG. **Exhaustive-match fix-ups** in v1 code are done **without `_ =>` wildcards** (let the compiler list every site).

**Acceptance checkpoints**
- All v1 tests `t01–t29` pass without edits (CI job `v1-regression`).
- `cargo tree -p pinlet-core` shows no `windows`/`webview2-com` (job `core-purity`).
- A v1-era `state.json` (fixtures `testdata/state_v1_*.json`: empty, 1 ScreenRegion, mixed Window+Snapshot, bare-array legacy) loads, migrates to v2 in memory, and re-serialises with every v1 widget **semantically identical** (golden compare).
- Binary built from M9: idle private WS within ±0.5 MB of the v1 baseline recorded by `scripts/measure-memory.ps1` (proves no accidental eager init).
- `--no-default-features` build succeeds (the feature exists already as a no-op in this step).

**Memory-reclamation criterion:** none new; **regression-only** (as above).

**Headless unit-test checklist (names are normative)**
| Area | Tests |
|---|---|
| Portal math §3.4 | `p01` worked example (1536×730, R=(420,96,640,360), fw=800 ⇒ k=1.25, bounds 1920×913, offset (−525,−120)) · `p02` I3 resize invariance at constant k · `p03` proptest I1 `bounds_w/render_k ≥ vw` for random vw/k (ceil) · `p04` I4 integer offsets · `p05` `live=true` freezes `render_k` and changes only `visual_scale`/clip · `p06` `k_cap` area clamp ⇒ `degrade=TooLarge`, `visual_scale>1` · `p07` `K_MIN` clamp · `p08` zero/NaN/∞ inputs never panic, never NaN · `p09` `reveal_resize` left/top edges move `R.x/R.y` · `p10` `reveal_resize` keeps k constant · `p11` `client_to_webview` round-trip · `p12` `zoom_fallback = render_k/r` · `p13` negative/huge region clamped · `p14` aspect from region feeds v1 `constrain_aspect` correctly |
| CSS builder | `css01` TransparentGutter w/ W=15 golden · `css02` W=0 omits gutter rules · `css03` Hide policy golden · `css04` `hide_selectors` escaping/rejection of `{`,`}`,`</` · `css05` CssTransform adds html transform · `css06` scroll-restore snippet only when scroll≠0 · `css07` no `scrollbar-width` under TransparentGutter · `css08` output is ASCII-safe/JS-escaped |
| URL | `u01` http/https ok · `u02` `javascript:`/`file:`/`data:`/`ftp:` rejected · `u03` control chars rejected · `u04` >2048 rejected · `u05` empty host rejected · `u06` host lower-casing/userinfo/port stripping · `u07` `from_clipboard_text("  <https://a.b/c>.\n")` · `u08` bare `a.b/c` ⇒ https · `u09` multi-line takes first token · `u10` plain words ⇒ None · `u11–u16` IDN/IPv6 literal/`[::1]:8080`/localhost allowed |
| Clip validation | `cl01` region clamp · `cl02` min 8×8 · `cl03` non-finite rejected · `cl04` dpr clamp · `cl05` reload_every range · `cl06` hide_selectors cap · `cl07` unknown enums repair (cookie_policy ⇒ Off) · `cl08` serde round-trip · `cl09` missing optional fields default · `cl10` `scale = k/k0` consistency |
| Cookies | `c01–c25`: domain suffix match / host-only / leading-dot · `com`, `.com`, single-label rejected · `__Host-`/`__Secure-` prefix rules · Secure on http URL · HttpOnly under each policy · name/value limits & `;`/control chars · 200 cap · expiry mapping · SameSite mapping · redacting `Debug` never prints value · **shared golden vectors** `testdata/cookie_vectors.json` (also consumed by the JS tests in M11-B) |
| Frame codec | `f01` single frame · `f02` split across pushes (1-byte chunks) · `f03` two frames in one push · `f04` zero length ⇒ error · `f05` > 1 MiB ⇒ error and decoder reset · `f06` length header split · `f07` trailing partial retained · `f08` encode/decode round-trip · `f09` random-chunk proptest · `f10` max-size boundary |
| Protocol | `pr01` valid `clip.create` ⇒ spec · `pr02` `v=2` ⇒ version_mismatch · `pr03` bad URL · `pr04` inner_w bounds · `pr05` client_w > inner_w · `pr06` region outside viewport clamps / too small errors · `pr07` NaN · `pr08` cookies > 200 · `pr09` JSON > 256 KiB ⇒ too_large · `pr10` unknown fields ignored · `pr11` refresh_cookies shape · `pr12` hello/ping · `pr13` reply serialisation golden · `pr14` req_id charset · `pr15` HttpOnly cookie dropped under `non_http_only` + counted · `pr16` cookie for other domain dropped + counted |
| Placement | `pl01` probe path exact (k0 = vp_phys/inner_w) · `pl02` heuristic path 125 %/zoom 1 · `pl03` browser zoom 150 % · `pl04` monitor at x=−2560 · `pl05` mixed DPI · `pl06` off-screen ⇒ clamp_rect_visible · `pl07` maximised vs windowed border · `pl08` degenerate inputs |
| Picker | `pk01–pk10`, `pg01–pg08` (see §5.1.2): phase transitions, min size 8 CSS px ⇒ Reset, selection→css/screen mapping at m=1.0/1.25/1.5/2.0, clamp inside viewport, cancel at every phase, `Ctrl`/`Shift` modifier capture |
| Reducer rows | `t30…t75` (**one test per row**, §4.2, §5.1.5, §5.3) + `t76_interactive_never_persisted` + `t77_one_interactive_at_a_time` |
| Migration/config | `m01` bare array ⇒ v2 · `m02` v1 ⇒ v2 widgets untouched · `m03` v2 round-trip · `m04` WebClip invalid entry dropped, others kept · `m05` future version ⇒ `Future` · `m06` corrupt JSON ⇒ `Corrupt` · `m07` `.v1.bak` decision (`needs_backup` true once) · `m08` unknown enum repair · `m09` clamp frame onto desktop · `m10` ClickThrough+Interactive impossible · `m11` ids re-seeded after load (`IdAllocator::seed_after`) · `m12` order preserved · `cfg01` config v1 ⇒ v2 adds `[web]` defaults · `cfg02` clamps · `cfg03` hotkey defaults parse · `cfg04` conflict with existing hotkeys detected · `hk01–hk04` |
| HAL | `Null*` impls return `Disabled`/`Err("unsupported")`; `Platform` constructs without web feature |

---

## 7.3 M10 — WebView2 engine, portal and Pin-mode widgets (Windows)

**Objective / verifiable effect:** `pinlet.exe --debug-web-clip <url> --viewport 1536x730 --region 420,96,640,360 [--scroll 0,240]` pins a live web region that behaves like a v1 widget in every Pin-mode way, keeps updating after the "source browser" is closed, survives restart, and **after the last widget closes the WebView2 engine disappears completely**.

**Deliverables (files):** `web_widget/{mod, runtime_probe, env_options, engine, lease, profile, teardown, host, host_events, host_nav, composition, portal_apply, css_inject, window, window_proc, chrome_render (hover+badge+placeholder), context_menu_web (v1 items + Reload/Mute/Open in browser/Copy URL), cookies (apply only), session_cookies}.rs`; `pinlet-app/src/web_executor.rs`; message-loop hook `engine.next_deadline()/on_timer()`; restore flow (immediate/dormant, §6.4); `scripts/measure-web.ps1`; `scripts/serve-test-pages.ps1` + `docs/test-pages/*` (§7.7); ADRs `0031-composition-hosting`, `0034-viewport-portal`, `0033-session-cookie-promotion`; spike reports S0–S2, S4, S5, S9, S10 in `docs/adr/0037-web-spikes.md`.

**Acceptance checkpoints**
1. **Independence from the source (Goal 1).** With a ticking test page (`ticker.html`: clock + WebSocket-like `setInterval` counter, served from `127.0.0.1`) pinned, close/minimise the originating browser window: the widget keeps ticking at full rate for ≥ 10 min.
2. **Not occluded / no bleed-through.** Maximise another window under and over it (widget stays topmost); play a full-screen video elsewhere; place a v1 ScreenRegion live widget over the web widget — the mirror never shows the web widget (affinity exclusion), and the web widget never shows its neighbours (it is rendered, not captured).
3. **Layout lock.** `breakpoint.html` shows `innerWidth`, `devicePixelRatio`, layout label (desktop/tablet/mobile). Resize the widget through 0.5×, 1×, 2×: `innerWidth` is constant (= V), label never changes, **zero** `resize` events logged, `devicePixelRatio == k` within 0.01 after the Final commit; text is crisp at 0.5/1/2 (screenshot diff vs reference within tolerance).
4. **Pin-mode parity with v1 (re-run the v1 M4 matrix for web widgets):** drag, 8-edge resize with aspect lock, **Shift-resize reveals** (k constant, `R` changes), wheel opacity clamped 20–100 %, Ctrl+wheel scale, double-click reset, click-through + `Ctrl+Alt+L`, `Ctrl+Alt+H`, not in taskbar/Alt-Tab, **no focus theft** (type in Notepad while dragging), moving 100 % → 150 % monitor keeps physical size and `k`.
5. **Persistence.** Restart restores position/size/opacity/URL/viewport/region; `dormant` mode creates no engine until "Load".
6. **Login persistence.** `login.html` (sets one persistent cookie and one **session** cookie, and shows both): log in once (via the debug Interactive stub `--debug-interactive`, since M11-A is not built yet), close Pinlet, relaunch ⇒ still logged in for both cookies (session cookie promoted for the clip's host only; a third-party session cookie on another host is **not** promoted).
7. **Memory & lifecycle gates (via `measure-web.ps1`, §7.6):** G-MEM-1…G-MEM-6.
8. Cold start → first paint ≤ 2.0 s; warm ≤ 0.5 s; idle (no web) thread count and private WS unchanged vs M9.
9. Runtime missing (simulated by `PINLET_FORCE_NO_WEBVIEW2=1`) ⇒ one toast, v1 features unaffected.
10. Spike results recorded; **S0 pass** (no `ws2_32`/`winhttp`/`wininet` imports, single `windows` version) is a hard gate for merging.

**Memory-reclamation verification (specific to this step):** run scenario `cycle` (open 3 widgets → close all → wait 15 s) × 20: after every cycle **0** `msedgewebview2.exe` whose command line contains `WebViewProfile`; Pinlet private WS ≤ 15 MB and drift over 20 cycles ≤ 3 MB; thread count = idle; handle count ≤ idle + 10; `BrowserProcessExited` observed in the log within 5 s each time. A failure of G-MEM-2 attributable to in-process residue triggers **D30** (document in ADR 0035, do not silently raise the budget).

**Headless unit-test checklist (Windows CI, no browser needed — platform code is structured as pure planners + thin COM shims)**
| Tests | What |
|---|---|
| `e01–e12` | `EnginePhaseMachine`: Cold→Warming on acquire; acquire while Warming queues; env failure ⇒ Failed + queued widgets fail; Warm→Draining when leases→0; acquire during Draining cancels it; deadline ⇒ teardown; Failed auto-clear; limit reached; release below zero panics-free (saturating, logs); idle_teardown_ms=0 ⇒ immediate; shutdown from every phase; deadline arithmetic |
| `l01–l04` | `Lease` RAII: drop releases once; double-drop impossible; release on error path; lease survives engine phase changes |
| `td01–td05` | `plan_teardown(&state) -> Vec<TeardownStep>` order: Checkpoint → DropHosts → ArmExitEvent → DropEnv → AwaitExit(5 s) → DropGfx → Trim → SetCold; Quit variant has 2 s cap; skip checkpoint when ttl=0 |
| `sc01–sc08` | `select_promotable(cookies, allow_hosts, now, ttl)`: only session cookies, only allow-listed hosts, flags preserved, expiry = now+ttl, ttl=0 ⇒ none, third-party excluded |
| `eo01–eo04` | `build_env_spec` argument string per config (flags, `smartscreen_checks`), portable-mode UDF path |
| `pp01–pp04` | profile path resolution, size-guard decision, clear-scope planner |
| `pa01–pa05` | `plan_apply(&PortalGeometry, commit) -> Vec<ApplyStep>`: Final = [RasterScale, Bounds, Offset, Transform, Clip, Commit]; Live = [Offset?, Transform, Clip, Commit] (no Chromium calls) |
| `tb01–tb02` | `TokenBag` removes every registered token exactly once, in reverse order |
| `nv01–nv08` | navigation policy: scheme allow-list, NewWindow ⇒ OpenExternal, permission matrix by mode |
| `rs01–rs04` | restore planner immediate/dormant, staggered 150 ms schedule, clamp to desktop |

---

## 7.4 M11-A — Interactive mode and the in-app picker (Entry A)

**Objective / verifiable effect:** right-click ▸ *Interactive mode* (or `Ctrl+Alt+I`) turns a pinned web widget into a usable mini-browser: click, scroll, **type Chinese**, copy/paste, with a cyan glow; `Esc` or clicking elsewhere returns to Pin mode instantly. Tray ▸ *Pin web region…* opens the picker from the clipboard URL and pins the chosen region in place.

**Deliverables (files):** `web_widget/{window_proc_interactive, input_forward, focus, chrome_render (glow), context_menu_web (Interactive item), web_picker_window, web_picker_render}.rs`; `pinlet-core` `widget/hit_test` wrapper `hit_test_web()` (new file `widget/hit_test_web.rs`, v1 `hit_test` untouched); `pinlet-ui/src/settings/pages/web.rs` + `SettingsChange::{ClearWebData, OpenWebRuntimePage}` (additive; enable/limits/restore mode/interactive-after-pick/glow colour/clear data/runtime status); tray menu item + hotkeys wired; ADR `0035-focus-switching`; spikes S3, S6, S8 reports.

**Acceptance checkpoints**
1. **Mode switching (all five exits):** Esc · click on another window/desktop · menu toggle · `Ctrl+Alt+I` · enabling click-through — each returns to Pin within 150 ms, restores `WS_EX_NOACTIVATE` (verify with `GetWindowLongPtr`), removes the glow, and (Esc/menu/hotkey only) returns foreground to the previously active app.
2. **IME (S3 gate):** with Microsoft Pinyin, type `你好，世界` into `chat.html`'s textarea and into an `<input>`: composition shows in-page, candidate window appears at the caret at 100/125/150 % and with a non-zero portal offset; Esc **during composition** does not exit the mode; Enter commits; Shift toggles IME mode.
3. **Copy/paste:** select text with the mouse, `Ctrl+C`, paste into Notepad; paste from Notepad into the page; the page's copy button (clipboard-write) works; clipboard-read is denied outside Interactive and prompts-allowed inside only if `web.allow_clipboard_read` (default off).
4. **No spurious exits:** opening the page's own context menu, a `<select>` popup, a file-dialog-less `<input type=file>` click, and the IME candidate window do **not** exit Interactive mode (`af01–af08` classification verified live).
5. **Pin-mode invariants preserved:** after exit, left-drag moves the widget, wheel changes opacity, mouse hover no longer reaches the page (`:hover` cleared by `SendMouseLeave`).
6. **Move/resize while interactive:** edges resize (k re-commits on release); **Alt+drag** moves; both keep the mode.
7. **One interactive widget at a time (t34):** entering B exits A.
8. **Focus rules:** foreground acquisition succeeds from context-menu, hotkey and tray entry (S8 table recorded); on `ForegroundDenied` the widget stays Pin and one toast appears.
9. **Entry A:** clipboard URL ⇒ picker opens ≤ 1.5 s cold / ≤ 0.5 s warm; select region ⇒ widget appears **pixel-aligned over the selection** (toggle-visibility flicker compare ≤ 1 px) on 100 %, 150 % and a monitor at negative x; no URL in clipboard ⇒ toast; second `Ctrl+Alt+P`/`Esc`/Cancel ⇒ cancel; **handoff (S6):** a half-typed chat prompt survives the pin (or, if S6 fails, `handoff=None` path reloads and is documented).
10. **Memory:** picker open/cancel × 20 ⇒ G-MEM-1…3 after each; interactive enter/exit × 200 ⇒ handle count and private bytes stable (±2 MB, ±10 handles).

**Memory-reclamation verification:** scenario `picker` (open picker → cancel → +15 s) and `cycle` (pin 2 → interact → close all) must pass G-MEM-1/2/3; closing the picker **while a widget exists** must *not* tear down the engine (lease count stays > 0 — assert via the `Warm` state in the debug log).

**Headless unit-test checklist**
| Tests | What |
|---|---|
| `t30–t49` | input-mode machine + reducer wrappers (§4.2) incl. `t36` IME-Esc, `t34` one-interactive, `t48/t49` exits on click-through/hide |
| `t50–t58`, `pk01–pk10`, `pg01–pg08` | Entry A rows and picker machine/geometry |
| `ht01–ht08` | `hit_test_web`: Pin ⇒ v1 results; Interactive body ⇒ `Client`; edges/corners unchanged; Alt held ⇒ `Caption`; tiny window still has body; Locked + Interactive; ClickThrough ⇒ `Passthrough` (mode forced Pin) |
| `af01–af08` | `classify_new_foreground(info) -> Keep\|Exit`: same-process browser pid ⇒ Keep; `Chrome_WidgetWin_*` ⇒ Keep; IME/TSF classes ⇒ Keep; foreign app ⇒ Exit after debounce; our own other Pinlet window ⇒ Exit; null/desktop ⇒ Exit; shell tray ⇒ Exit; debounce re-check returns to us ⇒ Keep |
| `fx01–fx05` | `plan_effects(&[InputEffect]) -> Vec<Win32Step>`: ordering guarantees (DropNoActivate before RequestForeground; RestoreNoActivate after BlurWeb; RestorePreviousForeground last and skipped for FocusLost) |
| `im01–im04` | IME composition tracker (start/end/cancel, Esc suppression window) |
| `if01–if06` | `input_forward` mapping: client→webview with offset, wheel screen→client conversion, MK_* flags → virtual keys, button capture, leave events, signed coordinates at negative positions |
| `sw01–sw06` | Settings ▸ Web page with `RecordingPainter` (toggles, clear-data button emits `ClearWebData`, runtime-missing state) |

---

## 7.5 M11-B — Browser companion (Entry B), cookie bridge and hardening

**Objective / verifiable effect:** in Chrome **and** Edge, the user presses the browser extension shortcut (`Ctrl+Q` by default in v2.1), drags a region on a live page, releases, and a detached Pinlet widget appears over the same screen pixels within ~1 s (warm) — still updating after the browser is closed. No network code was added to Pinlet.

**Deliverables (files):** `web_widget/ingress/{mod,pipe_server,client_verify,viewport_probe,nm_register}.rs`; `pinlet-app/src/native_host.rs` (+ `main.rs`/`cli.rs` early branch, `--unregister-native-host`); `extension/**`; full `web_widget/cookies.rs` (policies, per-site `All` consent bookkeeping on the Pinlet side is *not* needed — consent lives in the extension); settings: companion toggle + status + "Open extension folder" + policy dropdown; `installer/pinlet.iss` (copy `extension\`, optional "Install browser companion" task, uninstall runs `--unregister-native-host`); `docs/{privacy.md (update), testing-web.md, config-reference.md, README FAQ}`; `testdata/cookie_vectors.json`; CI `ext-lint`, `no-net-imports`; `docs/perf/<date>-web.json`; ADR `0032-native-messaging-relay`.

**Acceptance checkpoints**
1. **End-to-end (Chrome and Edge):** select a region of `dashboard.html` (served from 127.0.0.1) ⇒ widget placed within ≤ 2 px of the source pixels on the probe path (100 %, 125 %, 150 % OS scale; browser zoom 100/125/50 %; monitor at negative x); fallback heuristic path (probe disabled via `PINLET_DISABLE_PROBE=1`) within ≤ 12 px.
2. **Detached & live:** close the browser ⇒ the widget keeps updating; reopen the browser ⇒ no interaction between them.
3. **Cookies:** (a) `NonHttpOnly` default: a non-HttpOnly preference cookie arrives and is honoured, the HttpOnly session cookie is **not** sent (verified by the extension's request log + Pinlet's `rejected` count); (b) `All` requires a per-origin consent dialog and then transfers the HttpOnly cookie, widget shows the logged-in state; (c) cross-domain cookie in a forged request is rejected; (d) values never appear in `logs\` (grep test); (e) `login.html` session-cookie promotion still works across restarts (M10 criterion re-run with transferred cookies).
4. **Pipe security:** pipe exists **only** while the companion is enabled (`[System.IO.Directory]::GetFiles('\\.\pipe\') | sls PinletWebClip`); DACL = current user + SYSTEM (inspect with `GetSecurityInfo` helper script); a PowerShell client that is not `pinlet.exe` is disconnected and logged; second instance of the server fails (`FIRST_PIPE_INSTANCE`); remote clients rejected.
5. **Relay robustness:** Pinlet not running ⇒ relay launches it (`--no-splash`) and the clip succeeds ≤ 8 s; companion disabled ⇒ error text "Enable Browser companion…"; truncated/oversized frames ⇒ error, no crash, no hang (`nh*`, `ps*` + a scripted fuzz run of 10 000 random frames).
6. **Registration lifecycle:** enabling writes both HKCU keys + manifest with the correct escaped exe path; moving the exe and restarting rewrites them; disabling/uninstalling removes them.
7. **No-network guarantees:** `dumpbin /imports pinlet.exe` has no `ws2_32`/`winhttp`/`wininet`/`mswsock`; `cargo tree` has no networking crates; thread count unchanged when the companion is on (the pipe uses the UI loop).
8. **Budgets & soak (whole v2 Definition of Done §8.3):** `pinlet.exe` ≤ 5.0 MB (`--no-default-features` ≤ 3.5 MB), idle ≤ 15 MB (companion on and off), 8-hour soak with 3 web widgets (one chat, one ticker, one dashboard): Pinlet private bytes growth < 10 MB, handle count stable, tree growth < 150 MB, no `BrowserProcessExited` surprises; G-MEM gates re-run after the soak.

**Memory-reclamation verification:** scenario `companion-cycle`: enable/disable the companion ×10 (no leaked pipe/event handles: handle count ±3), 20 clips created through the extension then closed ⇒ G-MEM-1…3; scenario `soak` as above.

**Headless unit-test checklist**
| Tests | What |
|---|---|
| `f01–f10`, `pr01–pr16`, `c01–c25`, `pl01–pl08` | (already in M9; **re-run here against the real wire fixtures** captured from the extension: `testdata/wire/*.json`) |
| `nh01–nh08` | native host: `is_native_host_launch` on argv variants; read/write frames over `Cursor`; EOF ⇒ exit 0; synthesized error JSON golden; connect backoff schedule (NotFound launches once, Busy retries); no `unsafe` (compile-time grep test) |
| `nm01–nm05` | manifest JSON builder: backslash escaping of the exe path, `allowed_origins` composition (+dev IDs), deterministic output; registry key list for Chrome/Edge (pure) |
| `sd01–sd03` | SDDL string for a given SID string (`D:P(A;;GA;;;S-1-5-21-…)(A;;GA;;;SY)`), rejects empty SID |
| `cv01–cv04` | `same_image_path(a,b)`: case-insensitivity, `\\?\` prefix, 8.3 short names unaffected, different drive |
| `ps01–ps12` | `PipeFsm` (pure, injected events/clock): connect→verify→read→dispatch→reply→reset; verify reject; read stall 5 s; oversize; bad frame; reply timeout 15 s; rate-limit 1/s; second request while pending ⇒ busy; disable during request; re-listen after error; max instances 1 |
| `js01–js12` | `node --test extension/`: `geometry.js` rounding/clamp, `cookies.js` parity with `cookie_vectors.json` (same vectors as `c*`), `buildClipCreate` shape vs `testdata/wire` golden, policy defaults, consent bookkeeping, error mapping for `lastError` strings |
| `rl01–rl03` | viewport-probe parsing helpers (class-name match, rect math) as pure functions |

---

## 7.6 `scripts/measure-web.ps1` — memory-reclamation harness (normative)

```text
Parameters: -Exe <path> -Scenario idle|one|three|cycle|picker|companion-cycle|soak  -Pages http://127.0.0.1:8765 [-Cycles 20] [-Hours 8]
Sampling: every 1 s: Pinlet "Working Set - Private" (perf counter "\Process V2(pinlet:*)\Working Set - Private"), threads, handles,
          loaded modules (EmbeddedBrowserWebView.dll present?), process tree = all descendants of the Pinlet PID (Win32_Process.ParentProcessId closure),
          filtered to msedgewebview2.exe whose CommandLine contains "WebViewProfile"; tree private bytes = sum of descendants' private + Pinlet private.
Output: JSON { scenario, baseline{pws,threads,handles}, samples[], gates{G-MEM-1..6: pass/fail + values} }  — exit code 1 if any gate fails.
```

| Gate | Definition | Pass |
|---|---|---|
| **G-MEM-1** | descendants named `msedgewebview2.exe` bound to our profile, 10 s after the last widget/picker closed | **0** |
| **G-MEM-2** | Pinlet private WS 15 s after last close | **≤ 15 MB and ≤ pre-web baseline + 3 MB** |
| **G-MEM-3** | threads / handles 15 s after last close vs pre-web baseline | threads **=**, handles **≤ +10** |
| **G-MEM-4** | tree private bytes with 1 widget on each reference page | **≤ 300 MB** per widget (warn > 500 MB total) |
| **G-MEM-5** | re-open within the 3 s grace period | same browser-process PID (no respawn) |
| **G-MEM-6** | `cycle` × 20 | each cycle passes G-MEM-1…3; Pinlet private drift ≤ 3 MB |
| G-IDLE | no web activity, companion on/off | private ≤ 15 MB, threads ≤ 4 |

## 7.7 Reference test pages (`docs/test-pages/`, served by `scripts/serve-test-pages.ps1` on `127.0.0.1:8765`, dev-only)

| Page | Purpose |
|---|---|
| `ticker.html` | clock + counter updating every 100 ms + simulated price chart on canvas (K-line stand-in); proves live refresh after source closes |
| `breakpoint.html` | prints `innerWidth/innerHeight/devicePixelRatio`, `resize`-event count, and a layout label driven by `@media (min-width: 768px)` and `(min-width: 1200px)`; has a classic scrollbar |
| `chat.html` | message list in a nested scroller + `<textarea>`/`<input>`; echo bot; copy button using `navigator.clipboard.writeText`; focus ring; IME test line |
| `dashboard.html` | `100vh` grid, `position:fixed` header and toast, sticky column, nested scrollers; for clipping/overlay-interference checks |
| `login.html` | sets a persistent cookie (`Max-Age`) and a session cookie, plus an HttpOnly session cookie via a tiny local server route; shows what the page sees |
| `static.html` | memory baseline (almost empty page) |

## 7.8 Acceptance test matrix (requirement → evidence)

| ID | Requirement (brief) | Scenario | Method | Pass criterion | Step |
|---|---|---|---|---|---|
| A1 | Independent of browser | Pin `ticker.html`, close source browser | manual + log | keeps updating ≥ 10 min | M10 |
| A2 | Not occluded / no bleed-through | Maximise/overlap windows, v1 mirror over widget | manual + pixel check | widget topmost; no recursion; no neighbour pixels | M10 |
| A3 | Layout stable on resize | `breakpoint.html` at 0.5×/1×/2× | automated (page posts to log via `console` hook) | `innerWidth` constant, 0 resize events, dpr = k | M10 |
| A4 | Local-region fidelity | `dashboard.html` region incl. fixed header | pixel diff vs browser screenshot | ≤ 2 % pixels differ (anti-aliasing tolerance) | M10/M11-B |
| A5 | Scrollbar parity | `breakpoint.html` with/without scrollbar | pixel diff | layout identical; no visible bar | M10 |
| A6 | Login shared across widgets/restarts | `login.html` | manual | logged in after restart; second widget also logged in | M10 |
| B1 | Pin mode semantics | v1 M4 matrix on web widget | manual + scripts | all v1 checks pass | M10 |
| B2 | Interactive: click/scroll/type | `chat.html` | manual | messages sent/received; nested scroller works | M11-A |
| B3 | Chinese IME | Pinyin in `chat.html` | manual | candidates at caret; Esc-in-composition safe | M11-A |
| B4 | Copy content | select + Ctrl+C → Notepad; paste back | manual | exact text | M11-A |
| B5 | Exit paths | Esc / click-out / menu / hotkey / click-through | manual + log | ≤ 150 ms; style restored | M11-A |
| B6 | No focus theft in Pin mode | type in Notepad while dragging widget | manual | Notepad keeps focus | M10/M11-A |
| B7 | Glow | enter/exit | visual | cyan border on/off | M11-A |
| B8 | Entry A | clipboard URL → picker → pin | manual | pixel-aligned (≤ 1 px) | M11-A |
| B9 | Entry B | extension on Chrome/Edge → widget | manual | aligned ≤ 2 px (probe), ≤ 12 px (heuristic) | M11-B |
| C1 | Idle baseline | no web, companion off/on | `measure-web.ps1 idle` | ≤ 15 MB; threads ≤ 4 | M9/M10/M11-B |
| C2 | Web memory envelope | 1/3 widgets | `one`/`three` | tree 100–300 MB per widget; Pinlet ≤ 60 MB | M10 |
| C3 | Full reclamation | close all | `cycle` | G-MEM-1…3 | M10/M11-A/M11-B |
| C4 | Lazy start | boot with no web widgets | log + counters | no `EmbeddedBrowserWebView.dll` loaded; no `msedgewebview2.exe` | M10 |
| C5 | Soak | 8 h, 3 widgets | `soak` | growth bounds of §7.5-8 | M11-B |
| D1 | v1 untouched | v1 test suites | CI | `t01–t29` pass; `--no-default-features` ≤ 3.5 MB | all |
| D2 | Core purity | `cargo tree`, grep | CI | no OS/webview symbols in core | all |
| D3 | File size | script | CI | all `.rs` ≤ 600, JS ≤ 400 | all |
| D4 | No network imports | `dumpbin` | CI | none of ws2_32/winhttp/wininet/mswsock | M10/M11-B |
| D5 | State compat | v1 fixtures | CI | migrate + round-trip; `.v1.bak` created once | M9 |
| D6 | Pipe/NM security | §5.2.8 tests | script | all controls verified | M11-B |

---

# Chapter 8 — Spikes, Risks, Definition of Done

## 8.1 Spike register (each has a pass criterion **and** a pre-decided fallback)

| ID | Question | Pass criterion | Fallback | Step |
|---|---|---|---|---|
| **S0** | Does `webview2-com` (static loader) keep the import table free of networking DLLs and use a single `windows` version? | `dumpbin /imports` clean; `cargo tree -d` has no duplicate `windows`; exe ≤ 5.0 MB | align versions; else vendor-pin an older `webview2-com`; if networking imports are unavoidable, drop `no-net-imports` for the *web* build only **and amend v1 §8.3-6 explicitly** | M10 |
| S1 | Is the UI thread STA and does async env/controller creation work without nested loops? | first paint ≤ 2 s cold | switch `ComScope` to STA for the UI thread | M10 |
| **S2** | Is `RasterizationScale` honoured in visual hosting and does it keep layout viewport = V at `Bounds = ceil(V·k)`? | `breakpoint.html` shows `innerWidth == V` and `devicePixelRatio == k` at k ∈ {0.5, 1, 1.25, 2} | ZoomFactor formula (§3.7 fallback) | M10 |
| S3 | Chinese IME in composition-hosted WebView2 inside our `NOREDIRECTIONBITMAP` window (incl. candidate position with portal offset) | §4.5 checklist 1–4 | offset via `Bounds` origin (4) then `HostingMode::Windowed` (5) | M11-A |
| S4 | Which browser flags help (`--hide-scrollbars`, backgrounding flags) and which change layout? | `ticker.html` full-rate while covered; layout unchanged | drop the offending flag | M10 |
| S5 | One-frame stretch/flash on Final commit | ≤ 1 frame, not visible in 60 fps recording | two-phase swap (hold old transform until bounds applied + 1 vsync) | M10 |
| S6 | `put_ParentWindow` + `put_RootVisualTarget` reparenting of a live controller | page state survives | `handoff = None` (reload) | M11-A |
| S7 | `CssTransform` strategy: CDP `Emulation.setDeviceMetricsOverride` on a porthole-sized controller yields identical layout | pixel diff vs `VisualOffset` ≤ 1 % | **do not ship** `CssTransform` (setting ignored, enum value kept for schema stability) | M11-B (optional) |
| S8 | `SetForegroundWindow` success from menu / hotkey / tray | ≥ 99 % over 100 trials each | `AttachThreadInput` path (already in §4.3), then `ForegroundDenied` UX | M11-A |
| **S9** | After teardown: `BrowserProcessExited` latency and residual private memory from `EmbeddedBrowserWebView.dll` | G-MEM-1 ≤ 10 s, G-MEM-2 ≤ 15 MB | **D30** out-of-process engine host | M10 |
| S10 | `WDA_EXCLUDEFROMCAPTURE` on a composition-hosted web widget: visible on screen, excluded from v1 mirrors | on-screen normal; mirror shows what is beneath | per-widget affinity opt-out (`web.exclude_from_capture`) | M10 |

## 8.2 Risk register (v2 additions)

| Risk | L | I | Pre-decided mitigation |
|---|---|---|---|
| WebView2 runtime missing on some Win10 | M | M | Detect + toast + doc link; v1 features unaffected (§2.1) |
| `EmbeddedBrowserWebView.dll` residue breaks the 15 MB claim | M | H | Gate G-MEM-2 ⇒ D30 (child-process engine host) |
| IME misbehaves in visual hosting | M | H | S3 ladder (bounds-origin trick ⇒ windowed hosting for Interactive) |
| Session cookies lost on teardown | H | H | §2.6 checkpoint (allow-listed hosts, TTL) + periodic checkpoint |
| Cookie/credential leakage via logs or pipe | L | H | Redacting `Debug`, host-only URL logging, user-only DACL, client image check, policy default |
| Sites detect "embedded browser" / block login in WebView2 | M | M | Desktop Edge UA retained; document; OAuth in widget uses the shared profile |
| Page memory growth over days (SPA leaks) | M | M | `reload_every_s` per clip; `memory_warn` toast; `max_widgets` |
| Pinned page is heavy (video/WebGL) | M | M | Tree budget warn; `suspend_hidden_after_s`; user may set clip fps limit later (non-goal) |
| Pipe/NM complexity breaks across Chrome updates | L | M | Stable NM contract; protocol versioned (`v`); `hello` handshake |
| `windows`/`webview2-com` version coupling | M | M | A4 pin policy; dedicated upgrade PRs |
| Oversized "god" files or broad unintended edits to v1 code | H | M | §1.5 mechanics: new file per responsibility, ≤ 25-line v1 hooks, CI gates |
| Foreground restrictions block Interactive entry | M | M | S8 ladder + clear toast; Pin mode never affected |
| Extension ID drift breaks `allowed_origins` | L | M | `key` in manifest; `xtask ext-id`; `web.companion.extension_ids` for dev IDs |

## 8.3 Definition of Done — v2.0

1. M9, M10, M11-A, M11-B acceptance lists pass on a clean **Windows 11 24H2** VM and a **Windows 10 22H2** VM that has the WebView2 runtime (plus the *runtime-missing* case on one VM).
2. All 6 gates **G-MEM-1…6** and **G-IDLE** green; numbers committed to `docs/perf/<date>-web.json`.
3. v1 regression: `t01–t29` unchanged and green; `--no-default-features` binary ≤ 3.5 MB and behaves as v1.
4. CI green: `fmt`, `clippy -D warnings`, `test --workspace`, `core-purity`, `v1-regression`, `no-net-imports`, `ext-lint`, `check-file-size` (all `.rs` ≤ 600, JS ≤ 400), `cargo deny`, `cargo audit`.
5. DPI matrix of v1 §4.1.5 (a–h) re-run for web widgets and the picker; results in `docs/testing-web.md`.
6. Docs updated: `README` (web widgets, companion, FAQ incl. "why does Pinlet need WebView2 now"), `docs/privacy.md` (Pinlet code still has no network API; page loads are performed by the WebView2 runtime at the user's explicit request; cookies stay in the local profile; companion is opt-in), `docs/config-reference.md`, `docs/porting-guide.md` (web HAL traits + capabilities), CHANGELOG `2.0.0`.
7. Tag `v2.0.0` produces installer (with `extension\`), portable ZIP (with `extension\`), checksums.

## 8.4 After v2.0 (informational)

Per-clip profiles/containers · iframe-only clips · pinned audio controls · extension store publication · UI Automation provider for widgets · macOS (WKWebView) / Linux (WebKitGTK) web engines behind the same `WebWidgetEngine` trait.

