use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::f64::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const FREQUENCIES_HZ: [f64; 7] = [60.0, 80.0, 100.0, 120.0, 160.0, 200.0, 250.0];
const STAGE_SECONDS: u64 = 3;
const DEFAULT_OUTPUT_PEAK: f32 = 0.01;

#[derive(Debug, Parser)]
#[command(name = "earpath-calibration", about = "Low-level stepped frequency response check; not ANC")]
struct Args {
    /// EarPods inline microphone device-name substring.
    #[arg(long, default_value = "Headset")]
    input: String,
    /// EarPods output device-name substring.
    #[arg(long, default_value = "Headset")]
    output: String,
    /// List available input/output devices and exit.
    #[arg(long)]
    list_devices: bool,
    /// Test tone peak as a fraction of digital full scale (0.001 to 0.05).
    #[arg(long, default_value_t = DEFAULT_OUTPUT_PEAK)]
    level: f32,
}

fn device_name(device: &cpal::Device) -> String {
    device.name().unwrap_or_else(|_| "<unnamed>".into())
}

fn find_device(devices: Vec<cpal::Device>, needle: &str, kind: &str) -> Result<cpal::Device> {
    let needle = needle.to_lowercase();
    devices.into_iter()
        .find(|d| device_name(d).to_lowercase().contains(&needle))
        .with_context(|| format!("No {kind} device name contains '{needle}'. Use --list-devices."))
}

fn main() -> Result<()> {
    let args = Args::parse();
    if !args.level.is_finite() || !(0.001..=0.05).contains(&args.level) {
        bail!("--level must be between 0.001 and 0.05. No stream started.");
    }
    let host = cpal::default_host();
    if args.list_devices {
        println!("INPUTS:");
        for d in host.input_devices()? { println!("  {}", device_name(&d)); }
        println!("OUTPUTS:");
        for d in host.output_devices()? { println!("  {}", device_name(&d)); }
        return Ok(());
    }

    let input = find_device(host.input_devices()?.collect(), &args.input, "input")?;
    let output = find_device(host.output_devices()?.collect(), &args.output, "output")?;
    let in_name = device_name(&input);
    let out_name = device_name(&output);
    let in_supported = input.default_input_config().context("Could not read input format")?;
    let out_supported = output.default_output_config().context("Could not read output format")?;
    if in_supported.sample_format() != SampleFormat::F32 || out_supported.sample_format() != SampleFormat::F32 {
        bail!("This calibration check currently requires f32 input and output. No stream started.");
    }

    let in_rate = in_supported.sample_rate().0;
    let out_rate = out_supported.sample_rate().0;
    if in_rate != out_rate {
        bail!("Input/output rates differ ({in_rate} vs {out_rate} Hz). Use matching 48 kHz endpoints. No stream started.");
    }
    let in_channels = in_supported.channels() as usize;
    let out_channels = out_supported.channels() as usize;
    let in_config: StreamConfig = in_supported.into();
    let out_config: StreamConfig = out_supported.into();

    // Stage 0 is silence; stages 1..=N are the listed tones.
    // Atomic values are scaled by 1e9 so callback threads can publish f64 results.
    let stage = Arc::new(AtomicUsize::new(0));
    let stage_in = Arc::clone(&stage);
    let stage_out = Arc::clone(&stage);
    let running = Arc::new(AtomicBool::new(true));
    let running_out = Arc::clone(&running);
    let output_peak = args.level;
    let n_stages = FREQUENCIES_HZ.len() + 1;

    let magnitudes: Arc<Vec<AtomicU64>> =
        Arc::new((0..n_stages).map(|_| AtomicU64::new(0)).collect());
    let rms_sums: Arc<Vec<AtomicU64>> =
        Arc::new((0..n_stages).map(|_| AtomicU64::new(0)).collect());
    let frame_counts: Arc<Vec<AtomicU64>> =
        Arc::new((0..n_stages).map(|_| AtomicU64::new(0)).collect());
    let magnitudes_in = Arc::clone(&magnitudes);
    let rms_sums_in = Arc::clone(&rms_sums);
    let frame_counts_in = Arc::clone(&frame_counts);

    println!("EARPODS STEPPED FREQUENCY RESPONSE CHECK");
    println!("Input:  {in_name} ({in_rate} Hz, {in_channels} ch)");
    println!("Output: {out_name} ({out_rate} Hz, {out_channels} ch)");
    println!("Output peak: {output_peak:.4} digital full scale (not an SPL calibration)");
    println!("One silent baseline followed by {} tones, {} seconds each.", FREQUENCIES_HZ.len(), STAGE_SECONDS);
    println!("This is a low-level test signal, NOT anti-noise or ANC.");
    println!("Wear EarPods normally. Hold the inline microphone consistently near the ear, outside the ear canal.");
    println!("Keep Windows volume at your already-tested setting; do not raise it. Stop if uncomfortable.");

    let input_stream = input.build_input_stream(
        &in_config,
        {
            let mut active_stage = usize::MAX;
            let mut sample_index: u64 = 0;
            let mut accum_i = 0.0f64;
            let mut accum_q = 0.0f64;
            let mut window_sum = 0.0f64;
            let mut square_sum = 0.0f64;
            let mut frames_seen: u64 = 0;

            move |data: &[f32], _| {
                if data.is_empty() || in_channels == 0 { return; }
                let index = stage_in.load(Ordering::Relaxed);
                if index >= n_stages {
                    if active_stage > 0 && active_stage < n_stages && frames_seen > 0 {
                        let amplitude = 2.0 * (accum_i * accum_i + accum_q * accum_q).sqrt()
                            / window_sum.max(1.0);
                        magnitudes_in[active_stage].store((amplitude * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    }
                    active_stage = index;
                    return;
                }

                if index != active_stage {
                    if active_stage < n_stages && frames_seen > 0 && active_stage > 0 {
                        let amplitude = 2.0 * (accum_i * accum_i + accum_q * accum_q).sqrt()
                            / window_sum.max(1.0);
                        magnitudes_in[active_stage].store((amplitude * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    }
                    active_stage = index;
                    sample_index = 0;
                    accum_i = 0.0;
                    accum_q = 0.0;
                    window_sum = 0.0;
                    square_sum = 0.0;
                    frames_seen = 0;
                }

                let frequency = if index == 0 { 100.0 } else { FREQUENCIES_HZ[index - 1] };
                let total_samples = (STAGE_SECONDS * in_rate as u64).max(2) as f64;
                for frame in data.chunks(in_channels) {
                    let mono = frame.iter().map(|v| *v as f64).sum::<f64>() / frame.len() as f64;
                    square_sum += mono * mono;
                    if index > 0 {
                        let pos = sample_index as f64;
                        let window = 0.5 - 0.5 * (TAU * pos / (total_samples - 1.0)).cos();
                        let angle = TAU * frequency * pos / in_rate as f64;
                        accum_i += mono * window * angle.cos();
                        accum_q += mono * window * angle.sin();
                        window_sum += window;
                    }
                    sample_index += 1;
                    frames_seen += 1;
                }

                if frames_seen > 0 {
                    rms_sums_in[index].store((square_sum * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    frame_counts_in[index].store(frames_seen * 1_000_000_000, Ordering::Relaxed);
                }
            }
        },
        |err| eprintln!("Input stream error: {err}"),
        None,
    ).context("Could not create input stream")?;

    let output_stream = output.build_output_stream(
        &out_config,
        {
            let mut active_stage = usize::MAX;
            let mut phase = 0.0f64;
            move |data: &mut [f32], _| {
                if !running_out.load(Ordering::Relaxed) {
                    data.fill(0.0);
                    return;
                }
                let index = stage_out.load(Ordering::Relaxed);
                if index == 0 || index >= n_stages {
                    data.fill(0.0);
                    active_stage = index;
                    return;
                }
                if index != active_stage {
                    phase = 0.0;
                    active_stage = index;
                }
                let frequency = FREQUENCIES_HZ[index - 1];
                let increment = TAU * frequency / out_rate as f64;
                for frame in data.chunks_mut(out_channels) {
                    let sample = phase.sin() as f32 * output_peak;
                    for channel in frame.iter_mut() { *channel = sample; }
                    phase = (phase + increment) % TAU;
                }
            }
        },
        |err| eprintln!("Output stream error: {err}"),
        None,
    ).context("Could not create output stream")?;

    input_stream.play().context("Could not start input stream")?;
    output_stream.play().context("Could not start output stream")?;

    let start = Instant::now();
    stage.store(0, Ordering::Release);
    println!("Baseline: silence");
    thread::sleep(Duration::from_secs(STAGE_SECONDS));
    for (i, frequency) in FREQUENCIES_HZ.iter().enumerate() {
        let index = i + 1;
        stage.store(index, Ordering::Release);
        println!("Test tone: {frequency:.0} Hz");
        thread::sleep(Duration::from_secs(STAGE_SECONDS));
    }
    stage.store(n_stages, Ordering::Release);
    running.store(false, Ordering::Release);
    drop(output_stream);
    drop(input_stream);

    println!("\nFREQUENCY RESPONSE SUMMARY");
    println!("Frequency | Mic tone amplitude | Broadband RMS | Frames");
    for (i, frequency) in FREQUENCIES_HZ.iter().enumerate() {
        let index = i + 1;
        let amp = magnitudes[index].load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
        let sum = rms_sums[index].load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
        let frames = frame_counts[index].load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
        let rms = if frames > 0.0 { (sum / frames).sqrt() } else { 0.0 };
        println!("{:>8.0} Hz | {:>18.7} | {:>13.7} | {}", frequency, amp, rms, frames as u64);
    }
    let base_sum = rms_sums[0].load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let base_frames = frame_counts[0].load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let base_rms = if base_frames > 0.0 { (base_sum / base_frames).sqrt() } else { 0.0 };
    println!("Silent baseline broadband RMS: {:.7} ({} frames)", base_rms, base_frames as u64);
    println!("Elapsed: {:.1}s", start.elapsed().as_secs_f64());
    println!("LIMITATIONS: This reports per-frequency microphone amplitude only. It does NOT measure output-to-input phase, calibrated SPL, or a complete secondary-path FIR. Do not treat it as ANC validation.");
    Ok(())
}
