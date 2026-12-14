use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "stream-timestamps", about = "Reads CPAL per-stream capture and playback timestamps while outputting silence")]
struct Args {
    #[arg(long, default_value_t = 0)]
    input: usize,
    #[arg(long, default_value_t = 1)]
    output: usize,
    #[arg(long, default_value_t = 30)]
    seconds: u64,
}

#[derive(Default)]
struct Timing {
    count: AtomicU64,
    sum_ns: AtomicU64,
    min_ns: AtomicU64,
    max_ns: AtomicU64,
    zero_count: AtomicU64,
    errors: AtomicU64,
}

impl Timing {
    fn record(&self, ns: u64) {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.sum_ns.fetch_add(ns, Ordering::Relaxed);
        if ns == 0 {
            self.zero_count.fetch_add(1, Ordering::Relaxed);
        } else {
            let mut min = self.min_ns.load(Ordering::Relaxed);
            while min == 0 || ns < min {
                match self.min_ns.compare_exchange_weak(min, ns, Ordering::Relaxed, Ordering::Relaxed) {
                    Ok(_) => break,
                    Err(actual) => min = actual,
                }
            }
        }
        let mut max = self.max_ns.load(Ordering::Relaxed);
        while ns > max {
            match self.max_ns.compare_exchange_weak(max, ns, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(actual) => max = actual,
            }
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

    let in_name = input.name().unwrap_or_else(|_| "<unknown>".into());
    let out_name = output.name().unwrap_or_else(|_| "<unknown>".into());
    let in_supported = input.default_input_config().context("Cannot read input config")?;
    let out_supported = output.default_output_config().context("Cannot read output config")?;
    if in_supported.sample_format() != SampleFormat::F32 || out_supported.sample_format() != SampleFormat::F32 {
        bail!("This diagnostic currently requires F32 input and output.");
    }

    let in_rate = in_supported.sample_rate().0;
    let out_rate = out_supported.sample_rate().0;
    let in_channels = in_supported.channels() as usize;
    let out_channels = out_supported.channels() as usize;
    let in_config: StreamConfig = in_supported.into();
    let out_config: StreamConfig = out_supported.into();

    let capture_timing = Arc::new(Timing::default());
    let playback_timing = Arc::new(Timing::default());
    let capture_stats = Arc::clone(&capture_timing);
    let playback_stats = Arc::clone(&playback_timing);

    let input_stream = input.build_input_stream(
        &in_config,
        move |data: &[f32], info| {
            if in_channels == 0 || data.is_empty() { return; }
            let ts = info.timestamp();
            let capture_ns = ts.capture.as_nanos().min(u64::MAX as u128) as u64;
            let callback_ns = ts.callback.as_nanos().min(u64::MAX as u128) as u64;
            capture_stats.record(callback_ns.saturating_sub(capture_ns));
        },
        {
            let stats = Arc::clone(&capture_timing);
            move |err| {
                stats.errors.fetch_add(1, Ordering::Relaxed);
                eprintln!("Input stream error: {err}");
            }
        },
        None,
    ).context("Could not open input stream")?;

    let output_stream = output.build_output_stream(
        &out_config,
        move |data: &mut [f32], info| {
            data.fill(0.0);
            if out_channels == 0 || data.is_empty() { return; }
            let ts = info.timestamp();
            let callback_ns = ts.callback.as_nanos().min(u64::MAX as u128) as u64;
            let playback_ns = ts.playback.as_nanos().min(u64::MAX as u128) as u64;
            playback_stats.record(playback_ns.saturating_sub(callback_ns));
        },
        {
            let stats = Arc::clone(&playback_timing);
            move |err| {
                stats.errors.fetch_add(1, Ordering::Relaxed);
                eprintln!("Output stream error: {err}");
            }
        },
        None,
    ).context("Could not open output stream")?;

    println!("Input : {in_name} | {in_rate} Hz | {in_channels} channel(s)");
    println!("Output: {out_name} | {out_rate} Hz | {out_channels} channel(s)");
    println!("Running {} seconds. Output is digital silence.", args.seconds);
    println!("Reading CPAL's per-stream capture/playback timestamps; no audible signal is generated.");

    input_stream.play().context("Could not start input")?;
    output_stream.play().context("Could not start output")?;
    thread::sleep(Duration::from_secs(args.seconds));
    drop(input_stream);
    drop(output_stream);

    let report = |label: &str, stats: &Timing| {
        let count = stats.count.load(Ordering::Relaxed);
        let sum = stats.sum_ns.load(Ordering::Relaxed);
        let min = stats.min_ns.load(Ordering::Relaxed);
        let max = stats.max_ns.load(Ordering::Relaxed);
        let zero = stats.zero_count.load(Ordering::Relaxed);
        let errors = stats.errors.load(Ordering::Relaxed);
        println!("\n{label}:");
        println!("  timestamp samples: {count}");
        if count > zero {
            let valid = count - zero;
            println!("  non-zero min/mean/max: {:.3} / {:.3} / {:.3} ms",
                min as f64 / 1e6,
                sum as f64 / valid as f64 / 1e6,
                max as f64 / 1e6);
        } else {
            println!("  non-zero timestamp intervals: unavailable");
        }
        println!("  zero/equal intervals: {zero}");
        println!("  stream errors: {errors}");
    };

    println!("\nPER-STREAM DEVICE TIMESTAMP INTERVALS");
    report("Input callback minus capture timestamp", &capture_timing);
    report("Output playback timestamp minus callback", &playback_timing);
    println!("\nInterpretation:");
    println!("  These are per-stream CPAL/driver timing estimates, not a measured input-to-output round trip.");
    println!("  CPAL does not guarantee that separate stream clock origins can be subtracted.");
    println!("  This test does not measure acoustic propagation, the ear-level secondary path, or ANC performance.");
    Ok(())
}
