//! On-demand live screen sharing sender (~5 FPS, zero background threads when idle).
//!
//! - **macOS**: captures via `/usr/sbin/screencapture -x -C -t jpg <tmp>`, resizes with
//!   `/usr/bin/sips -Z 1280 <tmp>` when larger than 400 KiB, removes the temp file immediately,
//!   and probes dimensions with `meshlink_engine::jpeg_dimensions`.
//! - **Windows**: delegates to Win32 GDI capture in `platform::windows::screen`.
//! - Broadcasts `ScreenControl { action: ScreenAction::StartOffer, .. }` on start and
//!   `ScreenAction::Stop` on stop/drop.

#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use meshlink_engine::{EngineCommand, EngineHandle};
use meshlink_proto::msg::{
    ImageFormat, ScreenAction, ScreenControl, ScreenFrame, MAX_SCREEN_FRAME_BYTES,
};
use meshlink_proto::BBytes;

const TARGET_FPS: u8 = 5;
const FRAME_INTERVAL: Duration = Duration::from_millis(200);

#[cfg(target_os = "macos")]
const MAC_SIPS_THRESHOLD_BYTES: usize = 400 * 1024;
#[cfg(target_os = "macos")]
const MAC_PERM_ERR: &str = "Screen Recording permission needed: System Settings → Privacy & Security → Screen & System Audio Recording → enable MeshLink";

#[cfg(target_os = "macos")]
static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

struct ActiveSession {
    stop_flag: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    announced: Arc<AtomicBool>,
    engine: EngineHandle,
}

/// Manages an optional background screen-capture thread. Zero CPU / zero threads when idle.
#[derive(Default)]
pub struct ScreenSharer {
    session: Option<ActiveSession>,
}

impl ScreenSharer {
    pub fn new() -> Self {
        Self { session: None }
    }

    pub fn is_sharing(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.running.load(Ordering::Acquire))
    }

    /// Start capturing and broadcasting screen frames at ~5 FPS. Replaces any active session.
    pub fn start(&mut self, engine: EngineHandle, on_error: impl Fn(String) + Send + 'static) {
        self.stop();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));
        let announced = Arc::new(AtomicBool::new(false));

        self.session = Some(ActiveSession {
            stop_flag: Arc::clone(&stop_flag),
            running: Arc::clone(&running),
            announced: Arc::clone(&announced),
            engine: engine.clone(),
        });

        let on_error = Arc::new(std::sync::Mutex::new(on_error));
        let thread_err = Arc::clone(&on_error);
        let spawned = std::thread::Builder::new()
            .name("meshlink-screen".into())
            .spawn(move || {
                capture_loop(engine, stop_flag, running, announced, move |msg| {
                    if let Ok(cb) = thread_err.lock() {
                        cb(msg);
                    }
                });
            });

        if let Err(e) = spawned {
            if let Some(s) = self.session.take() {
                s.running.store(false, Ordering::Release);
            }
            if let Ok(cb) = on_error.lock() {
                cb(format!("Failed to start screen capture thread: {e}"));
            }
        }
    }

    /// Stop sharing immediately and notify peers with `ScreenAction::Stop`.
    pub fn stop(&mut self) {
        if let Some(s) = self.session.take() {
            s.stop_flag.store(true, Ordering::Release);
            s.running.store(false, Ordering::Release);
            if s.announced.swap(false, Ordering::AcqRel) {
                s.engine.send(EngineCommand::SendScreenControl {
                    to: None,
                    ctl: ScreenControl {
                        action: ScreenAction::Stop,
                        width: 0,
                        height: 0,
                        fps: 0,
                    },
                });
            }
        }
    }
}

impl Drop for ScreenSharer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn capture_loop(
    engine: EngineHandle,
    stop_flag: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    announced: Arc<AtomicBool>,
    on_error: impl Fn(String) + Send + 'static,
) {
    let mut seq: u32 = 0;

    while !stop_flag.load(Ordering::Acquire) {
        let frame_start = Instant::now();

        match capture_one_frame() {
            Ok((width, height, format, bytes)) => {
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                if !announced.swap(true, Ordering::AcqRel) {
                    engine.send(EngineCommand::SendScreenControl {
                        to: None,
                        ctl: ScreenControl {
                            action: ScreenAction::StartOffer,
                            width,
                            height,
                            fps: TARGET_FPS,
                        },
                    });
                }
                if let Ok(data) = BBytes::<MAX_SCREEN_FRAME_BYTES>::new(bytes) {
                    seq = seq.wrapping_add(1);
                    engine.send(EngineCommand::BroadcastScreenFrame(ScreenFrame {
                        seq,
                        width,
                        height,
                        format,
                        data,
                    }));
                }
            }
            Err(err) => {
                if seq == 0 {
                    running.store(false, Ordering::Release);
                    on_error(err);
                    break;
                }
            }
        }

        // Sleep the remainder of the 200 ms budget in short increments so `stop()` is responsive.
        while !stop_flag.load(Ordering::Acquire) {
            let elapsed = frame_start.elapsed();
            if elapsed >= FRAME_INTERVAL {
                break;
            }
            let remaining = FRAME_INTERVAL - elapsed;
            std::thread::sleep(remaining.min(Duration::from_millis(40)));
        }
    }

    running.store(false, Ordering::Release);
    if announced.swap(false, Ordering::AcqRel) {
        engine.send(EngineCommand::SendScreenControl {
            to: None,
            ctl: ScreenControl {
                action: ScreenAction::Stop,
                width: 0,
                height: 0,
                fps: 0,
            },
        });
    }
}

#[cfg(target_os = "macos")]
struct TempFileGuard(std::path::PathBuf);

#[cfg(target_os = "macos")]
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(target_os = "macos")]
fn capture_one_frame() -> Result<(u16, u16, ImageFormat, Vec<u8>), String> {
    use std::process::Command;

    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("meshlink-screen-{}-{n}.jpg", std::process::id()));
    let _guard = TempFileGuard(path.clone());

    let status = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-C", "-t", "jpg"])
        .arg(&path)
        .status()
        .map_err(|_| MAC_PERM_ERR.to_string())?;

    if !status.success() {
        return Err(MAC_PERM_ERR.to_string());
    }

    let meta_len = std::fs::metadata(&path)
        .map(|m| m.len() as usize)
        .unwrap_or(0);
    if meta_len == 0 {
        return Err(MAC_PERM_ERR.to_string());
    }

    if meta_len > MAC_SIPS_THRESHOLD_BYTES {
        let _ = Command::new("/usr/bin/sips")
            .args(["-Z", "1280"])
            .arg(&path)
            .output();
    }

    let mut bytes = std::fs::read(&path).map_err(|e| format!("read capture: {e}"))?;
    if bytes.is_empty() {
        return Err(MAC_PERM_ERR.to_string());
    }

    // Fallback downscale if a very busy screen still exceeds the 512 KiB wire cap.
    if bytes.len() > MAX_SCREEN_FRAME_BYTES {
        let _ = Command::new("/usr/bin/sips")
            .args(["-Z", "960", "-s", "formatOptions", "65"])
            .arg(&path)
            .output();
        if let Ok(smaller) = std::fs::read(&path) {
            if !smaller.is_empty() {
                bytes = smaller;
            }
        }
    }

    // Explicitly drop the temp file before returning.
    drop(_guard);

    let (w, h) = meshlink_engine::jpeg_dimensions(&bytes).unwrap_or((0, 0));
    Ok((
        w.min(u16::MAX as u32) as u16,
        h.min(u16::MAX as u32) as u16,
        ImageFormat::Jpeg,
        bytes,
    ))
}

#[cfg(target_os = "windows")]
fn capture_one_frame() -> Result<(u16, u16, ImageFormat, Vec<u8>), String> {
    crate::platform::windows::screen::capture_screen_frame()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn capture_one_frame() -> Result<(u16, u16, ImageFormat, Vec<u8>), String> {
    Err("Screen sharing capture is not supported on this platform.".into())
}
