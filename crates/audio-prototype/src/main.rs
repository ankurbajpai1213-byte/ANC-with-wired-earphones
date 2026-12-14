use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "audio-prototype", about = "Local audio device and conservative masking prototype")]
struct Args {
    /// List available input and output devices, then exit.
    #[arg(long)]
    list_devices: bool,

    /// Digital output amplitude (0.0 to 0.05). Start low.
    #[arg(long, default_value_t = 0.015, value_parser = clap::value_parser!(f32))]
    level: f32,
}

struct BrownNoise {
    state: u32,
    brown: f32,
}

impl BrownNoise {
    fn new() -> Self {
        Self {
            state: 0xA341_316C,
            brown: 0.0,
        }
    }

    fn next_sample(&mut self) -> f32 {
        // Xorshift32 pseudo-random white-noise source.
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;

        let white = ((self.state as f32 / u32::MAX as f32) * 2.0) - 1.0;
        self.brown = (self.brown + white * 0.025) * 0.999;
        self.brown = self.brown.clamp(-1.0, 1.0);
        self.brown
    }
}

fn print_devices(host: &cpal::Host) -> Result<()> {
    println!("Input devices:");
    for (index, device) in host.input_devices()?.enumerate() {
        let name = device.name().unwrap_or_else(|_| "<unknown>".to_string());
        println!("  [{index}] {name}");
    }

    println!("\nOutput devices:");
    for (index, device) in host.output_devices()?.enumerate() {
        let name = device.name().unwrap_or_else(|_| "<unknown>".to_string());
        println!("  [{index}] {name}");
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse();
    let host = cpal::default_host();

    if args.list_devices {
        return print_devices(&host);
    }

    if !args.level.is_finite() || !(0.0..=0.05).contains(&args.level) {
        bail!("Output level must be between 0.0 and 0.05.");
    }

    let input_device = host.default_input_device()
        .context("No default microphone found. Connect or enable a microphone.")?;
    let output_device = host.default_output_device()
        .context("No default output device found. Connect earphones or speakers.")?;

    println!("Input: {}", input_device.name().unwrap_or_else(|_| "<unknown>".into()));
    println!("Output: {}", output_device.name().unwrap_or_else(|_| "<unknown>".into()));
    println!("Mode: brown-noise masking (NOT active noise cancellation)");
    println!("Digital output level: {:.3}. Start with a low system volume. Press Ctrl+C to stop.\n", args.level);

    let input_supported = input_device.default_input_config()
        .context("Could not read default microphone configuration")?;
    let output_supported = output_device.default_output_config()
        .context("Could not read default output configuration")?;

    if input_supported.sample_format() != SampleFormat::F32 {
        bail!("Default microphone format is {:?}; this first prototype currently supports f32 input only.", input_supported.sample_format());
    }
    if output_supported.sample_format() != SampleFormat::F32 {
        bail!("Default output format is {:?}; this first prototype currently supports f32 output only.", output_supported.sample_format());
    }

    let input_config: StreamConfig = input_supported.into();
    let output_config: StreamConfig = output_supported.into();

    let input_level = Arc::new(AtomicU32::new(0));
    let input_level_for_callback = Arc::clone(&input_level);

    let input_stream = input_device.build_input_stream(
        &input_config,
        move |data: &[f32], _| {
            if data.is_empty() {
                return;
            }
            let sum_squares: f64 = data.iter().map(|sample| (*sample as f64) * (*sample as f64)).sum();
            let rms = (sum_squares / data.len() as f64).sqrt() as f32;
            input_level_for_callback.store(rms.to_bits(), Ordering::Relaxed);
        },
        move |err| eprintln!("Microphone stream error: {err}"),
        None,
    ).context("Failed to create microphone capture stream")?;

    let level = args.level;
    let mut noise = BrownNoise::new();
    let output_stream = output_device.build_output_stream(
        &output_config,
        move |data: &mut [f32], _| {
            // The generator state persists between callbacks to avoid repeating blocks.
            // This signal is masking audio only; it is not an inverse of microphone audio.
            for sample in data.iter_mut() {
                *sample = noise.next_sample() * level;
            }
        },
        move |err| eprintln!("Output stream error: {err}"),
        None,
    ).context("Failed to create audio output stream")?;

    input_stream.play().context("Could not start microphone stream")?;
    output_stream.play().context("Could not start output stream")?;

    loop {
        thread::sleep(Duration::from_secs(1));
        let rms = f32::from_bits(input_level.load(Ordering::Relaxed));
        println!("Microphone RMS: {:.5}", rms);
    }
}

#[cfg(test)]
mod tests {
    use super::BrownNoise;

    #[test]
    fn brown_noise_samples_are_finite_and_bounded() {
        let mut noise = BrownNoise::new();
        for _ in 0..100_000 {
            let sample = noise.next_sample();
            assert!(sample.is_finite());
            assert!((-1.0..=1.0).contains(&sample));
        }
    }

    #[test]
    fn brown_noise_generator_advances_between_samples() {
        let mut noise = BrownNoise::new();
        let first = noise.next_sample();
        let second = noise.next_sample();
        assert_ne!(first, second);
    }
}
