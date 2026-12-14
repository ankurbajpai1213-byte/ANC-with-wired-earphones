use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(name = "duplex-check", about = "Safely checks simultaneous microphone capture and silent headphone playback")]
struct Args {
    /// Input device index from audio-devices.
    #[arg(long, default_value_t = 0)]
    input: usize,
    /// Output device index from audio-devices.
    #[arg(long, default_value_t = 1)]
    output: usize,
    /// Test duration in seconds (5-120).
    #[arg(long, default_value_t = 30)]
    seconds: u64,
}

#[derive(Default)]
struct Stats {
    callbacks: AtomicU64,
    frames: AtomicU64,
    first_callback_ns: AtomicU64,
    last_callback_ns: AtomicU64,
    max_callback_gap_ns: AtomicU64,
    sum_sq_scaled: AtomicU64,
    samples: AtomicU64,
    errors: AtomicU64,
}

impl Stats {
    fn callback(&self, origin: Instant, frame_count: usize) {
        let now = origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        if self.callbacks.fetch_add(1, Ordering::Relaxed) == 0 {
            self.first_callback_ns.store(now, Ordering::Relaxed);
        }
        let previous = self.last_callback_ns.swap(now, Ordering::Relaxed);
        if previous != 0 {
            update_max(&self.max_callback_gap_ns, now.saturating_sub(previous));
        }
        self.frames.fetch_add(frame_count as u64, Ordering::Relaxed);
    }
}

fn update_max(target: &AtomicU64, value: u64) {
    let mut current = target.load(Ordering::Relaxed);
    while value > current {
        match target.compare_exchange_weak(current, value, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    if !(5..=120).contains(&args.seconds) {
        bail!("--seconds must be between 5 and 120.");
    }

    let host = cpal::default_host();
    let inputs: Vec<cpal::Device> = host.input_devices()?.collect();
    let outputs: Vec<cpal::Device> = host.output_devices()?.collect();
    let input = inputs.get(args.input).context("Input index not found; run audio-devices first")?.clone();
    let output = outputs.get(args.output).context("Output index not found; run audio-devices first")?.clone();

    let input_name = input.name().unwrap_or_else(|_| "<unknown>".into());
    let output_name = output.name().unwrap_or_else(|_| "<unknown>".into());
    let input_supported = input.default_input_config().context("Cannot read input default config")?;
    let output_supported = output.default_output_config().context("Cannot read output default config")?;

    if input_supported.sample_format() != SampleFormat::F32 {
        bail!("Input format {:?} is not supported by this diagnostic; expected F32.", input_supported.sample_format());
    }
    if output_supported.sample_format() != SampleFormat::F32 {
        bail!("Output format {:?} is not supported by this diagnostic; expected F32.", output_supported.sample_format());
    }

    let input_rate = input_supported.sample_rate().0;
    let output_rate = output_supported.sample_rate().0;
    let input_channels = input_supported.channels() as usize;
    let output_channels = output_supported.channels() as usize;
    let input_config: StreamConfig = input_supported.into();
    let output_config: StreamConfig = output_supported.into();

    let input_stats = Arc::new(Stats::default());
    let output_stats = Arc::new(Stats::default());
    let input_for_callback = Arc::clone(&input_stats);
    let output_for_callback = Arc::clone(&output_stats);
    let origin = Instant::now();
    let input_origin = origin;
    let output_origin = origin;

    let input_stream = input.build_input_stream(
        &input_config,
        move |data: &[f32], _info| {
            if input_channels == 0 { return; }
            let frames = data.len() / input_channels;
            input_for_callback.callback(input_origin, frames);
            for frame in data.chunks(input_channels) {
                let mono = frame.iter().map(|v| *v as f64).sum::<f64>() / frame.len() as f64;
                let scaled = (mono * mono * 1_000_000_000.0).round() as u64;
                input_for_callback.sum_sq_scaled.fetch_add(scaled, Ordering::Relaxed);
                input_for_callback.samples.fetch_add(1, Ordering::Relaxed);
            }
        },
        {
            let stats = Arc::clone(&input_stats);
            move |err| {
                stats.errors.fetch_add(1, Ordering::Relaxed);
                eprintln!("Input stream error: {err}");
            }
        },
        None,
    ).context("Could not open input stream")?;

    let output_stream = output.build_output_stream(
        &output_config,
        move |data: &mut [f32], _info| {
            data.fill(0.0); // Silent output: no probe tone or anti-noise is played.
            if output_channels > 0 {
                output_for_callback.callback(output_origin, data.len() / output_channels);
            }
        },
        {
            let stats = Arc::clone(&output_stats);
            move |err| {
                stats.errors.fetch_add(1, Ordering::Relaxed);
                eprintln!("Output stream error: {err}");
            }
        },
        None,
    ).context("Could not open output stream")?;

    println!("Input : {input_name} | {input_rate} Hz | {input_channels} channel(s)");
    println!("Output: {output_name} | {output_rate} Hz | {output_channels} channel(s)");
    println!("Duration: {} seconds", args.seconds);
    println!("Output is digital silence. No test tone, anti-noise or audio file is generated.");
    println!("Starting simultaneous input capture and silent output stream...");

    input_stream.play().context("Could not start input stream")?;
    output_stream.play().context("Could not start output stream")?;
    thread::sleep(Duration::from_secs(args.seconds));
    drop(input_stream);
    drop(output_stream);

    let print_stats = |label: &str, stats: &Stats, rate: u32| {
        let callbacks = stats.callbacks.load(Ordering::Relaxed);
        let frames = stats.frames.load(Ordering::Relaxed);
        let first = stats.first_callback_ns.load(Ordering::Relaxed);
        let last = stats.last_callback_ns.load(Ordering::Relaxed);
        let max_gap = stats.max_callback_gap_ns.load(Ordering::Relaxed);
        let errors = stats.errors.load(Ordering::Relaxed);
        let elapsed = last.saturating_sub(first);
        let avg_gap_ms = if callbacks > 1 { elapsed as f64 / (callbacks - 1) as f64 / 1_000_000.0 } else { 0.0 };
        println!("\n{label}:");
        println!("  callbacks: {callbacks}");
        println!("  frames delivered: {frames}");
        println!("  average callback interval: {avg_gap_ms:.3} ms");
        println!("  maximum callback interval: {:.3} ms", max_gap as f64 / 1_000_000.0);
        println!("  callback frame-rate estimate: {:.1} Hz", if elapsed > 0 { frames as f64 * 1_000_000_000.0 / elapsed as f64 } else { 0.0 });
        println!("  stream errors: {errors}");
        if label == "Input" {
            let samples = stats.samples.load(Ordering::Relaxed);
            let sum_sq = stats.sum_sq_scaled.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
            let rms = if samples > 0 { (sum_sq / samples as f64).sqrt() } else { 0.0 };
            println!("  captured mono samples: {samples} at {rate} Hz");
            println!("  input RMS (digital full-scale units): {rms:.6}");
        }
    };

    println!("\nRESULTS");
    print_stats("Input", &input_stats, input_rate);
    print_stats("Output", &output_stats, output_rate);
    println!("\nLimitations:");
    println!("  Callback intervals describe application callback scheduling, not hardware presentation/capture timestamps.");
    println!("  This test does not measure round-trip latency, acoustic delay, secondary path or ANC feasibility.");
    println!("  Output was silent; no audio was emitted through the selected output.");
    Ok(())
}
