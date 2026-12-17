use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::{self, Write},
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use pinlet_core::{
    config::ImageFormat,
    controller::{ExportOutcome, ExportTarget},
    export::{encode_jpeg, encode_png, file_name_from_unix_seconds},
    image::CpuImage,
};
use pinlet_platform::{AppEvent, EventSink, PlatformPaths};
use pinlet_platform_windows::paths::rename_new_file;
use tracing_appender::rolling::RollingFileAppender;
use tracing_subscriber::fmt::MakeWriter;

const LOG_QUEUE_LIMIT: usize = 256;
pub(crate) const WORKER_NAME: &str = "pinlet-io";
const EXPORT_IDLE_TIMEOUT: Duration = Duration::from_secs(10);
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

enum Work {
    Log(Vec<u8>),
    Job(Box<dyn FnOnce() + Send>),
    Export {
        request_id: u64,
        target: ExportTarget,
        image: Arc<CpuImage>,
        default_dir: PathBuf,
        sink: Arc<dyn EventSink>,
    },
}

#[derive(Default)]
struct Queue {
    pending: VecDeque<Work>,
    log_count: usize,
    writes_pending: usize,
    running: bool,
    closing: bool,
}

/// The lazy IO thread shared by exports, configuration saves and routine logging.
pub struct ExportWorker {
    appender: RollingFileAppender,
    queue: Mutex<Queue>,
    ready: Condvar,
    idle_timeout: Duration,
}

impl ExportWorker {
    pub(crate) fn new(appender: RollingFileAppender, idle_timeout: Duration) -> Self {
        Self {
            appender,
            queue: Mutex::default(),
            ready: Condvar::new(),
            idle_timeout,
        }
    }

    /// Queues a file request with the resolved source pixels supplied by the UI.
    /// The sink delivers its completion and wakes the platform loop.
    pub fn submit_export(
        self: &Arc<Self>,
        request_id: u64,
        target: ExportTarget,
        image: impl Into<Arc<CpuImage>>,
        paths: &PlatformPaths,
        sink: Arc<dyn EventSink>,
    ) -> io::Result<()> {
        self.enqueue(Work::Export {
            request_id,
            target,
            image: image.into(),
            default_dir: paths.default_save_dir.clone(),
            sink,
        })
    }

    pub(crate) fn submit(self: &Arc<Self>, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        self.enqueue(Work::Job(Box::new(work)))
    }

    pub(crate) fn log(self: &Arc<Self>, record: Vec<u8>) -> io::Result<()> {
        self.enqueue(Work::Log(record))
    }

    fn lock_queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn enqueue(self: &Arc<Self>, work: Work) -> io::Result<()> {
        let mut queue = self.lock_queue();
        if queue.closing {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Pinlet IO worker is closed",
            ));
        }
        let is_log = matches!(work, Work::Log(_));
        if is_log && queue.log_count == LOG_QUEUE_LIMIT {
            return Ok(());
        }
        if !queue.running {
            let worker = Arc::clone(self);
            drop(
                thread::Builder::new()
                    .name(WORKER_NAME.to_owned())
                    .spawn(move || worker.run())?,
            );
            queue.running = true;
        }
        if is_log {
            queue.log_count += 1;
        }
        if !is_log {
            queue.writes_pending += 1;
        }
        queue.pending.push_back(work);
        self.ready.notify_one();
        Ok(())
    }

    fn run(&self) {
        let mut idle_timeout = self.idle_timeout;
        let mut queue = self.lock_queue();
        loop {
            // Idle shutdown and starting a replacement worker both use this lock.
            let (updated, _) = self
                .ready
                .wait_timeout_while(queue, idle_timeout, |queue| {
                    queue.pending.is_empty() && !queue.closing
                })
                .unwrap_or_else(|error| error.into_inner());
            queue = updated;
            let Some(work) = queue.pending.pop_front() else {
                queue.running = false;
                self.ready.notify_all();
                return;
            };
            let is_log = matches!(work, Work::Log(_));
            if is_log {
                queue.log_count -= 1;
            }
            let is_export = matches!(work, Work::Export { .. });
            drop(queue);

            // The panic hook still runs. Panics can only be caught in unwind builds.
            let _ = panic::catch_unwind(AssertUnwindSafe(|| self.perform(work)));
            queue = self.lock_queue();
            if is_export {
                idle_timeout = EXPORT_IDLE_TIMEOUT;
            }
            if !is_log {
                queue.writes_pending -= 1;
                self.ready.notify_all();
            }
        }
    }

    fn perform(&self, work: Work) {
        match work {
            Work::Log(record) => {
                if let Err(error) = self.appender.make_writer().write_all(&record) {
                    let _ = writeln!(
                        io::stderr().lock(),
                        "Could not write the Pinlet log: {error}"
                    );
                }
            }
            Work::Job(job) => job(),
            Work::Export {
                request_id,
                target,
                image,
                default_dir,
                sink,
            } => {
                let result = export_file(&target, &image, &default_dir, SystemTime::now())
                    .map(ExportOutcome::File);
                sink.send(AppEvent::ExportFinished { request_id, result });
            }
        }
    }

    pub(crate) fn shutdown(&self, log_budget: Duration) {
        let mut queue = self.lock_queue();
        queue.closing = true;
        self.ready.notify_all();
        self.drain(self.wait_for_writes_with(queue), log_budget);
    }

    pub(crate) fn wait_for_writes(&self) {
        drop(self.wait_for_writes_with(self.lock_queue()));
    }

    fn wait_for_writes_with<'a>(&self, queue: MutexGuard<'a, Queue>) -> MutexGuard<'a, Queue> {
        self.ready
            .wait_while(queue, |queue| queue.writes_pending != 0)
            .unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn try_drain(&self, timeout: Duration) {
        if let Ok(queue) = self.queue.try_lock() {
            self.drain(queue, timeout);
        }
    }

    fn drain(&self, mut queue: MutexGuard<'_, Queue>, timeout: Duration) {
        queue.closing = true;
        self.ready.notify_all();
        drop(
            self.ready
                .wait_timeout_while(queue, timeout, |queue| queue.running),
        );
    }
}

fn export_file(
    target: &ExportTarget,
    image: &CpuImage,
    default_dir: &Path,
    now: SystemTime,
) -> Result<PathBuf, String> {
    let ExportTarget::File {
        dir,
        format,
        jpeg_quality,
    } = target
    else {
        return Err("Clipboard export requires the UI-thread clipboard service".into());
    };
    let directory = dir.as_deref().unwrap_or(default_dir);
    let unix_seconds = unix_seconds(now).map_err(|error| error.to_string())?;
    let name = file_name_from_unix_seconds(unix_seconds, *format)
        .map_err(|error| format!("Name export: {error}"))?;
    let encoded = match format {
        ImageFormat::Png => encode_png(image),
        ImageFormat::Jpeg => encode_jpeg(image, *jpeg_quality),
    }
    .map_err(|error| format!("Encode export: {error}"))?;
    publish_export(directory, &name, &encoded)
        .map_err(|error| format!("Save export in {}: {error}", directory.display()))
}

fn unix_seconds(now: SystemTime) -> Result<i64, std::num::TryFromIntError> {
    let timestamp = match now.duration_since(UNIX_EPOCH) {
        Ok(duration) => i128::from(duration.as_secs()),
        Err(error) => {
            let duration = error.duration();
            -i128::from(duration.as_secs()) - i128::from(duration.subsec_nanos() != 0)
        }
    };
    i64::try_from(timestamp)
}

fn publish_export(directory: &Path, name: &str, data: &[u8]) -> io::Result<PathBuf> {
    let (stem, extension) = name
        .rsplit_once('.')
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing image extension"))?;
    fs::create_dir_all(directory)?;
    // Windows canonicalize supplies a verbatim absolute path for the native rename,
    // including long directories and UNC paths.
    let absolute_dir = fs::canonicalize(directory)?;
    let mut pending = PendingExport::write(&absolute_dir, data)?;
    for index in 1..=u32::MAX {
        let name = numbered_name(stem, extension, index);
        match pending.publish(&absolute_dir.join(&name), Publish::New) {
            Ok(()) => {
                return Ok(directory.join(name));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No unused export filename",
    ))
}

pub(crate) enum Publish {
    New,
    Replace,
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8], mode: Publish) -> io::Result<()> {
    let directory = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Missing destination filename")
    })?;
    fs::create_dir_all(directory)?;
    let directory = fs::canonicalize(directory)?;
    PendingExport::write(&directory, bytes)?.publish(&directory.join(name), mode)
}

fn numbered_name(stem: &str, extension: &str, index: u32) -> String {
    if index == 1 {
        format!("{stem}.{extension}")
    } else {
        format!("{stem}-{index}.{extension}")
    }
}

struct PendingExport {
    path: PathBuf,
    published: bool,
}

impl PendingExport {
    fn write(directory: &Path, data: &[u8]) -> io::Result<Self> {
        loop {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!(
                ".pinlet-export-{}-{serial}.tmp",
                std::process::id()
            ));
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            let pending = Self {
                path,
                published: false,
            };
            let written = file.write_all(data).and_then(|()| file.sync_all());
            drop(file);
            written?;
            return Ok(pending);
        }
    }

    fn publish(&mut self, destination: &Path, mode: Publish) -> io::Result<()> {
        match mode {
            Publish::New => rename_new_file(&self.path, destination),
            Publish::Replace => fs::rename(&self.path, destination),
        }?;
        self.published = true;
        Ok(())
    }
}

impl Drop for PendingExport {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests;
