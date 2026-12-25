//! Resource sampling for the status bar.
//!
//! # Why this is opt-in
//!
//! "Avoid background polling" is a hard requirement, and a CPU meter is
//! inherently a poll. The compromise: **nothing samples until the UI asks**.
//! The sampler runs only while at least one subscriber is active, stops the
//! moment the last one leaves, and is skipped entirely when the status bar is
//! hidden or `show_resource_meters` is off.
//!
//! When it does run, it refreshes only this process rather than the whole
//! system process table, which is the difference between a ~0.1% and a ~2% idle
//! CPU cost on a typical machine.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// How often to sample while subscribed. Slow enough to be invisible in a CPU
/// profile, fast enough that the number does not feel stale.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(2000);

/// One sample.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    /// Resident memory of this process tree, in bytes.
    pub memory_bytes: u64,
    /// CPU percentage, normalized across cores (0-100).
    pub cpu_percent: f32,
    /// Number of live content webviews, so the UI can show "3 tabs".
    pub webview_count: usize,
}

/// Tracks subscribers and owns the sampling loop.
#[derive(Debug)]
pub struct MetricsCollector {
    subscribers: AtomicU64,
    running: AtomicBool,
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsCollector {
    pub fn new() -> Self {
        Self {
            subscribers: AtomicU64::new(0),
            running: AtomicBool::new(false),
        }
    }

    /// Number of active subscribers.
    pub fn subscriber_count(&self) -> u64 {
        self.subscribers.load(Ordering::SeqCst)
    }

    /// Registers a subscriber. Returns true when this was the first one, i.e.
    /// the caller should start the sampler.
    pub fn subscribe(&self) -> bool {
        self.subscribers.fetch_add(1, Ordering::SeqCst) == 0
    }

    /// Deregisters a subscriber. Returns true when it was the last one.
    pub fn unsubscribe(&self) -> bool {
        // Saturating: an unbalanced unsubscribe (a reloaded frontend) must not
        // wrap the counter and leave the sampler running forever.
        // `fetch_update` is deprecated in favour of `try_update`, which is
        // stable only from 1.95. This crate's MSRV is 1.82, so the new name is
        // not available yet; switch when the MSRV passes 1.95.
        #[allow(deprecated)]
        let previous = self
            .subscribers
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                Some(n.saturating_sub(1))
            })
            .unwrap_or(0);
        previous == 1
    }

    /// Drops all subscribers, e.g. when the window is hidden.
    pub fn reset(&self) {
        self.subscribers.store(0, Ordering::SeqCst);
    }

    /// True while the sampling task should keep running.
    pub fn should_sample(&self) -> bool {
        self.subscriber_count() > 0
    }

    /// Marks the sampler as started. Returns false if one is already running,
    /// so a burst of subscribes cannot spawn duplicate tasks.
    pub fn try_start(&self) -> bool {
        !self.running.swap(true, Ordering::SeqCst)
    }

    /// Marks the sampler as stopped.
    pub fn mark_stopped(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

/// Reads one sample for the current process.
///
/// `sysinfo` needs two refreshes separated in time to compute CPU usage, which
/// is why the sampler owns a long-lived `System` rather than constructing one
/// per call — a fresh instance always reports 0%.
pub struct Sampler {
    system: System,
    pid: Pid,
}

impl Sampler {
    pub fn new() -> Self {
        let pid = Pid::from_u32(std::process::id());
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        Self { system, pid }
    }

    /// Takes a sample. `webview_count` is supplied by the caller because the
    /// metrics module has no business knowing about webviews.
    pub fn sample(&mut self, webview_count: usize) -> Sample {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[self.pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );

        let (memory_bytes, cpu_percent) = self
            .system
            .process(self.pid)
            .map(|p| (p.memory(), p.cpu_usage()))
            .unwrap_or((0, 0.0));

        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as f32)
            .unwrap_or(1.0);

        Sample {
            memory_bytes,
            // sysinfo reports per-core percentage (200% = two saturated cores);
            // the status bar wants a single normalized figure.
            cpu_percent: (cpu_percent / cores).clamp(0.0, 100.0),
            webview_count,
        }
    }
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

/// Spawns the sampling loop, emitting to the chrome webview until the last
/// subscriber leaves.
pub fn spawn<R: tauri::Runtime>(app: tauri::AppHandle<R>, collector: Arc<MetricsCollector>) {
    if !collector.try_start() {
        return;
    }

    tauri::async_runtime::spawn(async move {
        let mut sampler = Sampler::new();
        // A short warm-up so the first emitted CPU figure is real rather than 0.
        tokio::time::sleep(Duration::from_millis(250)).await;

        while collector.should_sample() {
            let count = crate::webview::WebviewHost::live_tab_ids(&app).len();
            let sample = sampler.sample(count);
            crate::webview::emit_to_chrome(&app, crate::webview::events::METRICS, sample);
            tokio::time::sleep(SAMPLE_INTERVAL).await;
        }

        collector.mark_stopped();
        tracing::debug!("metrics sampler stopped — no subscribers");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_subscribe_signals_start() {
        let c = MetricsCollector::new();
        assert!(c.subscribe());
        assert!(!c.subscribe(), "second subscriber must not restart it");
        assert_eq!(c.subscriber_count(), 2);
    }

    #[test]
    fn last_unsubscribe_signals_stop() {
        let c = MetricsCollector::new();
        c.subscribe();
        c.subscribe();
        assert!(!c.unsubscribe());
        assert!(c.unsubscribe());
        assert_eq!(c.subscriber_count(), 0);
        assert!(!c.should_sample());
    }

    #[test]
    fn unbalanced_unsubscribe_cannot_underflow() {
        let c = MetricsCollector::new();
        c.unsubscribe();
        c.unsubscribe();
        assert_eq!(c.subscriber_count(), 0);

        // The counter must still work afterwards.
        assert!(c.subscribe());
        assert!(c.unsubscribe());
    }

    #[test]
    fn nothing_samples_before_a_subscriber_arrives() {
        let c = MetricsCollector::new();
        assert!(!c.should_sample());
    }

    #[test]
    fn only_one_sampler_can_run_at_a_time() {
        let c = MetricsCollector::new();
        assert!(c.try_start());
        assert!(!c.try_start());
        c.mark_stopped();
        assert!(c.try_start());
    }

    #[test]
    fn reset_drops_every_subscriber() {
        let c = MetricsCollector::new();
        c.subscribe();
        c.subscribe();
        c.reset();
        assert!(!c.should_sample());
    }

    #[test]
    fn sampling_reports_this_process() {
        let mut sampler = Sampler::new();
        let sample = sampler.sample(3);
        assert!(sample.memory_bytes > 0, "the test process uses some memory");
        assert!((0.0..=100.0).contains(&sample.cpu_percent));
        assert_eq!(sample.webview_count, 3);
    }
}
