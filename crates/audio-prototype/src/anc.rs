//! Bounded, allocation-free feedforward FxLMS DSP core.
//!
//! The caller must provide sample-synchronised reference and residual-error
//! samples, plus a measured secondary-path FIR for the actual transducer and
//! listening geometry. This module is not connected to live output: the
//! runtime remains fail-closed until synchronisation, calibration and safety
//! validation are implemented.

/// Conservative feedforward filtered-x LMS controller.
pub struct FxLms {
    weights: Vec<f32>,
    reference_history: Vec<f32>,
    filtered_reference_history: Vec<f32>,
    secondary_path: Vec<f32>,
    reference_head: usize,
    filtered_head: usize,
    step_size: f32,
    epsilon: f32,
    output_limit: f32,
    coefficient_limit: f32,
}

impl FxLms {
    /// Construct a controller using an identified secondary-path FIR model.
    /// Synthetic coefficients are suitable for simulation only, never live ANC.
    pub fn new(
        filter_len: usize,
        secondary_path: Vec<f32>,
        step_size: f32,
        output_limit: f32,
        coefficient_limit: f32,
    ) -> Result<Self, &'static str> {
        if filter_len == 0 || secondary_path.is_empty() {
            return Err("filter and secondary-path lengths must be non-zero");
        }
        if !step_size.is_finite() || !(0.0..=0.1).contains(&step_size) {
            return Err("step_size must be finite and between 0 and 0.1");
        }
        if !output_limit.is_finite() || !(0.0..=0.05).contains(&output_limit) || output_limit == 0.0 {
            return Err("output_limit must be finite and between 0 and 0.05");
        }
        if !coefficient_limit.is_finite() || !(0.0..=2.0).contains(&coefficient_limit) || coefficient_limit == 0.0 {
            return Err("coefficient_limit must be finite and between 0 and 2");
        }
        if secondary_path.iter().any(|v| !v.is_finite()) {
            return Err("secondary-path coefficients must be finite");
        }

        Ok(Self {
            weights: vec![0.0; filter_len],
            reference_history: vec![0.0; filter_len],
            filtered_reference_history: vec![0.0; filter_len],
            secondary_path,
            reference_head: 0,
            filtered_head: 0,
            step_size,
            epsilon: 1.0e-6,
            output_limit,
            coefficient_limit,
        })
    }

    /// Generate one bounded control sample from the current reference.
    /// Call this before measuring the resulting residual error.
    #[inline]
    pub fn generate(&mut self, reference: f32) -> f32 {
        if !reference.is_finite() {
            self.reset();
            return 0.0;
        }

        self.reference_head = (self.reference_head + self.reference_history.len() - 1)
            % self.reference_history.len();
        self.reference_history[self.reference_head] = reference;

        let control = self.weights.iter()
            .enumerate()
            .map(|(i, weight)| weight * self.reference_history[(self.reference_head + i) % self.reference_history.len()])
            .sum::<f32>()
            .clamp(-self.output_limit, self.output_limit);

        let filtered_sample = self.secondary_path.iter()
            .enumerate()
            .map(|(i, coefficient)| {
                let sample = self.reference_history.get((self.reference_head + i) % self.reference_history.len())
                    .copied().unwrap_or(0.0);
                coefficient * sample
            })
            .sum::<f32>();

        self.filtered_head = (self.filtered_head + self.filtered_reference_history.len() - 1)
            % self.filtered_reference_history.len();
        self.filtered_reference_history[self.filtered_head] = filtered_sample;
        control
    }

    /// Adapt using the residual error caused by the most recently generated
    /// control sample. The caller must account for secondary-path delay and
    /// align the error with the corresponding filtered reference.
    #[inline]
    pub fn adapt(&mut self, error: f32) {
        if !error.is_finite() {
            self.reset();
            return;
        }

        let norm = self.filtered_reference_history.iter()
            .map(|x| x * x)
            .sum::<f32>() + self.epsilon;
        let delta = (-self.step_size * error / norm).clamp(-0.01, 0.01);

        for (i, weight) in self.weights.iter_mut().enumerate() {
            let filtered = self.filtered_reference_history[
                (self.filtered_head + i) % self.filtered_reference_history.len()
            ];
            *weight = (*weight + delta * filtered)
                .clamp(-self.coefficient_limit, self.coefficient_limit);
        }
    }

    /// Convenience operation when the supplied error is already aligned with
    /// this reference sample. For a physical secondary path with delay, use
    /// generate/adapt separately and explicitly align the delayed error.
    #[inline]
    pub fn process(&mut self, reference: f32, error: f32) -> f32 {
        let control = self.generate(reference);
        self.adapt(error);
        control
    }

    /// Process a block without allocating. Input and output lengths must match.
    /// On a size mismatch, the output is silenced and an error is returned.
    pub fn process_block(
        &mut self,
        reference: &[f32],
        error: &[f32],
        output: &mut [f32],
    ) -> Result<(), &'static str> {
        if reference.len() != error.len() || reference.len() != output.len() {
            output.fill(0.0);
            return Err("reference, error and output blocks must have equal lengths");
        }
        for ((&x, &e), y) in reference.iter().zip(error.iter()).zip(output.iter_mut()) {
            *y = self.process(x, e);
        }
        Ok(())
    }

    /// Clear adaptive state. The next output starts at zero.
    pub fn reset(&mut self) {
        self.weights.fill(0.0);
        self.reference_history.fill(0.0);
        self.filtered_reference_history.fill(0.0);
        self.reference_head = 0;
        self.filtered_head = 0;
    }

    pub fn output_limit(&self) -> f32 {
        self.output_limit
    }
}

#[cfg(test)]
mod tests {
    use super::FxLms;

    #[test]
    fn rejects_invalid_or_unbounded_configuration() {
        assert!(FxLms::new(0, vec![1.0], 0.01, 0.01, 1.0).is_err());
        assert!(FxLms::new(16, vec![1.0], 0.2, 0.01, 1.0).is_err());
        assert!(FxLms::new(16, vec![1.0], 0.01, 0.5, 1.0).is_err());
        assert!(FxLms::new(16, vec![f32::NAN], 0.01, 0.01, 1.0).is_err());
    }

    #[test]
    fn output_is_bounded_and_non_finite_inputs_fail_closed() {
        let mut controller = FxLms::new(32, vec![0.5, 0.2, -0.1], 0.05, 0.02, 1.0).unwrap();
        for n in 0..10_000 {
            let x = if n % 2 == 0 { 1.0 } else { -1.0 };
            let output = controller.process(x, x * 0.5);
            assert!(output.is_finite());
            assert!(output.abs() <= controller.output_limit());
        }
        assert_eq!(controller.process(f32::NAN, 0.0), 0.0);
        assert_eq!(controller.process(0.0, f32::INFINITY), 0.0);
    }

    #[test]
    fn block_api_fails_closed_on_mismatched_lengths() {
        let mut controller = FxLms::new(8, vec![0.5], 0.02, 0.01, 1.0).unwrap();
        let mut output = [1.0; 3];
        assert!(controller.process_block(&[0.1; 2], &[0.0; 2], &mut output).is_err());
        assert_eq!(output, [0.0; 3]);
    }

    #[test]
    fn converges_in_a_deterministic_single_tap_simulation() {
        let mut controller = FxLms::new(1, vec![0.5], 0.08, 0.04, 1.0).unwrap();
        let mut seed = 0x1234_5678u32;
        let mut residual_energy = 0.0f64;
        let mut disturbance_energy = 0.0f64;
        let mut control = 0.0f32;

        for n in 0..40_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = ((seed >> 8) as f32 / 16_777_216.0 - 0.5) * 2.0;
            let disturbance = 0.015 * x;
            control = controller.generate(x);
            let error = disturbance + 0.5 * control;
            controller.adapt(error);
            if n > 5_000 {
                residual_energy += (error as f64).powi(2);
                disturbance_energy += (disturbance as f64).powi(2);
            }
        }

        let reduction_db = 10.0 * (disturbance_energy / residual_energy).log10();
        assert!(reduction_db > 10.0, "synthetic reduction was only {reduction_db:.2} dB");
    }
}
