use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(
    name = "mic-envelope",
    about = "Timestamp-aligned microphone loudness-envelope diagnostic (not an ANC controller)"
)]
struct Args {
    /// List input devices and exit.
    #[arg(long)]
    list_devices: bool,
    /// Index of first microphone from --list-devices.
    #[arg(long)]
    input_a: Option<usize>,
    /// Index of second microphone from --list-devices.
    #[arg(long)]
    input_b: Option<usize>,
    /// Capture duration in seconds.
    #[arg(long, default_value_t = 30)]
    seconds: u64,
    /// Envelope window size in milliseconds.
    #[arg(long, default_value_t = 20)]
    window_ms: u64,
    /// Maximum relative offset to search in milliseconds.
    #[arg(long, default_value_t = 1000)]
    max_lag_ms: u64,
}

type Envelope = Arc<Mutex<Vec<(Instant, f32)>>>;

fn list_inputs(host: &cpal::Host) -> Result<()> {
    println!("Available input devices:");
    for (i, device) in host.input_devices()?.enumerate() {
        println!("  [{i}] {}", device.name().unwrap_or_else(|_| "<unknown>".into()));
    }
    Ok(())
}

fn capture_device(
    device: &cpal::Device,
    label: &'static str,
    envelope: Envelope,
    window_ms: u64,
) -> Result<(cpal::Stream, u32)> {
    let supported = device.default_input_config()
        .with_context(|| format!("Cannot read default input format for {label}"))?;
    if supported.sample_format() != SampleFormat::F32 {
        bail!("{label} uses {:?}; this diagnostic currently supports f32 input only.", supported.sample_format());
    }

    let sample_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let config: StreamConfig = supported.into();
    let frames_per_window = ((sample_rate as u64 * window_ms) / 1000).max(1) as usize;
    // Keep window accumulation state across callbacks so windows are emitted
    // even when a device callback contains less than one complete window.
    let mut sum_squares = 0.0f64;
    let mut frame_count = 0usize;
    let mut window_start: Option<Instant> = None;

    let stream = device.build_input_stream(
        &config,
        move |data: &[f32], _info| {
            if channels == 0 || data.is_empty() { return; }

            // Callback arrival is used as an approximate end-of-buffer timestamp.
            // This aligns loudness envelopes coarsely; it is NOT a sample-accurate
            // shared hardware clock and must not be used to drive ANC.
            let frames = data.len() / channels;
            let callback_end = Instant::now();
            let callback_duration = Duration::from_secs_f64(frames as f64 / sample_rate as f64);
            let callback_start = callback_end.checked_sub(callback_duration).unwrap_or(callback_end);

            let mut output = match envelope.lock() {
                Ok(v) => v,
                Err(_) => return,
            };

            for (frame_index, frame) in data.chunks(channels).enumerate() {
                let frame_time = callback_start
                    + Duration::from_secs_f64(frame_index as f64 / sample_rate as f64);
                if window_start.is_none() {
                    window_start = Some(frame_time);
                }

                let mono = frame.iter().map(|x| *x as f64).sum::<f64>() / frame.len() as f64;
                sum_squares += mono * mono;
                frame_count += 1;

                if frame_count >= frames_per_window {
                    let rms = (sum_squares / frame_count as f64).sqrt() as f32;
                    let midpoint = window_start.unwrap()
                        + Duration::from_secs_f64(frame_count as f64 / (2.0 * sample_rate as f64));
                    output.push((midpoint, rms));
                    sum_squares = 0.0;
                    frame_count = 0;
                    window_start = None;
                }
            }
        },
        move |err| eprintln!("{label} stream error: {err}"),
        None,
    ).with_context(|| format!("Cannot open {label}"))?;

    Ok((stream, sample_rate))
}

fn mean(values: &[f64]) -> f64 {
    if values.is_empty() { 0.0 } else { values.iter().sum::<f64>() / values.len() as f64 }
}

fn rms(values: &[f32]) -> f64 {
    if values.is_empty() { return 0.0; }
    (values.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / values.len() as f64).sqrt()
}

fn pearson(a: &[Option<f64>], b: &[Option<f64>], lag: isize) -> Option<(f64, usize)> {
    let mut pairs = Vec::new();
    for i in 0..b.len() {
        let ai = i as isize + lag;
        if ai < 0 || ai >= a.len() as isize { continue; }
        if let (Some(x), Some(y)) = (a[ai as usize], b[i]) {
            pairs.push((x, y));
        }
    }
    if pairs.len() < 20 { return None; }

    let ma = mean(&pairs.iter().map(|p| p.0).collect::<Vec<_>>());
    let mb = mean(&pairs.iter().map(|p| p.1).collect::<Vec<_>>());
    let mut cross = 0.0;
    let mut va = 0.0;
    let mut vb = 0.0;
    for (x, y) in &pairs {
        let dx = *x - ma;
        let dy = *y - mb;
        cross += dx * dy;
        va += dx * dx;
        vb += dy * dy;
    }
    if va <= 0.0 || vb <= 0.0 { return None; }
    Some((cross / (va * vb).sqrt(), pairs.len()))
}

fn main() -> Result<()> {
    let args = Args::parse();
    let host = cpal::default_host();
    if args.list_devices {
        return list_inputs(&host);
    }
    if args.window_ms == 0 || args.window_ms > 250 {
        bail!("--window-ms must be between 1 and 250.");
    }
    if args.seconds < 5 || args.seconds > 300 {
        bail!("--seconds must be between 5 and 300.");
    }

    let ia = args.input_a.context("Provide --input-a from --list-devices")?;
    let ib = args.input_b.context("Provide --input-b from --list-devices")?;
    if ia == ib { bail!("Choose two different input devices."); }

    let devices: Vec<cpal::Device> = host.input_devices()?.collect();
    let a_device = devices.get(ia).context("input-a index not found")?.clone();
    let b_device = devices.get(ib).context("input-b index not found")?.clone();
    let a_name = a_device.name().unwrap_or_else(|_| "<unknown>".into());
    let b_name = b_device.name().unwrap_or_else(|_| "<unknown>".into());

    let a_envelope: Envelope = Arc::new(Mutex::new(Vec::new()));
    let b_envelope: Envelope = Arc::new(Mutex::new(Vec::new()));
    let (a_stream, a_rate) = capture_device(&a_device, "Microphone A", Arc::clone(&a_envelope), args.window_ms)?;
    let (b_stream, b_rate) = capture_device(&b_device, "Microphone B", Arc::clone(&b_envelope), args.window_ms)?;

    if a_rate != b_rate {
        bail!("Input sample rates differ ({a_rate} Hz vs {b_rate} Hz). This diagnostic currently requires matching rates.");
    }

    println!("Microphone A: {a_name} ({a_rate} Hz)");
    println!("Microphone B: {b_name} ({b_rate} Hz)");
    println!("Capture: {} seconds | envelope window: {} ms", args.seconds, args.window_ms);
    println!("Play your movie at normal volume. Keep laptop, head position and EarPods microphone position as steady as practical.");
    println!("This tool stores only short-window RMS values in memory, not raw audio. Callback-arrival timestamps provide coarse envelope alignment only.");

    a_stream.play().context("Could not start microphone A")?;
    b_stream.play().context("Could not start microphone B")?;
    thread::sleep(Duration::from_secs(args.seconds));
    drop(a_stream);
    drop(b_stream);

    let a = a_envelope.lock().map_err(|_| anyhow::anyhow!("A envelope lock poisoned"))?.clone();
    let b = b_envelope.lock().map_err(|_| anyhow::anyhow!("B envelope lock poisoned"))?.clone();
    if a.len() < 20 || b.len() < 20 {
        bail!("Not enough envelope windows captured (A: {}, B: {}).", a.len(), b.len());
    }

    let origin = a.iter().chain(b.iter()).map(|p| p.0).min().unwrap();
    let bin_width = Duration::from_millis(args.window_ms);
    let total_bins = (args.seconds * 1000 / args.window_ms + 10) as usize;
    let mut a_bins = vec![None; total_bins];
    let mut b_bins = vec![None; total_bins];

    for (time, value) in &a {
        if let Some(offset) = time.checked_duration_since(origin) {
            let index = (offset.as_micros() / bin_width.as_micros()) as usize;
            if index < total_bins { a_bins[index] = Some(*value as f64); }
        }
    }
    for (time, value) in &b {
        if let Some(offset) = time.checked_duration_since(origin) {
            let index = (offset.as_micros() / bin_width.as_micros()) as usize;
            if index < total_bins { b_bins[index] = Some(*value as f64); }
        }
    }

    let a_values: Vec<f32> = a.iter().map(|p| p.1).collect();
    let b_values: Vec<f32> = b.iter().map(|p| p.1).collect();
    let max_lag_bins = (args.max_lag_ms / args.window_ms).min(500) as isize;
    let mut best: Option<(f64, isize, usize)> = None;
    for lag in -max_lag_bins..=max_lag_bins {
        if let Some((corr, count)) = pearson(&a_bins, &b_bins, lag) {
            if best.map(|v| corr.abs() > v.0.abs()).unwrap_or(true) {
                best = Some((corr, lag, count));
            }
        }
    }

    println!("\nTimestamp-aligned envelope results:");
    println!("  A windows: {} | envelope RMS: {:.6}", a.len(), rms(&a_values));
    println!("  B windows: {} | envelope RMS: {:.6}", b.len(), rms(&b_values));
    if let Some((corr, lag, pairs)) = best {
        println!("  Best absolute envelope correlation: {:.4}", corr.abs());
        println!("  Approximate envelope offset: {} ms (A index offset relative to B)", lag * args.window_ms as isize);
        println!("  Overlapping windows used: {pairs}");
    } else {
        println!("  Correlation: unavailable (insufficient overlapping non-silent windows)");
    }

    println!("\nLimitations:");
    println!("  This compares loudness envelopes, not waveform phase or acoustic pressure at the eardrum.");
    println!("  Callback-arrival timestamps are approximate and do not establish sample-accurate clock synchronisation.");
    println!("  A strong envelope correlation does not prove feedforward ANC is feasible.");
    println!("  ANC still requires secondary-path identification and independent measurement at/near the listening position.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::pearson;

    #[test]
    fn pearson_detects_identical_envelopes() {
        // pearson() deliberately requires at least 20 overlapping pairs.
        let values: Vec<Option<f64>> = (0..32)
            .map(|i| Some((i as f64 * 0.37).sin() + i as f64 * 0.11))
            .collect();
        let result = pearson(&values, &values, 0).unwrap();
        assert!((result.0 - 1.0).abs() < 1e-9);
        assert_eq!(result.1, 32);
    }
}
