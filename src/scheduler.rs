//! The reminder loop, shared by the terminal mode and the menu bar app.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Local, TimeDelta};

use crate::log::log;
use crate::notify::Notifier;
use crate::presence;

#[derive(Debug, Clone)]
pub struct Config {
    pub interval_min: u32,
    pub look_seconds: u64,
    pub camera_timeout: Duration,
    pub use_camera: bool,
}

/// State shared between the scheduler thread and the UI.
#[derive(Default)]
pub struct Shared {
    pub paused: AtomicBool,
    status: Mutex<Status>,
}

#[derive(Default, Clone)]
pub struct Status {
    /// When the next reminder is due.
    pub next: Option<DateTime<Local>>,
    /// Human-readable result of the last slot, e.g. "10:20 – you were away".
    pub last: Option<String>,
}

impl Shared {
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn set_next(&self, next: DateTime<Local>) {
        self.status.lock().unwrap().next = Some(next);
    }

    fn set_last(&self, what: &str) {
        let line = format!("{} – {what}", Local::now().format("%H:%M"));
        self.status.lock().unwrap().last = Some(line);
    }
}

/// If we wake up more than this long after a slot (e.g. the Mac was asleep),
/// the slot is skipped instead of firing a stale reminder.
const MAX_LATENESS: TimeDelta = TimeDelta::seconds(60);

/// Upper bound on a single sleep, so system sleep can't make us overshoot a slot
/// (the monotonic clock stops while the Mac sleeps; wall-clock time doesn't).
const POLL: Duration = Duration::from_secs(15);

/// Runs forever. Each message on `break_now` starts a break immediately.
pub fn run(cfg: &Config, notifier: Notifier, shared: &Shared, break_now: Option<&Receiver<()>>) {
    log(&format!(
        "20-20-20 started: reminders every {} min, camera {}",
        cfg.interval_min,
        if cfg.use_camera { "on" } else { "off" }
    ));
    loop {
        let slot = next_slot(Local::now(), cfg.interval_min);
        shared.set_next(slot);
        log(&format!("Next reminder at {}", slot.format("%H:%M")));

        if let Wake::BreakNow = wait_until(slot, break_now) {
            log("Break started from the menu");
            take_break(cfg, notifier);
            shared.set_last("break taken from the menu");
            continue;
        }

        let late = Local::now() - slot;
        if late > MAX_LATENESS {
            log(&format!(
                "Woke up {} s after the {} slot (Mac was asleep?) – skipping it",
                late.num_seconds(),
                slot.format("%H:%M")
            ));
            continue;
        }
        if shared.paused.load(Ordering::SeqCst) {
            log("Paused – skipping reminder");
            shared.set_last("paused, skipped");
            continue;
        }
        let outcome = reminder_cycle(cfg, notifier);
        shared.set_last(outcome);
    }
}

/// One cycle: check presence, then remind (or not). Returns a short summary.
pub fn reminder_cycle(cfg: &Config, notifier: Notifier) -> &'static str {
    let mut outcome = "break reminder sent";
    if cfg.use_camera {
        match presence::detect(cfg.camera_timeout) {
            Ok(p) if !p.present => {
                log(&format!(
                    "Nobody at the laptop ({} frames) – assuming a break, no reminder",
                    p.frames
                ));
                return "you were away, skipped";
            }
            Ok(p) => log(&format!("You're at the laptop (face found after {} frame(s))", p.frames)),
            // Fail open: better an unneeded reminder than silently skipping one.
            Err(e) => {
                log(&format!("Camera check failed ({e:#}) – reminding anyway"));
                outcome = "camera unavailable, reminded anyway";
            }
        }
    }
    take_break(cfg, notifier);
    outcome
}

fn take_break(cfg: &Config, notifier: Notifier) {
    notifier.send(
        "Time for a 20-20-20 break 👀",
        &format!(
            "Look at something ~20 feet (6 m) away for {} seconds.",
            cfg.look_seconds
        ),
    );
    thread::sleep(Duration::from_secs(cfg.look_seconds));
    notifier.send("Break's over", "Thanks, your eyes appreciate it. Back to work!");
}

enum Wake {
    Slot,
    BreakNow,
}

fn wait_until(target: DateTime<Local>, break_now: Option<&Receiver<()>>) -> Wake {
    while let Ok(remaining) = (target - Local::now()).to_std() {
        if remaining.is_zero() {
            break;
        }
        let chunk = remaining.min(POLL);
        match break_now.map(|rx| rx.recv_timeout(chunk)) {
            Some(Ok(())) => return Wake::BreakNow,
            Some(Err(RecvTimeoutError::Timeout)) => {}
            Some(Err(RecvTimeoutError::Disconnected)) | None => thread::sleep(chunk),
        }
    }
    Wake::Slot
}

/// The first clock-aligned slot strictly after `now`. Slots are counted from
/// local midnight, so a 20-minute interval gives :00, :20 and :40.
pub fn next_slot(now: DateTime<Local>, interval_min: u32) -> DateTime<Local> {
    let step = i64::from(interval_min) * 60;
    let midnight = now.date_naive().and_hms_opt(0, 0, 0).expect("valid midnight");
    let since_midnight = (now.naive_local() - midnight).num_seconds();
    let next = midnight + TimeDelta::seconds((since_midnight / step + 1) * step);
    next.and_local_timezone(Local)
        .earliest()
        // Slot falls into a DST gap: just wait one interval from now.
        .unwrap_or_else(|| now + TimeDelta::seconds(step))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32, s: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 3, h, m, s).unwrap()
    }

    #[test]
    fn slots_align_to_clock() {
        assert_eq!(next_slot(at(8, 0, 0), 20), at(8, 20, 0));
        assert_eq!(next_slot(at(8, 0, 1), 20), at(8, 20, 0));
        assert_eq!(next_slot(at(8, 19, 59), 20), at(8, 20, 0));
        assert_eq!(next_slot(at(8, 45, 0), 20), at(9, 0, 0));
        assert_eq!(next_slot(at(23, 50, 0), 20), at(0, 0, 0) + TimeDelta::days(1));
    }
}
