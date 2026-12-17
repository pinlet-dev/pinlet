use std::time::{SystemTime, UNIX_EPOCH};

use pinlet_core::{
    geometry::{MonitorId, ScreenRect, VirtualDesktop},
    widget::{LiveSource, Opacity, WidgetMode},
};
use tracing_appender::rolling::{RollingFileAppender, Rotation};

use super::*;

#[test]
fn the_latest_value_restarts_the_500_ms_debounce() {
    let start = Instant::now();
    let mut pending = Pending(None);
    pending.schedule("initial", start);
    assert_eq!(pending.deadline(), Some(start + Duration::from_millis(500)));
    pending.schedule("changed", start + Duration::from_millis(200));
    assert_eq!(
        pending.take_ready(Some(start + Duration::from_millis(699))),
        None
    );
    assert_eq!(
        pending.take_ready(Some(start + Duration::from_millis(700))),
        Some("changed")
    );
    assert_eq!(pending.deadline(), None);
}

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "pinlet-persist-test-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn paths(&self) -> PlatformPaths {
        PlatformPaths {
            config_dir: self.0.clone(),
            cache_dir: self.0.join("cache"),
            log_dir: self.0.join("logs"),
            default_save_dir: self.0.join("Pictures"),
            default_recording_dir: self.0.join("Videos"),
            exe_path: self.0.join("pinlet.exe"),
            web_profile_dir: self.0.join("WebViewProfile"),
            native_host_dir: self.0.join("nm"),
        }
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Wake;

impl UiWaker for Wake {
    fn wake(&self) {}
}

#[test]
fn immediate_config_save_supersedes_pending_debounce() {
    let dir = TestDir::new();
    let paths = dir.paths();
    let config_path = paths.config_dir.join("config.toml");
    let store = ConfigStore::new(config_path.clone());
    let appender = RollingFileAppender::new(Rotation::NEVER, &paths.log_dir, "test.log");
    let io = Arc::new(ExportWorker::new(appender, Duration::from_millis(20)));
    let mut persistence = Persistence::new(Some(store), &paths, Arc::new(Wake));

    persistence.schedule_config(Box::new(AppConfig::default()));
    persistence.queue_config_save(&io, None);
    persistence.schedule_config(Box::new(AppConfig::default()));
    let mut latest = AppConfig::default();
    latest.general.exclude_from_capture = false;
    persistence.save_config_now(&io, Box::new(latest.clone()));
    assert!(persistence.pending_config.deadline().is_none());

    io.wait_for_writes();
    assert_eq!(ConfigStore::new(config_path).load().unwrap().0, latest);
}

#[test]
fn queued_snapshots_are_published_before_the_state_index_and_never_replace_old_pixels() {
    let dir = TestDir::new();
    let paths = dir.paths();
    let appender = RollingFileAppender::new(Rotation::NEVER, &paths.log_dir, "test.log");
    let io = Arc::new(ExportWorker::new(appender, Duration::from_millis(20)));
    let mut persistence = Persistence::new(None, &paths, Arc::new(Wake));
    let state_path = paths.config_dir.join("state.json");
    let first = paths
        .cache_dir
        .join(SnapshotCacheIndex::path_for(WidgetId(12)));
    let second = paths
        .cache_dir
        .join(SnapshotCacheIndex::path_for(WidgetId(13)));
    fs::create_dir_all(first.parent().unwrap()).unwrap();
    fs::write(&first, b"older snapshot").unwrap();
    fs::write(&state_path, b"earlier session").unwrap();
    assert_eq!(
        persistence
            .read_startup(&io, false)
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .id_seed,
        Some(WidgetId(12))
    );
    persistence.schedule_widgets(Vec::new());
    persistence.queue_saves(&io, None);
    io.wait_for_writes();
    assert_eq!(fs::read(&state_path).unwrap(), b"earlier session");

    let native_frame = ScreenRect::new(-85, 20, 8, 8);
    let image = Arc::new(CpuImage::new_zeroed(native_frame.size()));
    let mut widget = WidgetState::from_selection(
        WidgetId(13),
        native_frame,
        WidgetMode::Snapshot,
        &Default::default(),
        17,
    );
    widget.opacity = Opacity::new(0.6);

    persistence.cache_snapshot(&io, WidgetId(12), Arc::clone(&image), Publish::New);
    persistence.cache_snapshot(&io, widget.id, Arc::clone(&image), Publish::New);
    persistence.schedule_widgets(vec![widget.clone()]);
    persistence.queue_saves(&io, None);
    io.wait_for_writes();
    let mut expected = PersistedState {
        widgets: vec![PersistedWidget::from(&widget)],
        ..Default::default()
    };
    expected.snapshots.insert(widget.id);
    assert_eq!(
        fs::read(&state_path).unwrap().trim_ascii_end(),
        expected.encode_json().unwrap()
    );
    assert_eq!(fs::read(&first).unwrap(), b"older snapshot");
    assert_eq!(fs::read(&second).unwrap(), encode_png(&image).unwrap());
    assert_eq!(persistence.failures.try_iter().count(), 1);

    persistence.schedule_widgets(Vec::new());
    persistence.queue_saves(&io, None);
    io.shutdown(Duration::from_secs(1));
    assert_eq!(
        fs::read(&state_path).unwrap().trim_ascii_end(),
        PersistedState::default().encode_json().unwrap()
    );
    assert!(second.exists());
}

#[test]
fn startup_restores_valid_unindexed_snapshots_and_skips_missing_and_truncated_pngs() {
    let dir = TestDir::new();
    let paths = dir.paths();
    let appender = RollingFileAppender::new(Rotation::NEVER, &paths.log_dir, "test.log");
    let io = Arc::new(ExportWorker::new(appender, Duration::from_millis(20)));
    let mut persistence = Persistence::new(None, &paths, Arc::new(Wake));
    let frame = ScreenRect::new(-80, 20, 8, 8);
    let image = CpuImage {
        size: frame.size(),
        stride: 32,
        data: [11, 66, 133, 255].repeat(64),
    };
    let png = encode_png(&image).unwrap();
    let state_path = paths.config_dir.join("state.json");
    let mut state = PersistedState::default();
    for id in [10, 11, 12, 15] {
        let mode = if id == 15 {
            WidgetMode::Live(LiveSource::ScreenRegion {
                monitor: MonitorId(2),
                rect: frame,
            })
        } else {
            WidgetMode::Snapshot
        };
        let widget =
            WidgetState::from_selection(WidgetId(id), frame, mode, &Default::default(), 17);
        state.widgets.push(PersistedWidget::from(&widget));
    }
    for (id, bytes) in [(10, png.as_slice()), (12, &png[..png.len() - 12])] {
        let path = paths
            .cache_dir
            .join(SnapshotCacheIndex::path_for(WidgetId(id)));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    fs::write(&state_path, state.encode_json().unwrap()).unwrap();
    let off = persistence
        .read_startup(&io, false)
        .recv_timeout(Duration::from_secs(2))
        .unwrap();
    assert_eq!(off.id_seed, Some(WidgetId(12)));
    assert!(persistence
        .prepare_startup(off, &VirtualDesktop::default())
        .is_empty());

    let loaded = persistence
        .read_startup(&io, true)
        .recv_timeout(Duration::from_secs(2))
        .unwrap();
    assert_eq!(loaded.id_seed, Some(WidgetId(15)));
    let widgets = persistence.prepare_startup(loaded, &VirtualDesktop::default());
    assert_eq!(
        widgets.iter().map(|w| w.id).collect::<Vec<_>>(),
        [WidgetId(10), WidgetId(15)]
    );
    assert_eq!(
        persistence.take_initial_image(WidgetId(10)).unwrap().data,
        image.data
    );
    assert!(persistence.take_initial_image(WidgetId(15)).is_none());
    assert_eq!(
        persistence
            .widgets
            .load_snapshot(WidgetId(10))
            .unwrap()
            .unwrap()
            .data,
        image.data
    );

    persistence.widget_restored();
    persistence.schedule_widgets(Vec::new());
    persistence.queue_saves(&io, None);
    io.shutdown(Duration::from_secs(1));
    assert_eq!(
        fs::read(&state_path).unwrap().trim_ascii_end(),
        PersistedState::default().encode_json().unwrap()
    );
}

#[test]
fn a_newer_state_file_is_preserved_when_restore_is_enabled() {
    let dir = TestDir::new();
    let paths = dir.paths();
    let appender = RollingFileAppender::new(Rotation::NEVER, &paths.log_dir, "test.log");
    let io = Arc::new(ExportWorker::new(appender, Duration::from_millis(20)));
    let mut persistence = Persistence::new(None, &paths, Arc::new(Wake));
    let state_path = paths.config_dir.join("state.json");
    let newer = br#"{"schema_version":9,"future":[7]}"#;
    fs::write(&state_path, newer).unwrap();
    let loaded = persistence
        .read_startup(&io, true)
        .recv_timeout(Duration::from_secs(2))
        .unwrap();
    assert!(loaded.notice.is_some());
    assert!(persistence
        .prepare_startup(loaded, &VirtualDesktop::default())
        .is_empty());
    persistence.schedule_widgets(vec![WidgetState::from_selection(
        WidgetId(1),
        ScreenRect::new(0, 0, 8, 8),
        WidgetMode::Snapshot,
        &Default::default(),
        0,
    )]);
    persistence.queue_saves(&io, None);
    io.shutdown(Duration::from_secs(1));
    let moved = fs::read_dir(&paths.config_dir)
        .unwrap()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("state.json.future-9-")
        })
        .unwrap();
    assert_eq!(fs::read(moved.path()).unwrap(), newer);
    let (state, _) = PersistedState::decode_json(&fs::read(state_path).unwrap()).unwrap();
    assert_eq!(state.widgets[0].id, WidgetId(1));
}

#[test]
fn m07_backup_is_published_before_replacement_and_retained() {
    let dir = TestDir::new();
    let paths = dir.paths();
    let persistence = Persistence::new(None, &paths, Arc::new(Wake));
    let state_path = paths.config_dir.join("state.json");
    let backup_path = paths.config_dir.join("state.json.v1.bak");
    let original = include_bytes!("../../../../testdata/state_v1_empty.json");
    fs::write(&state_path, original).unwrap();

    fs::create_dir(&backup_path).unwrap();
    assert!(persistence.widgets.save(&[]).is_err());
    assert_eq!(fs::read(&state_path).unwrap(), original);
    fs::remove_dir(&backup_path).unwrap();

    persistence.widgets.save(&[]).unwrap();
    assert_eq!(fs::read(&backup_path).unwrap(), original);
    let (state, _) = PersistedState::decode_json(&fs::read(&state_path).unwrap()).unwrap();
    assert_eq!(state.schema_version, 2);

    fs::write(&state_path, b"{\"schema_version\":1,\"widgets\":[]}").unwrap();
    persistence.widgets.save(&[]).unwrap();
    assert_eq!(fs::read(backup_path).unwrap(), original);
}
