use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }

    pub fn raw_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }
}

#[derive(Clone, Debug)]
pub enum ProgressEvent {
    Phase {
        label: String,
    },
    FileStart {
        name: String,
        size: u64,
    },
    FileProgress {
        name: String,
        copied: u64,
        file_total: u64,
        overall_copied: u64,
        overall_total: u64,
    },
    FileDone {
        name: String,
        size: u64,
        overall_copied: u64,
        overall_total: u64,
    },
    Log {
        message: String,
    },
}

pub trait ProgressSink {
    fn on_event(&mut self, event: ProgressEvent);
}

pub struct NoopProgress;

impl ProgressSink for NoopProgress {
    fn on_event(&mut self, _event: ProgressEvent) {}
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut val = bytes as f64;
    let mut unit = 0usize;
    while val >= 1000.0 && unit < UNITS.len() - 1 {
        val /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.2} {}", UNITS[unit])
    }
}

pub fn format_duration(duration: Duration) -> String {
    let total_secs = duration.as_secs();
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

pub fn format_eta(remaining_bytes: u64, bytes_per_sec: f64) -> String {
    if bytes_per_sec <= 1.0 || remaining_bytes == 0 {
        return "--:--".to_string();
    }
    let secs = (remaining_bytes as f64 / bytes_per_sec).ceil() as u64;
    format_duration(Duration::from_secs(secs.min(99 * 3600)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_accurately() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1000), "1.00 KB");
        assert_eq!(format_bytes(7_990_000_000), "7.99 GB");
    }

    #[test]
    fn formats_duration_and_eta() {
        assert_eq!(format_duration(Duration::from_secs(65)), "01:05");
        assert_eq!(format_duration(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(format_eta(100_000_000, 20_000_000.0), "00:05");
        assert_eq!(format_eta(100, 0.0), "--:--");
    }
}
