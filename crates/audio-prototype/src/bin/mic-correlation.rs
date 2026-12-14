use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "mic-correlation", about = "Compare two microphone signals for ANC reference feasibility")]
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
    #[arg(long, default_value_t = 12)]
    seconds: u64,
}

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
    samples: Arc<Mutex<Vec<f32>>>,
) -> Result<(cpal::Stream, u32)> {
    let supported = device.default_input_config()
        .with_context(|| format!("Cannot read default input format for {label}"))?;
    if supported.sample_format() != SampleFormat::F32 {
        bail!("{label} uses {:?}; this diagnostic currently supports f32 input only.", supported.sample_format());
    }

    let sample_rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let config: StreamConfig = supported.into();
    let stream = device.build_input_stream(
        &config,
        move |data: &[f32], _| {
            if channels == 0 { return; }
            let mut output = match samples.lock() {
                Ok(v) => v,
                Err(_) => return,
            };
            // Convert interleaved input to mono. Bound memory in case a stream runs long.
            for frame in data.chunks(channels) {
                let mono = frame.iter().copied().sum::<f32>() / frame.len() as f32;
                if output.len() < 2_000_000 {
                    output.push(mono);
                }
            }
        },
        move |err| eprintln!("{label} stream error: {err}"),
        None,
    ).with_context(|| format!("Cannot open {label}"))?;

    Ok((stream, sample_rate))
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() { return 0.0; }
    (samples.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / samples.len() as f64).sqrt()
}

fn max_abs_correlation(a: &[f32], b: &[f32], sample_rate: u32) -> (f64, i64) {
    // Decimate both signals for a practical lag search. This is a diagnostic
    // correlation estimate, not a calibrated acoustic transfer-function measurement.
    let step = (sample_rate / 1000).max(1) as usize;
    let a: Vec<f64> = a.iter().step_by(step).map(|v| *v as f64).collect();
    let b: Vec<f64> = b.iter().step_by(step).map(|v| *v as f64).collect();
    let n = a.len().min(b.len());
    if n < 100 { return (0.0, 0); }

    let max_lag = 250usize.min(n / 4);
    let mut best = (0.0f64, 0i64);
    for lag in -(max_lag as i64)..=(max_lag as i64) {
        let (start_a, start_b, len) = if lag >= 0 {
            (lag as usize, 0usize, n.saturating_sub(lag as usize))
        } else {
            (0usize, (-lag) as usize, n.saturating_sub((-lag) as usize))
        };
        if len < 100 { continue; }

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
        let corr = if va > 0.0 && vb > 0.0 { cross / (va * vb).sqrt() } else { 0.0 };
        if corr.abs() > best.0.abs() {
            best = (corr, lag);
        }
    }
    (best.0, best.1)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let host = cpal::default_host();
    if args.list_devices {
        return list_inputs(&host);
    }

    let ia = args.input_a.context("Provide --input-a from --list-devices")?;
    let ib = args.input_b.context("Provide --input-b from --list-devices")?;
    if ia == ib { bail!("Choose two different input devices."); }

    let devices: Vec<cpal::Device> = host.input_devices()?.collect();
    let a_device = devices.get(ia).context("input-a index not found")?.clone();
    let b_device = devices.get(ib).context("input-b index not found")?.clone();
    let a_name = a_device.name().unwrap_or_else(|_| "<unknown>".into());
    let b_name = b_device.name().unwrap_or_else(|_| "<unknown>".into());

    let a_samples = Arc::new(Mutex::new(Vec::<f32>::new()));
    let b_samples = Arc::new(Mutex::new(Vec::<f32>::new()));
    let (a_stream, a_rate) = capture_device(&a_device, "Microphone A", Arc::clone(&a_samples))?;
    let (b_stream, b_rate) = capture_device(&b_device, "Microphone B", Arc::clone(&b_samples))?;

    if a_rate != b_rate {
        bail!("Input sample rates differ ({a_rate} Hz vs {b_rate} Hz). This first diagnostic requires matching rates.");
    }

    println!("Microphone A: {a_name} ({a_rate} Hz)");
    println!("Microphone B: {b_name} ({b_rate} Hz)");
    println!("Capture duration: {} seconds", args.seconds);
    println!("During capture, keep both microphones and the noise source stationary. Play steady, moderate background noise from a separate speaker; do not use headphones at high volume.", args.seconds);

    a_stream.play().context("Could not start microphone A")?;
    b_stream.play().context("Could not start microphone B")?;
    thread::sleep(Duration::from_secs(args.seconds));
    drop(a_stream);
    drop(b_stream);

    let a = a_samples.lock().map_err(|_| anyhow::anyhow!("A buffer poisoned"))?.clone();
    let b = b_samples.lock().map_err(|_| anyhow::anyhow!("B buffer poisoned"))?.clone();

    println!("\nResults:");
    println!("  A samples: {} | RMS: {:.6}", a.len(), rms(&a));
    println!("  B samples: {} | RMS: {:.6}", b.len(), rms(&b));
    let (corr, lag_ms) = max_abs_correlation(&a, &b, a_rate);
    let lag_ms = lag_ms as f64; // correlation search is performed at approximately 1 kHz.
    println!("  Maximum absolute cross-correlation: {:.4}", corr.abs());
    println!("  Approximate relative lag at peak: {:.0} ms", lag_ms);

    println!("\nInterpretation:");
    println!("  This checks whether the two microphones observe similar time-varying sound.");
    println!("  It does NOT prove ANC is possible or measure sound pressure at the ear.");
    println!("  A separate acoustic test at/near the listening position is still required.");
    Ok(())
}
