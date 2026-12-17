use std::{
    backtrace::Backtrace,
    io::{self, Write},
    panic,
    path::Path,
    sync::Arc,
    thread,
    time::Duration,
};

use tracing::level_filters::LevelFilter;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::MakeWriter;

use crate::export_worker::{ExportWorker, WORKER_NAME};

const IDLE_TIMEOUT: Duration = Duration::from_secs(1);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(1);

pub(crate) fn initialize(
    log_dir: &Path,
    level: LevelFilter,
    cleanup_tray: impl Fn() + Send + Sync + 'static,
) -> Result<LogGuard, String> {
    let worker = Arc::new(ExportWorker::new(open_log(log_dir)?, IDLE_TIMEOUT));
    tracing_subscriber::fmt()
        .with_writer(BackgroundWriter(Arc::clone(&worker)))
        .with_max_level(level)
        .with_ansi(false)
        .try_init()
        .map_err(|error| format!("Could not initialize the Pinlet log: {error}"))?;

    let panic_worker = Arc::clone(&worker);
    let panic_log_dir = log_dir.to_owned();
    let previous_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let record = format!(
            "Pinlet panic: {info}\nstack backtrace:\n{}\n",
            Backtrace::force_capture()
        );
        // Open an independent appender so a panic cannot wait on the worker's file lock.
        let written = open_log(&panic_log_dir).and_then(|appender| {
            write_fatal(&appender, &record).map_err(|error| error.to_string())
        });
        if let Err(error) = written {
            let _ = writeln!(
                io::stderr().lock(),
                "Could not write the panic log: {error}\n{record}"
            );
        }
        cleanup_tray();
        if thread::current().name() != Some(WORKER_NAME) {
            panic_worker.try_drain(DRAIN_TIMEOUT);
        }
        previous_hook(info);
    }));
    Ok(LogGuard(worker))
}

pub(crate) struct LogGuard(pub(crate) Arc<ExportWorker>);

impl Drop for LogGuard {
    fn drop(&mut self) {
        self.0.shutdown(DRAIN_TIMEOUT);
    }
}

fn open_log(log_dir: &Path) -> Result<RollingFileAppender, String> {
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("pinlet")
        .filename_suffix("log")
        .max_log_files(3)
        .build(log_dir)
        .map_err(|error| format!("Could not open logs in {}: {error}", log_dir.display()))
}

fn write_fatal(appender: &RollingFileAppender, record: &str) -> io::Result<()> {
    let mut writer = appender.make_writer();
    writer.write_all(record.as_bytes())?;
    writer.flush()
}

#[derive(Clone)]
struct BackgroundWriter(Arc<ExportWorker>);

impl<'a> MakeWriter<'a> for BackgroundWriter {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl Write for BackgroundWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.log(buffer.to_vec())?;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(case: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "pinlet-log-test-{}-{case}-{nonce}",
                std::process::id()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            for file in fs::read_dir(&self.0).into_iter().flatten().flatten() {
                let _ = fs::remove_file(file.path());
            }
            let _ = fs::remove_dir(&self.0);
        }
    }

    #[test]
    fn keeps_three_daily_logs_and_synchronously_writes_fatal_records() {
        let scratch = TestDirectory::new("retention");
        let dir = &scratch.0;
        for day in 1..=4 {
            fs::write(dir.join(format!("pinlet.2000-01-0{day}.log")), "old log").unwrap();
        }
        let unrelated = dir.join("notes.txt");
        fs::write(&unrelated, "keep").unwrap();
        let appender = open_log(dir).unwrap();
        write_fatal(&appender, "synthetic panic record\n").unwrap();
        drop(appender);

        let files: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        let matching_contents: Vec<_> = files
            .iter()
            .filter(|file| file.extension() == Some("log".as_ref()))
            .map(|file| fs::read_to_string(file).unwrap())
            .collect();
        assert_eq!(matching_contents.len(), 3);
        assert!(matching_contents
            .iter()
            .any(|text| text == "synthetic panic record\n"));
        assert_eq!(fs::read_to_string(unrelated).unwrap(), "keep");
    }
}
