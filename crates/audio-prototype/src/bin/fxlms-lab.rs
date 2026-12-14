//! Offline FxLMS laboratory simulation.
//!
//! This program uses synthetic signals only. It does not open audio devices,
//! record a microphone, or play sound. It validates the adaptive-filter
//! mathematics before any live anti-noise output is considered.

const FILTER_LEN: usize = 64;
const SAMPLE_COUNT: usize = 120_000;

#[derive(Clone)]
struct Fir {
    taps: Vec<f32>,
}

impl Fir {
    fn process(&self, input: &[f32]) -> Vec<f32> {
        let mut output = vec![0.0; input.len()];
        for n in 0..input.len() {
            let mut sum = 0.0;
            for (k, tap) in self.taps.iter().enumerate() {
                if n >= k {
                    sum += tap * input[n - k];
                }
            }
            output[n] = sum;
        }
        output
    }
}

fn rms(samples: &[f32]) -> f32 {
    let start = samples.len() / 2;
    let slice = &samples[start..];
    (slice.iter().map(|v| v * v).sum::<f32>() / slice.len() as f32).sqrt()
}

fn run_simulation() -> (f32, f32) {
    // Deterministic pseudo-random reference signal.
    let mut state: u32 = 0x1234_5678;
    let mut reference = vec![0.0_f32; SAMPLE_COUNT];
    for value in &mut reference {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *value = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
    }

    // Synthetic acoustic paths. These are illustrative only, not EarPods data.
    let primary = Fir {
        taps: vec![0.0, 0.72, 0.18, -0.08, 0.04, 0.02],
    };
    let secondary = Fir {
        taps: vec![0.0, 0.55, 0.22, -0.10, 0.05],
    };
    let secondary_estimate = secondary.clone();

    let disturbance = primary.process(&reference);
    let filtered_reference = secondary_estimate.process(&reference);

    let mut weights = vec![0.0_f32; FILTER_LEN];
    let mut ref_history = vec![0.0_f32; FILTER_LEN];
    let mut filtered_history = vec![0.0_f32; FILTER_LEN];
    let mut output_history = vec![0.0_f32; secondary.taps.len()];
    let mut errors = vec![0.0_f32; SAMPLE_COUNT];

    // Normalized FxLMS step size. A deliberately conservative bounded update.
    let mu = 0.08_f32;
    let epsilon = 1.0e-6_f32;

    for n in 0..SAMPLE_COUNT {
        ref_history.rotate_right(1);
        ref_history[0] = reference[n];
        filtered_history.rotate_right(1);
        filtered_history[0] = filtered_reference[n];

        let control = weights
            .iter()
            .zip(ref_history.iter())
            .map(|(w, x)| w * x)
            .sum::<f32>()
            .clamp(-2.0, 2.0);

        output_history.rotate_right(1);
        output_history[0] = control;

        let anti_noise = secondary
            .taps
            .iter()
            .zip(output_history.iter())
            .map(|(s, y)| s * y)
            .sum::<f32>();

        let error = disturbance[n] + anti_noise;
        errors[n] = error;

        let norm = filtered_history.iter().map(|x| x * x).sum::<f32>() + epsilon;
        let step = (-mu * error / norm).clamp(-0.05, 0.05);

        for (weight, filtered_sample) in weights.iter_mut().zip(filtered_history.iter()) {
            *weight = (*weight + step * filtered_sample).clamp(-2.0, 2.0);
        }
    }

    (rms(&disturbance), rms(&errors))
}

fn main() {
    let (before, after) = run_simulation();
    let reduction_db = 20.0 * (before / after.max(1.0e-12)).log10();

    println!("FxLMS OFFLINE LAB SIMULATION");
    println!("Input: synthetic reference and synthetic acoustic paths");
    println!("Audio devices opened: no");
    println!("Microphone recorded: no");
    println!("Sound played: no");
    println!("Reference disturbance RMS: {before:.6}");
    println!("Residual error RMS:        {after:.6}");
    println!("Simulated reduction:       {reduction_db:.2} dB");
    println!();
    println!("This validates only a synthetic DSP experiment.");
    println!("It does NOT demonstrate ANC performance with a laptop, microphone, or EarPods.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fxlms_reduces_error_in_the_synthetic_case() {
        let (before, after) = run_simulation();
        assert!(before.is_finite() && after.is_finite());
        assert!(after < before * 0.5, "expected meaningful synthetic convergence: before={before}, after={after}");
    }
}
