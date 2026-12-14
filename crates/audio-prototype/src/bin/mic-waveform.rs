use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(
    name = "mic-waveform",
    about = "In-memory low-frequency waveform comparison for ANC feasibility research"
)]
struct Args {
    /// List input devices and exit.
    #[arg(long)]
    list_devices: bool,
    /// First microphone index from --list-devices.
    #[arg(long)]
    input_a: Option<usize>,
    /// Second microphone index from --list-devices.
    #[arg(long)]
    input_b: Option<usize>,
    /// Capture duration in seconds (5-30).
    #[arg(long, default_value_t = 15)]
    seconds: u64,
    /// Maximum lag to search in milliseconds (up to 500).
    #[arg(long, default_value_t = 250)]
    max_lag_ms: usize,
}

#[derive(Default)]
struct Capture {
    first_callback_start: Option<Instant>,
    samples: Vec<f32>,
    callback_count: usize,
    sample_rate: u32,
}

type SharedCapture = Arc<Mutex<Capture>>;

fn list_inputs(host: &cpal::Host) -> Result<()> {
    println!("Available input devices:");
    for (i, device) in host.input_devices()?.enumerate() {
        println!("  [{i}] {}", device.name().unwrap_or_else(|_| "<unknown>".into()));
    }
    Ok(())
}

fn open_capture(
    device: &cpal::Device,
    label: &'static str,
    shared: SharedCapture,
) -> Result<(cpal::Stream, u32)> {
    let supported = device.default_input_config()
        .with_context(|| format!("Cannot read default input format for {label}"))?;
    if supported.sample_format() != SampleFormat::F32 {
        bail!("{label} uses {:?}; this diagnostic currently supports f32 input only.", supported.sample_format());
    }

    let rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let config: StreamConfig = supported.into();
    let stream = device.build_input_stream(
        &config,
        move |data: &[f32], _info| {
            if channels == 0 || data.is_empty() { return; }
            let frames = data.len() / channels;
            let callback_end = Instant::now();
            let callback_duration = Duration::from_secs_f64(frames as f64 / rate as f64);
            let callback_start = callback_end.checked_sub(callback_duration).unwrap_or(callback_end);

            // Keep the raw diagnostic samples in memory only. This tool is an
            // experiment, not a real-time ANC callback or production recorder.
            if let Ok(mut capture) = shared.lock() {
                if capture.first_callback_start.is_none() {
                    capture.first_callback_start = Some(callback_start);
                    capture.sample_rate = rate;
                }
                capture.callback_count += 1;
                for frame in data.chunks(channels) {
                    let mono = frame.iter().map(|x| *x as f64).sum::<f64>() / frame.len() as f64;
                    capture.samples.push(mono as f32);
                }
            }
        },
        move |err| eprintln!("{label} stream error: {err}"),
        None,
    ).with_context(|| format!("Cannot open {label}"))?;

    Ok((stream, rate))
}

fn low_frequency_view(samples: &[f32], rate: u32) -> Vec<f64> {
    // Average blocks to produce a 1 kHz low-pass-ish diagnostic series.
    // This is intentionally a simple screening transform, not an ANC filter.
    let block = (rate / 1000).max(1) as usize;
    samples.chunks_exact(block)
        .map(|chunk| chunk.iter().map(|v| *v as f64).sum::<f64>() / chunk.len() as f64)
        .collect()
}

fn correlation_at_lag(a: &[f64], b: &[f64], lag: isize) -> Option<f64> {
    let (start_a, start_b, len) = if lag >= 0 {
        (lag as usize, 0usize, a.len().min(b.len().saturating_sub(0)).saturating_sub(lag as usize))
    } else {
        (0usize, (-lag) as usize, a.len().min(b.len()).saturating_sub((-lag) as usize))
    };
    if len < 500 { return None; }

    let xa = &a[start_a..start_a + len];
    let xb = &b[start_b..start_b + len];
    let ma = xa.iter().sum::<f64>() / len as f64;
    let mb = xb.iter().sum::<f64>() / len as f64;
    let mut cross = 0.0;
    let mut va = 0.0;
    let mut vb = 0.0;
    for i in 0..len {
        let da = xa[i] - ma;
        let db = xb[i] - mb;
        cross += da * db;
        va += da * da;
        vb += db * db;
    }
    if va <= 0.0 || vb <= 0.0 { return None; }
    Some(cross / (va * vb).sqrt())
}

fn best_lag(a: &[f64], b: &[f64], max_lag: usize) -> Option<(f64, isize)> {
    let mut best: Option<(f64, isize)> = None;
    for lag in -(max_lag as isize)..=(max_lag as isize) {
        if let Some(corr) = correlation_at_lag(a, b, lag) {
            if best.map(|v| corr.abs() > v.0.abs()).unwrap_or(true) {
                best = Some((corr, lag));
            }
        }
    }
    best
}

fn rms(values: &[f32]) -> f64 {
    if values.is_empty() { return 0.0; }
    (values.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / values.len() as f64).sqrt()
}

fn main() -> Result<()> {
    let args = Args::parse();
    let host = cpal::default_host();
    if args.list_devices { return list_inputs(&host); }
    if !(5..=30).contains(&args.seconds) { bail!("--seconds must be between 5 and 30."); }
    if args.max_lag_ms > 500 { bail!("--max-lag-ms must not exceed 500."); }

    let ia = args.input_a.context("Provide --input-a from --list-devices")?;
    let ib = args.input_b.context("Provide --input-b from --list-devices")?;
    if ia == ib { bail!("Choose two different input devices."); }

    let devices: Vec<cpal::Device> = host.input_devices()?.collect();
    let dev_a = devices.get(ia).context("input-a index not found")?.clone();
    let dev_b = devices.get(ib).context("input-b index not found")?.clone();
    let name_a = dev_a.name().unwrap_or_else(|_| "<unknown>".into());
    let name_b = dev_b.name().unwrap_or_else(|_| "<unknown>".into());

    let a_shared = Arc::new(Mutex::new(Capture::default()));
    let b_shared = Arc::new(Mutex::new(Capture::default()));
    let (stream_a, rate_a) = open_capture(&dev_a, "Microphone A", Arc::clone(&a_shared))?;
    let (stream_b, rate_b) = open_capture(&dev_b, "Microphone B", Arc::clone(&b_shared))?;
    if rate_a != rate_b {
        bail!("Input sample rates differ ({rate_a} Hz vs {rate_b} Hz). This first waveform diagnostic requires matching rates.");
    }

    println!("Microphone A: {name_a} ({rate_a} Hz)");
    println!("Microphone B: {name_b} ({rate_b} Hz)");
    println!("Capturing {} seconds. Keep the laptop and head still; play your iPad movie at normal volume.", args.seconds);
    println!("Raw samples are held in RAM only and discarded when the program exits. No audio file is written.");
    println!("Starting capture...");

    stream_a.play().context("Could not start microphone A")?;
    stream_b.play().context("Could not start microphone B")?;
    thread::sleep(Duration::from_secs(args.seconds));
    drop(stream_a);
    drop(stream_b);

    let a = a_shared.lock().map_err(|_| anyhow::anyhow!("A capture lock poisoned"))?;
    let b = b_shared.lock().map_err(|_| anyhow::anyhow!("B capture lock poisoned"))?;
    if a.samples.len() < rate_a as usize * 5 || b.samples.len() < rate_b as usize * 5 {
        bail!("Insufficient audio captured (A: {} samples, B: {}).", a.samples.len(), b.samples.len());
    }

    let start_a = a.first_callback_start.context("No callback timestamp for microphone A")?;
    let start_b = b.first_callback_start.context("No callback timestamp for microphone B")?;
    let start_delta = if start_a >= start_b {
        start_a.duration_since(start_b)
    } else {
        start_b.duration_since(start_a)
    };
    let signed_start_ms = if start_a >= start_b { start_delta.as_secs_f64() * 1000.0 } else { -start_delta.as_secs_f64() * 1000.0 };

    let a_view = low_frequency_view(&a.samples, rate_a);
    let b_view = low_frequency_view(&b.samples, rate_b);
    // Callback-time origin is only approximate. Place each decimated stream on
    // a common host-monotonic timeline, then analyse only their overlapping span.
    let offset_a = if start_a >= start_b { (start_delta.as_secs_f64() * 1000.0).round() as usize } else { 0 };
    let offset_b = if start_b >= start_a { (start_delta.as_secs_f64() * 1000.0).round() as usize } else { 0 };
    let common_start = offset_a.max(offset_b);
    let common_end = (offset_a + a_view.len()).min(offset_b + b_view.len());
    if common_end <= common_start + 2000 { bail!("Insufficient overlapping capture after approximate time alignment."); }

    let a_aligned = &a_view[common_start - offset_a..common_end - offset_a];
    let b_aligned = &b_view[common_start - offset_b..common_end - offset_b];
    let max_lag = args.max_lag_ms.min(500);
    let segment_len = (a_aligned.len().min(b_aligned.len()) / 3).min(4000);
    if segment_len < 1000 { bail!("Not enough overlap for three waveform comparison windows."); }

    println!("\nCapture summary:");
    println!("  A samples: {} | RMS: {:.6} | callbacks: {}", a.samples.len(), rms(&a.samples), a.callback_count);
    println!("  B samples: {} | RMS: {:.6} | callbacks: {}", b.samples.len(), rms(&b.samples), b.callback_count);
    println!("  Approximate callback-start difference: {signed_start_ms:.1} ms");
    println!("  Common overlap analysed: {} ms", a_aligned.len());

    println!("\nLow-frequency waveform correlation (signals averaged to 1 kHz):");
    for (label, start) in [("early", 0usize), ("middle", (a_aligned.len().saturating_sub(segment_len)) / 2), ("late", a_aligned.len().saturating_sub(segment_len))] {
        let end = start + segment_len;
        let aa = &a_aligned[start..end];
        let bb = &b_aligned[start..end];
        match best_lag(aa, bb, max_lag) {
            Some((corr, lag)) => println!("  {label}: correlation {corr:.4}, best relative lag {lag} ms"),
            None => println!("  {label}: insufficient signal variation"),
        }
    }

    println!("\nInterpretation limits:");
    println!("  This is a diagnostic low-frequency waveform comparison, not full-band coherence or an ANC controller.");
    println!("  Callback-arrival time is approximate; independent device clocks and driver buffering can still cause alignment error.");
    println!("  Correlation does not establish the reference signal's lead time relative to sound at the eardrum.");
    println!("  Do not use these results to enable anti-noise playback. Secondary-path identification and independent acoustic measurement are required.");
    Ok(())
}
