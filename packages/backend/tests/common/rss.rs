//! RSS (Resident Set Size) sampling utility for memory budget tests.
//!
//! Reads VmRSS from `/proc/self/status` on Linux.
//! All types and functions are gated behind `#[cfg(target_os = "linux")]`.

#[cfg(target_os = "linux")]
use std::time::Instant;

/// A single RSS measurement at a labeled point in time.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone)]
pub struct RssSample {
    pub rss_kb: u64,
    pub timestamp: Instant,
    pub label: String,
}

/// Collects RSS samples and asserts peak usage stays within budget.
#[cfg(target_os = "linux")]
#[derive(Debug)]
pub struct RssSampler {
    samples: Vec<RssSample>,
}

#[cfg(target_os = "linux")]
impl RssSampler {
    /// Create a new sampler with an initial baseline measurement.
    pub fn new() -> Self {
        let mut s = Self {
            samples: Vec::new(),
        };
        s.sample("baseline");
        s
    }

    /// Read current VmRSS from /proc/self/status and record it.
    pub fn sample(&mut self, label: &str) -> &RssSample {
        let rss_kb = read_vm_rss_kb().expect("failed to read VmRSS from /proc/self/status");
        self.samples.push(RssSample {
            rss_kb,
            timestamp: Instant::now(),
            label: label.to_string(),
        });
        self.samples.last().unwrap()
    }

    /// Return peak RSS (in KB) across all samples.
    pub fn peak(&self) -> u64 {
        self.samples.iter().map(|s| s.rss_kb).max().unwrap_or(0)
    }

    /// Return baseline RSS (first sample, in KB).
    pub fn baseline(&self) -> u64 {
        self.samples.first().map(|s| s.rss_kb).unwrap_or(0)
    }

    /// Return growth over baseline (peak - baseline, in KB).
    pub fn growth(&self) -> u64 {
        self.peak().saturating_sub(self.baseline())
    }

    /// Panic if peak RSS exceeds the given budget (in KB).
    pub fn assert_peak_under(&self, budget_kb: u64) {
        let peak = self.peak();
        assert!(
            peak <= budget_kb,
            "Memory budget exceeded: peak RSS = {} KB (budget = {} KB)\nSamples:\n{}",
            peak,
            budget_kb,
            self.format_samples()
        );
    }

    /// Panic if RSS growth over baseline exceeds the given limit (in KB).
    pub fn assert_growth_under(&self, growth_limit_kb: u64) {
        let growth = self.growth();
        assert!(
            growth <= growth_limit_kb,
            "Memory growth exceeded: growth = {} KB (limit = {} KB, baseline = {} KB, peak = {} KB)\nSamples:\n{}",
            growth,
            growth_limit_kb,
            self.baseline(),
            self.peak(),
            self.format_samples()
        );
    }

    fn format_samples(&self) -> String {
        let baseline_time = self.samples.first().map(|s| s.timestamp);
        self.samples
            .iter()
            .map(|s| {
                let elapsed_ms = baseline_time
                    .map(|t| s.timestamp.duration_since(t).as_millis())
                    .unwrap_or(0);
                format!("  [+{}ms] [{}] {} KB", elapsed_ms, s.label, s.rss_kb)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Read VmRSS (in KB) from /proc/self/status.
#[cfg(target_os = "linux")]
fn read_vm_rss_kb() -> std::io::Result<u64> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let trimmed = rest.trim();
            // Format: "12345 kB"
            if let Some(kb_str) = trimmed.strip_suffix(" kB") {
                return kb_str
                    .trim()
                    .parse::<u64>()
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e));
            }
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "VmRSS not found in /proc/self/status",
    ))
}
