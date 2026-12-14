//! Callback-clock diagnostics for independently opened audio endpoints.
//!
//! These estimates describe callback delivery cadence against the host monotonic
//! clock. They are NOT sample-accurate capture timestamps and must not be used
//! as an ANC alignment or acoustic-latency measurement.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockRate {
    pub frames: u64,
    pub elapsed: Duration,
    pub estimated_hz: f64,
    pub drift_ppm: f64,
}

/// Estimate effective callback delivery rate from cumulative frames and host time.
pub fn estimate_callback_rate(frames: u64, elapsed: Duration, nominal_hz: u32) -> Option<ClockRate> {
    if frames == 0 || elapsed.is_zero() || nominal_hz == 0 {
        return None;
    }
    let seconds = elapsed.as_secs_f64();
    let estimated_hz = frames as f64 / seconds;
    let drift_ppm = (estimated_hz / nominal_hz as f64 - 1.0) * 1_000_000.0;
    if !estimated_hz.is_finite() || !drift_ppm.is_finite() {
        return None;
    }
    Some(ClockRate { frames, elapsed, estimated_hz, drift_ppm })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_nominal_callback_rate() {
        let rate = estimate_callback_rate(480_000, Duration::from_secs(10), 48_000).unwrap();
        assert!((rate.estimated_hz - 48_000.0).abs() < 0.001);
        assert!(rate.drift_ppm.abs() < 0.1);
    }

    #[test]
    fn reports_callback_rate_drift() {
        let rate = estimate_callback_rate(480_480, Duration::from_secs(10), 48_000).unwrap();
        assert!((rate.drift_ppm - 1_000.0).abs() < 0.1);
    }

    #[test]
    fn rejects_missing_or_invalid_observations() {
        assert!(estimate_callback_rate(0, Duration::from_secs(1), 48_000).is_none());
        assert!(estimate_callback_rate(48_000, Duration::ZERO, 48_000).is_none());
        assert!(estimate_callback_rate(48_000, Duration::from_secs(1), 0).is_none());
    }
}
