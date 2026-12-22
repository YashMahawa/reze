use std::{
    sync::{
        Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use gpui::FrameRequestSource;
use gpui_util::ResultExt;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::QueryPerformanceFrequency,
};

static QPC_TICKS_PER_SECOND: LazyLock<u64> = LazyLock::new(|| {
    let mut frequency = 0;
    // On systems that run Windows XP or later, the function will always succeed and
    // will thus never return zero.
    unsafe { QueryPerformanceFrequency(&mut frequency).unwrap() };
    frequency as u64
});

/// How long frames keep coming after something asked for one, and after
/// input (which may be followed by a gesture that sends no messages, and
/// keeps the display from slowing down).
pub(crate) const HOLD_FRAME: Duration = Duration::from_millis(100);
pub(crate) const HOLD_INPUT: Duration = Duration::from_millis(1000);
/// While no frame is wanted, how often the devices and the windows'
/// visibility (cloaking sends no message) are looked at.
const IDLE_CHECK: Duration = Duration::from_millis(1000);

/// Lets the vsync thread sleep while no window wants a frame, instead of
/// waking it, and every window, at each refresh of the screen.
pub(crate) struct FrameDemand {
    /// Milliseconds of frames asked for since the thread last looked.
    hold: AtomicU64,
    asleep: AtomicBool,
    lock: Mutex<()>,
    woken: Condvar,
}

pub(crate) static FRAME_DEMAND: FrameDemand = FrameDemand::new();

impl FrameDemand {
    const fn new() -> Self {
        Self {
            hold: AtomicU64::new(0),
            asleep: AtomicBool::new(false),
            lock: Mutex::new(()),
            woken: Condvar::new(),
        }
    }

    /// Have frames requested for the next `hold`.
    pub(crate) fn wake(&self, hold: Duration) {
        self.hold.fetch_max(hold.as_millis() as u64, Ordering::SeqCst);
        if self.asleep.load(Ordering::SeqCst) {
            // Taken so that this cannot fall between the sleeper's last look
            // and its wait.
            let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
            self.woken.notify_all();
        }
    }

    /// On the vsync thread: once frames have not been wanted since `until`,
    /// sleep until one is, or it is time to look at the windows again.
    pub(crate) fn wait(&self, until: &mut Instant) {
        let now = Instant::now();
        *until = (*until).max(now + Duration::from_millis(self.hold.swap(0, Ordering::SeqCst)));
        if *until > now {
            return;
        }
        let guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.asleep.store(true, Ordering::SeqCst);
        let _ = self
            .woken
            .wait_timeout_while(guard, IDLE_CHECK, |_| self.hold.load(Ordering::SeqCst) == 0);
        self.asleep.store(false, Ordering::SeqCst);
        // What woke it is counted here, so that its hold starts now.
        *until = Instant::now() + Duration::from_millis(self.hold.swap(0, Ordering::SeqCst));
    }
}

const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

pub(crate) struct VSyncProvider {
    interval: Duration,
    f: Box<dyn Fn() -> bool>,
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let interval = get_dwm_interval()
            .context("Failed to get DWM interval")
            .log_err()
            .unwrap_or(DEFAULT_VSYNC_INTERVAL);
        let f = Box::new(|| unsafe { DwmFlush().is_ok() });
        Self { interval, f }
    }

    pub(crate) fn wait_for_vsync(&self) -> FrameRequestSource {
        let vsync_start = Instant::now();
        let wait_succeeded = (self.f)();
        let elapsed = vsync_start.elapsed();
        // DwmFlush and DCompositionWaitForCompositorClock returns very early
        // instead of waiting until vblank when the monitor goes to sleep or is
        // unplugged (nothing to present due to desktop occlusion). We use 1ms as
        // a threshold for the duration of the wait functions and fallback to
        // Sleep() if it returns before that. This could happen during normal
        // operation for the first call after the vsync thread becomes non-idle,
        // but it shouldn't happen often.
        if !wait_succeeded || elapsed < VSYNC_INTERVAL_THRESHOLD {
            log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
            std::thread::sleep(self.interval);
            FrameRequestSource::LocalSchedule
        } else {
            FrameRequestSource::NativeCallback
        }
    }
}

fn get_dwm_interval() -> Result<Duration> {
    let mut timing_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing_info) }?;
    let interval = retrieve_duration(timing_info.qpcRefreshPeriod, *QPC_TICKS_PER_SECOND);
    // Check for interval values that are impossibly low. A 29 microsecond
    // interval was seen (from a qpcRefreshPeriod of 60).
    if interval < VSYNC_INTERVAL_THRESHOLD {
        Ok(retrieve_duration(
            timing_info.rateRefresh.uiDenominator as u64,
            timing_info.rateRefresh.uiNumerator as u64,
        ))
    } else {
        Ok(interval)
    }
}

#[inline]
fn retrieve_duration(counts: u64, ticks_per_second: u64) -> Duration {
    let ticks_per_microsecond = ticks_per_second / 1_000_000;
    Duration::from_micros(counts / ticks_per_microsecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_stop_when_none_is_wanted_and_start_at_once() {
        static DEMAND: FrameDemand = FrameDemand::new();
        let mut until = Instant::now();
        // Asked for: no sleep, for as long as it was asked for.
        DEMAND.wake(HOLD_INPUT);
        DEMAND.wake(HOLD_FRAME);
        let start = Instant::now();
        DEMAND.wait(&mut until);
        assert!(start.elapsed() < IDLE_CHECK / 4);
        assert!(until > start + HOLD_INPUT / 2);
        // Not asked for: it sleeps, and a request ends that.
        until = Instant::now();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            DEMAND.wake(HOLD_FRAME);
        });
        let start = Instant::now();
        DEMAND.wait(&mut until);
        assert!(start.elapsed() >= Duration::from_millis(80));
        assert!(start.elapsed() < IDLE_CHECK * 3 / 4);
        assert!(until > Instant::now());
    }

    #[test]
    fn successful_compositor_wait_reports_native_callback() {
        let provider = VSyncProvider {
            interval: Duration::ZERO,
            f: Box::new(|| {
                std::thread::sleep(VSYNC_INTERVAL_THRESHOLD * 2);
                true
            }),
        };

        assert_eq!(
            provider.wait_for_vsync(),
            FrameRequestSource::NativeCallback
        );
    }

    #[test]
    fn failed_compositor_wait_reports_local_schedule_even_after_threshold() {
        let provider = VSyncProvider {
            interval: Duration::ZERO,
            f: Box::new(|| {
                std::thread::sleep(VSYNC_INTERVAL_THRESHOLD * 2);
                false
            }),
        };

        assert_eq!(provider.wait_for_vsync(), FrameRequestSource::LocalSchedule);
    }
}
