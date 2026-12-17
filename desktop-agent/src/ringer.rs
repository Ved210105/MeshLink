//! Bounded desktop audio ringer for Find My Device and incoming call alerts.
//!
//! Plays the native OS alert sound in a short background thread loop (capped at 20 s) and stops
//! immediately when [`DesktopRinger::stop`] is called or dropped.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct DesktopRinger {
    stop_flag: Option<Arc<AtomicBool>>,
}

impl DesktopRinger {
    pub fn new() -> Self {
        Self { stop_flag: None }
    }

    /// Start ringing for up to `max_duration` (replaces any active ring).
    pub fn start(&mut self, max_duration: Duration) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop_flag = Some(Arc::clone(&stop));
        let _ = std::thread::Builder::new()
            .name("meshlink-ringer".into())
            .spawn(move || {
                let deadline = Instant::now() + max_duration;
                while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
                    crate::platform::play_alert_sound();
                    // Check stop flag frequently between chimes without polling fast while idle.
                    for _ in 0..8 {
                        if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(125));
                    }
                }
            });
    }

    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for DesktopRinger {
    fn drop(&mut self) {
        self.stop();
    }
}
