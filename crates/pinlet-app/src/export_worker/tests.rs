use std::{sync::mpsc, thread::ThreadId, time::Instant};

use pinlet_core::{
    controller::{ExportRequest, ExportSource},
    geometry::PhysSize,
    widget::WidgetId,
};
use tracing_appender::rolling::Rotation;

use super::*;

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "pinlet-export-test-{}-{nonce}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }

    fn worker(&self) -> Arc<ExportWorker> {
        let appender = RollingFileAppender::new(Rotation::NEVER, self.0.join("logs"), "test.log");
        Arc::new(ExportWorker::new(appender, Duration::from_millis(20)))
    }

    fn paths(&self) -> PlatformPaths {
        PlatformPaths {
            config_dir: self.0.clone(),
            log_dir: self.0.join("logs"),
            cache_dir: self.0.join("cache"),
            default_save_dir: self.0.join("Pictures").join("Pinlet"),
            default_recording_dir: self.0.join("Videos").join("Pinlet"),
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

struct TestSink(mpsc::Sender<(ThreadId, AppEvent)>);

impl EventSink for TestSink {
    fn send(&self, event: AppEvent) {
        let _ = self.0.send((thread::current().id(), event));
    }
}

fn request(request_id: u64, dir: Option<PathBuf>, format: ImageFormat) -> ExportRequest {
    ExportRequest {
        request_id,
        source: ExportSource::Widget(WidgetId(1)),
        target: ExportTarget::File {
            dir,
            format,
            jpeg_quality: 87,
        },
    }
}

fn sample() -> CpuImage {
    CpuImage {
        size: PhysSize::new(2, 1),
        stride: 8,
        data: vec![7, 35, 220, 127, 48, 119, 5, 255],
    }
}

#[test]
fn filenames_and_unix_seconds_cover_collisions_and_pre_epoch_times() {
    assert_eq!(
        numbered_name("Pinlet 2000-01-01 00-00-00", "png", 1),
        "Pinlet 2000-01-01 00-00-00.png"
    );
    assert_eq!(
        numbered_name("Pinlet 2000-01-01 00-00-00", "jpg", 2),
        "Pinlet 2000-01-01 00-00-00-2.jpg"
    );
    assert_eq!(
        unix_seconds(UNIX_EPOCH + Duration::from_millis(1999)),
        Ok(1)
    );
    assert_eq!(unix_seconds(UNIX_EPOCH - Duration::from_secs(1)), Ok(-1));
    assert_eq!(unix_seconds(UNIX_EPOCH - Duration::from_millis(1)), Ok(-1));
}

#[test]
fn concurrent_exports_publish_complete_files_without_replacing_an_existing_file() {
    let scratch = TestDir::new();
    let name = "Pinlet 2000-01-01 00-00-00.png";
    fs::write(scratch.0.join(name), b"existing image").unwrap();
    thread::scope(|scope| {
        let directory = &scratch.0;
        let first = scope.spawn(|| publish_export(directory, name, b"first image"));
        let second = scope.spawn(|| publish_export(directory, name, b"second image"));
        let first = first.join().unwrap().unwrap();
        let second = second.join().unwrap().unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read(first).unwrap(), b"first image");
        assert_eq!(fs::read(second).unwrap(), b"second image");
    });
    assert_eq!(fs::read(scratch.0.join(name)).unwrap(), b"existing image");
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 3);
}

#[test]
fn worker_encodes_both_formats_in_the_requested_locations_and_reports_failures() {
    let scratch = TestDir::new();
    let paths = scratch.paths();
    let worker = scratch.worker();
    let custom = scratch.0.join("override");
    let blocked = scratch.0.join("blocked");
    fs::write(&blocked, b"leave intact").unwrap();
    let (sender, events) = mpsc::channel();
    let sink: Arc<dyn EventSink> = Arc::new(TestSink(sender));
    for request in [
        request(1, None, ImageFormat::Png),
        request(2, Some(custom.clone()), ImageFormat::Jpeg),
        request(3, Some(blocked.clone()), ImageFormat::Png),
    ] {
        worker
            .submit_export(
                request.request_id,
                request.target,
                sample(),
                &paths,
                Arc::clone(&sink),
            )
            .unwrap();
    }
    for (id, dir, extension, encoded) in [
        (
            1,
            &paths.default_save_dir,
            "png",
            encode_png(&sample()).unwrap(),
        ),
        (2, &custom, "jpg", encode_jpeg(&sample(), 87).unwrap()),
    ] {
        let (producer, event) = events.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_ne!(producer, thread::current().id());
        let AppEvent::ExportFinished {
            request_id,
            result: Ok(ExportOutcome::File(path)),
        } = event
        else {
            panic!("Unexpected export event: {event:?}");
        };
        assert_eq!(request_id, id);
        assert_eq!(path.parent(), Some(dir.as_path()));
        assert_eq!(path.extension().unwrap(), extension);
        assert_eq!(fs::read(path).unwrap(), encoded);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
    assert!(matches!(
        events.recv_timeout(Duration::from_secs(3)).unwrap().1,
        AppEvent::ExportFinished {
            request_id: 3,
            result: Err(_)
        }
    ));
    worker.shutdown(Duration::from_secs(1));
    assert_eq!(fs::read(blocked).unwrap(), b"leave intact");
}

#[test]
fn worker_accepts_config_jobs_at_log_capacity_and_restarts_after_idle() {
    let scratch = TestDir::new();
    let worker = scratch.worker();
    assert!(!worker.lock_queue().running);
    let (started, started_rx) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    worker
        .submit(move || {
            started.send(thread::current().id()).unwrap();
            release_rx.recv().unwrap();
        })
        .unwrap();
    let first_worker = started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    for _ in 0..LOG_QUEUE_LIMIT + 1 {
        worker.log(b"queued log\n".to_vec()).unwrap();
    }
    assert_eq!(worker.lock_queue().log_count, LOG_QUEUE_LIMIT);
    let (saved, saved_rx) = mpsc::channel();
    worker.submit(move || saved.send(()).unwrap()).unwrap();
    release.send(()).unwrap();
    saved_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let (queue, _) = worker
        .ready
        .wait_timeout_while(worker.lock_queue(), Duration::from_secs(2), |queue| {
            queue.running
        })
        .unwrap();
    assert!(!queue.running);
    drop(queue);
    let (restarted, restarted_rx) = mpsc::channel();
    worker
        .submit(move || restarted.send(thread::current().id()).unwrap())
        .unwrap();
    assert_ne!(
        first_worker,
        restarted_rx.recv_timeout(Duration::from_secs(2)).unwrap()
    );
    worker.shutdown(Duration::from_secs(1));
}

#[test]
#[ignore = "waits through the production ten-second idle timeout"]
fn native_export_worker_idle() {
    let scratch = TestDir::new();
    let paths = scratch.paths();
    let worker = scratch.worker();
    let (sender, events) = mpsc::channel();
    let sink: Arc<dyn EventSink> = Arc::new(TestSink(sender));
    worker
        .submit_export(
            1,
            request(1, None, ImageFormat::Png).target,
            sample(),
            &paths,
            Arc::clone(&sink),
        )
        .unwrap();
    let (first, event) = events.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(matches!(
        event,
        AppEvent::ExportFinished { result: Ok(_), .. }
    ));
    let start = Instant::now();
    let (queue, _) = worker
        .ready
        .wait_timeout_while(worker.lock_queue(), Duration::from_secs(13), |queue| {
            queue.running
        })
        .unwrap();
    assert!(!queue.running);
    drop(queue);
    let idle = start.elapsed();
    assert!(
        idle >= Duration::from_millis(9_750),
        "worker exited after {idle:?}"
    );
    worker
        .submit_export(
            2,
            request(2, None, ImageFormat::Png).target,
            sample(),
            &paths,
            sink,
        )
        .unwrap();
    let (second, event) = events.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_ne!(first, second);
    assert!(matches!(
        event,
        AppEvent::ExportFinished { result: Ok(_), .. }
    ));
    worker.shutdown(Duration::from_secs(1));
    println!("IO worker exited after {idle:?} idle and restarted on the next export");
}
