//! Bounded feedforward FxLMS controller core.
//!
//! This is a DSP primitive, not a ready-to-run ANC system. The caller must
//! supply a synchronised reference sample and a genuine residual-error sample
//! from a microphone at/near the listening position. The secondary-path model
//! must be identified for the actual output device and acoustic geometry.
//! Do not connect this controller to live headphone output until those
//! prerequisites and an independent acoustic safety validation are satisfied.

/// Conservative, bounded feedforward filtered-x LMS controller.
pub struct FxLms {
    weights: Vec<f32>,
    reference_history: Vec<f32>,
    filtered_reference_history: Vec<f32>,
    secondary_path: Vec<f32>,
    step_size: f32,
    epsilon: f32,
    output_limit: f32,
    coefficient_limit: f32,
}

impl FxLms {
    /// Construct a controller using an identified secondary-path FIR model.
    ///
    /// The secondary path must be measured for the real output transducer and
    /// listening-position error microphone. Synthetic coefficients are not
    /// valid calibration data.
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
            step_size,
            epsilon: 1.0e-6,
            output_limit,
            coefficient_limit,
        })
    }

    /// Process one sample. The caller supplies synchronised reference and
    /// listening-position error samples. A separate safety supervisor and
    /// immediate bypass are still mandatory.
    pub fn process(&mut self, reference: f32, error: f32) -> f32 {
        if !reference.is_finite() || !error.is_finite() {
            self.reset();
            return 0.0;
        }

        self.reference_history.rotate_right(1);
        self.reference_history[0] = reference;

        let control = self.weights.iter()
            .zip(self.reference_history.iter())
            .map(|(w, x)| w * x)
            .sum::<f32>()
            .clamp(-self.output_limit, self.output_limit);

        // Filter the reference through the estimated secondary path.
        let filtered_sample = self.secondary_path.iter()
            .enumerate()
            .map(|(i, s)| s * self.reference_history.get(i).copied().unwrap_or(0.0))
            .sum::<f32>();
        self.filtered_reference_history.rotate_right(1);
        self.filtered_reference_history[0] = filtered_sample;

        let norm = self.filtered_reference_history.iter()
            .map(|x| x * x)
            .sum::<f32>() + self.epsilon;
        let delta = (-self.step_size * error / norm).clamp(-0.01, 0.01);

        for (weight, filtered) in self.weights.iter_mut()
            .zip(self.filtered_reference_history.iter())
        {
            *weight = (*weight + delta * filtered)
                .clamp(-self.coefficient_limit, self.coefficient_limit);
        }

        control
    }

    /// Clear adaptive state. The controller returns zero until it reconverges.
    pub fn reset(&mut self) {
        self.weights.fill(0.0);
        self.reference_history.fill(0.0);
        self.filtered_reference_history.fill(0.0);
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
}
