use std::{
    collections::HashMap,
    fs, io,
    io::BufReader,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

use pinlet_core::{
    config::{AppConfig, ConfigStore},
    export::{encode_png, encode_png::decode_snapshot_png},
    geometry::PhysSize,
    i18n::{NoticeText, ResolvedLanguage},
    image::CpuImage,
    widget::{
        persist::{PersistedState, PersistedWidget, SnapshotCacheIndex},
        WidgetId, WidgetState,
    },
};
use pinlet_platform::{Platform, PlatformPaths, ToastKind, UiWaker};
use pinlet_platform_windows::{overlay::WindowsOverlay, system::locale};

use crate::export_worker::{write_atomic, ExportWorker, Publish};

mod migration;
mod restore;

pub(crate) use restore::StartupWidgets;

const SAVE_DELAY: Duration = Duration::from_millis(500);

struct Pending<T>(Option<(Instant, T)>);

impl<T> Pending<T> {
    fn schedule(&mut self, value: T, now: Instant) {
        self.0 = Some((now + SAVE_DELAY, value));
    }

    fn deadline(&self) -> Option<Instant> {
        self.0.as_ref().map(|(deadline, _)| *deadline)
    }

    fn take_ready(&mut self, now: Option<Instant>) -> Option<T> {
        if now.is_some_and(|now| self.deadline().is_some_and(|deadline| now < deadline)) {
            return None;
        }
        self.0.take().map(|(_, value)| value)
    }
}

struct WidgetStore {
    state_path: PathBuf,
    cache_dir: PathBuf,
    snapshots: Mutex<HashMap<WidgetId, PhysSize>>,
    initial_images: Mutex<HashMap<WidgetId, CpuImage>>,
}

impl WidgetStore {
    fn next_id_seed(&self) -> io::Result<WidgetId> {
        let entries = match fs::read_dir(self.cache_dir.join("snapshots")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(WidgetId::EXHAUSTED);
            }
            Err(error) => return Err(error),
        };
        let mut greatest = WidgetId::EXHAUSTED;
        for entry in entries {
            if let Some(id) = snapshot_id(&entry?.file_name().to_string_lossy()) {
                greatest = greatest.max(id);
            }
        }
        Ok(greatest)
    }

    fn save_snapshot(&self, id: WidgetId, image: &CpuImage, mode: Publish) -> Result<(), String> {
        let path = self.cache_dir.join(SnapshotCacheIndex::path_for(id));
        let png = encode_png(image).map_err(|error| format!("{id}: {error}"))?;
        write_atomic(&path, &png, mode).map_err(|error| format!("{}: {error}", path.display()))?;
        self.remember_snapshot(id, image.size);
        Ok(())
    }

    fn remember_snapshot(&self, id: WidgetId, size: PhysSize) {
        self.snapshots
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(id, size);
    }

    fn load_snapshot(&self, id: WidgetId) -> Result<Option<CpuImage>, String> {
        let Some(size) = self
            .snapshots
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&id)
            .copied()
        else {
            return Ok(None);
        };
        self.read_snapshot_file(id, size).map(Some)
    }

    fn read_snapshot_file(&self, id: WidgetId, size: PhysSize) -> Result<CpuImage, String> {
        let path = self.cache_dir.join(SnapshotCacheIndex::path_for(id));
        let file = fs::File::open(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        decode_snapshot_png(BufReader::new(file), size)
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    fn save(&self, widgets: &[WidgetState]) -> Result<(), String> {
        let mut state = PersistedState {
            widgets: widgets.iter().map(PersistedWidget::from).collect(),
            web: self.prepare_state_write()?,
            ..PersistedState::default()
        };
        {
            let cached = self
                .snapshots
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            for widget in widgets {
                if widget.web_clip().is_none() && cached.contains_key(&widget.id) {
                    state.snapshots.insert(widget.id);
                }
            }
        }
        let mut json = state.encode_json().map_err(|error| error.to_string())?;
        json.push(b'\n');
        write_atomic(&self.state_path, &json, Publish::Replace)
            .map_err(|error| format!("{}: {error}", self.state_path.display()))
    }
}

fn snapshot_id(name: &str) -> Option<WidgetId> {
    let (stem, extension) = name.rsplit_once('.')?;
    if !extension.eq_ignore_ascii_case("png") {
        return None;
    }
    let digits = stem
        .strip_prefix("w-")
        .or_else(|| stem.strip_prefix("W-"))?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().map(WidgetId)
}

type SaveFailure = (NoticeText, String);
type PendingImage = Arc<Mutex<Option<Result<Option<CpuImage>, String>>>>;

pub(crate) struct Persistence {
    config: Option<Arc<ConfigStore>>,
    widgets: Arc<WidgetStore>,
    waker: Arc<dyn UiWaker>,
    failures: mpsc::Receiver<SaveFailure>,
    failure_sink: mpsc::Sender<SaveFailure>,
    pending_config: Pending<Box<AppConfig>>,
    pending_widgets: Pending<Vec<WidgetState>>,
    restoring: Vec<(WidgetId, PendingImage)>,
    session_has_widgets: bool,
    preserve_state_file: bool,
}

impl Persistence {
    pub(crate) fn new(
        config: Option<ConfigStore>,
        paths: &PlatformPaths,
        waker: Arc<dyn UiWaker>,
    ) -> Self {
        let (failure_sink, failures) = mpsc::channel();
        Self {
            config: config.map(Arc::new),
            widgets: Arc::new(WidgetStore {
                state_path: paths.config_dir.join("state.json"),
                cache_dir: paths.cache_dir.clone(),
                snapshots: Mutex::default(),
                initial_images: Mutex::default(),
            }),
            waker,
            failures,
            failure_sink,
            pending_config: Pending(None),
            pending_widgets: Pending(None),
            restoring: Vec::new(),
            session_has_widgets: false,
            preserve_state_file: false,
        }
    }

    pub(crate) fn schedule_config(&mut self, config: Box<AppConfig>) {
        if self.config.is_some() {
            self.pending_config.schedule(config, Instant::now());
        }
    }

    pub(crate) fn save_config_now(&mut self, io: &Arc<ExportWorker>, config: Box<AppConfig>) {
        // The new snapshot supersedes a pending edit and follows any writes already queued.
        self.schedule_config(config);
        self.queue_config_save(io, None);
    }

    pub(crate) fn schedule_widgets(&mut self, widgets: Vec<WidgetState>) {
        self.session_has_widgets |= !widgets.is_empty();
        if self.session_has_widgets && !self.preserve_state_file {
            self.pending_widgets.schedule(widgets, Instant::now());
        }
    }

    pub(crate) fn take_initial_image(&mut self, id: WidgetId) -> Option<CpuImage> {
        self.widgets
            .initial_images
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&id)
    }

    pub(crate) fn widget_restored(&mut self) {
        // Closing the last restored widget must persist an empty session.
        self.session_has_widgets = true;
    }

    pub(crate) fn cache_snapshot(
        &self,
        io: &Arc<ExportWorker>,
        id: WidgetId,
        image: Arc<CpuImage>,
        mode: Publish,
    ) {
        let store = Arc::clone(&self.widgets);
        self.submit(io, NoticeText::SnapshotCacheFailed, move || {
            store.save_snapshot(id, &image, mode)
        });
    }

    pub(crate) fn restore_cached_frames(
        &mut self,
        io: &Arc<ExportWorker>,
        widgets: impl IntoIterator<Item = WidgetId>,
    ) {
        self.restoring.clear();
        for id in widgets {
            let ready = PendingImage::default();
            let output = Arc::clone(&ready);
            let store = Arc::clone(&self.widgets);
            let waker = Arc::clone(&self.waker);
            let job = io.submit(move || {
                let result = store.load_snapshot(id);
                *output.lock().unwrap_or_else(|error| error.into_inner()) = Some(result);
                waker.wake();
            });
            match job {
                Ok(()) => self.restoring.push((id, ready)),
                Err(error) => tracing::warn!(%id, %error, "Could not queue snapshot recovery"),
            }
        }
    }

    pub(crate) fn apply_cached_frames(&mut self, overlay: &WindowsOverlay) {
        self.restoring.retain(|(id, ready)| {
            let result = ready
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
            let Some(result) = result else {
                return true;
            };
            if let Err(error) = result.and_then(|image| {
                if let Some(image) = image {
                    overlay
                        .restore_cached_frame(*id, &image)
                        .map_err(|error| error.to_string())?;
                }
                Ok(())
            }) {
                tracing::warn!(%id, %error, "Could not restore cached widget pixels");
            }
            false
        });
    }

    pub(crate) fn tick(
        &mut self,
        io: &Arc<ExportWorker>,
        platform: &mut Platform,
    ) -> Option<Instant> {
        self.queue_saves(io, Some(Instant::now()));
        self.report_failures(platform);
        self.pending_config
            .deadline()
            .into_iter()
            .chain(self.pending_widgets.deadline())
            .min()
    }

    pub(crate) fn flush(&mut self, io: &Arc<ExportWorker>, platform: &mut Platform) {
        self.queue_saves(io, None);
        io.wait_for_writes();
        self.report_failures(platform);
    }

    fn queue_config_save(&mut self, io: &Arc<ExportWorker>, now: Option<Instant>) {
        if let (Some(store), Some(config)) = (&self.config, self.pending_config.take_ready(now)) {
            let store = Arc::clone(store);
            self.submit(io, NoticeText::ConfigSaveFailed, move || {
                store.save(&config).map_err(|error| error.to_string())
            });
        }
    }

    fn queue_saves(&mut self, io: &Arc<ExportWorker>, now: Option<Instant>) {
        self.queue_config_save(io, now);
        if let Some(widgets) = self.pending_widgets.take_ready(now) {
            let store = Arc::clone(&self.widgets);
            self.submit(io, NoticeText::WidgetSaveFailed, move || {
                store.save(&widgets)
            });
        }
    }

    fn submit(
        &self,
        io: &Arc<ExportWorker>,
        notice: NoticeText,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        let failures = self.failure_sink.clone();
        let waker = Arc::clone(&self.waker);
        if let Err(error) = io.submit(move || {
            if let Err(error) = work() {
                let _ = failures.send((notice, error));
                waker.wake();
            }
        }) {
            let _ = self.failure_sink.send((notice, error.to_string()));
        }
    }

    fn report_failures(&self, platform: &mut Platform) {
        for (notice, error) in self.failures.try_iter() {
            tracing::warn!(%error, "{}", notice.text(ResolvedLanguage::EnUs.strings()));
            platform
                .tray
                .toast(ToastKind::Warn, notice.text(locale::strings()));
        }
    }
}

#[cfg(test)]
mod tests;
