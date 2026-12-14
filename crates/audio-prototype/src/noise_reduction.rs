//! Real-time, causal software noise-reduction primitives.
//!
//! This module processes a microphone signal for monitoring/communications.
//! It cannot cancel sound physically in the room or remove noise from arbitrary
//! system playback. It is intentionally distinct from acoustic ANC.

/// Lightweight adaptive tonal-noise estimator/subtractor.
///
/// Tracks a small bank of sinusoidal components with quadrature adaptive
/// coefficients and subtracts only the estimated tonal component from the
/// supplied microphone signal. Intended for steady electrical/engine hum
/// experiments; it does not remove broadband noise, speech or transients.
pub struct TonalReducer {
    frequencies_hz: Vec<f32>,
    sample_rate_hz: f32,
    phase: Vec<f32>,
    phase_step: Vec<f32>,
    coeff_i: Vec<f32>,
    coeff_q: Vec<f32>,
    adaptation: f32,
    estimate_limit: f32,
    enabled: bool,
}

impl TonalReducer {
    pub fn new(
        frequencies_hz: Vec<f32>,
        sample_rate_hz: f32,
        adaptation: f32,
        estimate_limit: f32,
    ) -> Result<Self, &'static str> {
        if frequencies_hz.is_empty() || !sample_rate_hz.is_finite() || sample_rate_hz <= 0.0 {
            return Err("frequency bank and positive sample rate are required");
        }
        if frequencies_hz.iter().any(|f| !f.is_finite() || *f <= 0.0 || *f >= sample_rate_hz * 0.5) {
            return Err("all frequencies must be finite and below Nyquist");
        }
        if !adaptation.is_finite() || !(0.0..=0.01).contains(&adaptation) || adaptation == 0.0 {
            return Err("adaptation must be between 0 and 0.01");
        }
        if !estimate_limit.is_finite() || !(0.0..=0.05).contains(&estimate_limit) || estimate_limit == 0.0 {
            return Err("estimate limit must be between 0 and 0.05");
        }

        let phase_step = frequencies_hz.iter()
            .map(|f| std::f32::consts::TAU * *f / sample_rate_hz)
            .collect();

        let n = frequencies_hz.len();
        Ok(Self {
            frequencies_hz,
            sample_rate_hz,
            phase: vec![0.0; n],
            phase_step,
            coeff_i: vec![0.0; n],
            coeff_q: vec![0.0; n],
            adaptation,
            estimate_limit,
            enabled: false,
        })
    }

    /// Enable/disable adaptation and subtraction. Disabled output is unchanged input.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.reset();
        }
    }

    pub fn is_enabled(&self) -> bool { self.enabled }

    /// Process one mono sample. Callbacks should own a persistent instance.
    #[inline]
    pub fn process_sample(&mut self, input: f32) -> f32 {
        if !input.is_finite() {
            self.reset();
            return 0.0;
        }
        if !self.enabled { return input; }

        let mut estimate = 0.0f32;
        let mut basis_energy = 0.0f32;
        for i in 0..self.phase.len() {
            let c = self.phase[i].cos();
            let s = self.phase[i].sin();
            estimate += self.coeff_i[i] * c + self.coeff_q[i] * s;
            basis_energy += c * c + s * s;

            // Tiny bounded LMS update for this known sinusoidal basis.
            self.coeff_i[i] = (self.coeff_i[i] + self.adaptation * input * c)
                .clamp(-self.estimate_limit, self.estimate_limit);
            self.coeff_q[i] = (self.coeff_q[i] + self.adaptation * input * s)
                .clamp(-self.estimate_limit, self.estimate_limit);
            self.phase[i] = (self.phase[i] + self.phase_step[i]) % std::f32::consts::TAU;
        }

        let normalised = if basis_energy > 0.0 { estimate } else { 0.0 };
        (input - normalised).clamp(-1.0, 1.0)
    }

    pub fn process_block(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), &'static str> {
        if input.len() != output.len() {
            output.fill(0.0);
            return Err("input and output blocks must have equal lengths");
        }
        for (&x, y) in input.iter().zip(output.iter_mut()) {
            *y = self.process_sample(x);
        }
        Ok(())
    }

    pub fn reset(&mut self) {
        self.phase.fill(0.0);
        self.coeff_i.fill(0.0);
        self.coeff_q.fill(0.0);
    }

    pub fn sample_rate_hz(&self) -> f32 { self.sample_rate_hz }
    pub fn frequencies_hz(&self) -> &[f32] { &self.frequencies_hz }
}

#[cfg(test)]
mod tests {
    use super::TonalReducer;

    #[test]
    fn disabled_mode_is_transparent() {
        let mut r = TonalReducer::new(vec![100.0], 48_000.0, 0.0001, 0.02).unwrap();
        assert_eq!(r.process_sample(0.25), 0.25);
    }

    #[test]
    fn rejects_invalid_frequency_and_limits() {
        assert!(TonalReducer::new(vec![0.0], 48_000.0, 0.001, 0.02).is_err());
        assert!(TonalReducer::new(vec![24_000.0], 48_000.0, 0.001, 0.02).is_err());
        assert!(TonalReducer::new(vec![100.0], 48_000.0, 0.1, 0.02).is_err());
    }

    #[test]
    fn processes_tone_without_non_finite_output() {
        let mut r = TonalReducer::new(vec![100.0], 48_000.0, 0.00005, 0.02).unwrap();
        r.set_enabled(true);
        let mut energy = 0.0f64;
        for n in 0..48_000 {
            let x = 0.01 * (std::f32::consts::TAU * 100.0 * n as f32 / 48_000.0).sin();
            let y = r.process_sample(x);
            assert!(y.is_finite());
            energy += (y as f64).powi(2);
        }
        assert!(energy.is_finite());
    }

    #[test]
    fn invalid_input_resets_and_returns_silence() {
        let mut r = TonalReducer::new(vec![100.0], 48_000.0, 0.00005, 0.02).unwrap();
        r.set_enabled(true);
        assert_eq!(r.process_sample(f32::NAN), 0.0);
    }
}
