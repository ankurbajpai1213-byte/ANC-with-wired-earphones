use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const TEST_HZ: f32 = 100.0;
const STAGE_SECONDS: u64 = 3;
const DEFAULT_OUTPUT_PEAK: f32 = 0.01;

#[derive(Debug, Parser)]
#[command(name = "earpath-calibration", about = "Low-level stepped-tone acoustic response check; not ANC")]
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

fn name(device: &cpal::Device) -> String {
    device.name().unwrap_or_else(|_| "<unnamed>".into())
}

fn find(devices: Vec<cpal::Device>, needle: &str, kind: &str) -> Result<cpal::Device> {
    let needle = needle.to_lowercase();
    devices.into_iter()
        .find(|d| name(d).to_lowercase().contains(&needle))
        .with_context(|| format!("No {kind} device name contains '{needle}'. Use --list-devices."))
}

fn main() -> Result<()> {
    let args = Args::parse();
    let host = cpal::default_host();
    if !args.level.is_finite() || !(0.001..=0.05).contains(&args.level) {
        bail!("--level must be between 0.001 and 0.05. No stream started.");
    }
    let output_peak = args.level;
    if args.list_devices {
        println!("INPUTS:");
        for d in host.input_devices()? { println!("  {}", name(&d)); }
        println!("OUTPUTS:");
        for d in host.output_devices()? { println!("  {}", name(&d)); }
        return Ok(());
    }

    let input = find(host.input_devices()?.collect(), &args.input, "input")?;
    let output = find(host.output_devices()?.collect(), &args.output, "output")?;
    let in_name = name(&input);
    let out_name = name(&output);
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

    let stage = Arc::new(AtomicUsize::new(0));
    let stage_in = Arc::clone(&stage);
    let stage_out = Arc::clone(&stage);
    let running = Arc::new(AtomicBool::new(true));
    let running_out = Arc::clone(&running);
    let phase = Arc::new(AtomicU64::new(0));
    let phase_out = Arc::clone(&phase);
    let tone_sum = Arc::new(AtomicU64::new(0));
    let tone_count = Arc::new(AtomicU64::new(0));
    let tone_sum_in = Arc::clone(&tone_sum);
    let tone_count_in = Arc::clone(&tone_count);
    let baseline_sum = Arc::new(AtomicU64::new(0));
    let baseline_count = Arc::new(AtomicU64::new(0));
    let baseline_sum_in = Arc::clone(&baseline_sum);
    let baseline_count_in = Arc::clone(&baseline_count);
    let baseline_bin = Arc::new(AtomicU64::new(0));
    let tone_bin = Arc::new(AtomicU64::new(0));
    let baseline_bin_in = Arc::clone(&baseline_bin);
    let tone_bin_in = Arc::clone(&tone_bin);

    println!("EARPODS ACOUSTIC RESPONSE CHECK");
    println!("Input:  {in_name} ({in_rate} Hz, {in_channels} ch)");
    println!("Output: {out_name} ({out_rate} Hz, {out_channels} ch)");
    println!("Output peak: {output_peak:.4} digital full scale (not an SPL calibration)");
    println!("One silent baseline, then one {TEST_HZ:.0} Hz tone for {STAGE_SECONDS} seconds.");
    println!("This is a deliberately audible signal check, NOT anti-noise. If uncomfortable, stop immediately.");
    println!("Wear EarPods normally. Hold the inline microphone near the ear, without inserting it into the ear canal.");
    println!("Set system volume low before starting. Stop with Ctrl+C if uncomfortable.");

    let input_stream = input.build_input_stream(
        &in_config,
        {
            let mut active_stage = usize::MAX;
            let mut stage_samples: u64 = 0;
            let mut stage_i = 0.0f64;
            let mut stage_q = 0.0f64;
            let mut window_sum = 0.0f64;
            move |data: &[f32], _| {
                if data.is_empty() || in_channels == 0 { return; }
                let index = stage_in.load(Ordering::Relaxed);
                if index > 1 {
                    if active_stage == 1 && stage_samples > 0 {
                        let magnitude = 2.0 * (stage_i * stage_i + stage_q * stage_q).sqrt()
                            / window_sum.max(1.0);
                        tone_bin_in.store((magnitude * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    }
                    active_stage = index;
                    return;
                }

                if index != active_stage {
                    if active_stage == 0 && stage_samples > 0 {
                        let magnitude = 2.0 * (stage_i * stage_i + stage_q * stage_q).sqrt()
                            / window_sum.max(1.0);
                        baseline_bin_in.store((magnitude * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    } else if active_stage == 1 && stage_samples > 0 {
                        let magnitude = 2.0 * (stage_i * stage_i + stage_q * stage_q).sqrt()
                            / stage_samples as f64;
                        tone_bin_in.store((magnitude * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    }
                    active_stage = index;
                    stage_samples = 0;
                    stage_i = 0.0;
                    stage_q = 0.0;
                    window_sum = 0.0;
                }

                let mut sum = 0.0f64;
                for frame in data.chunks(in_channels) {
                    let mono = frame.iter().map(|x| *x as f64).sum::<f64>() / frame.len() as f64;
                    sum += mono * mono;
                    // Hann-window the coherent detector to reduce leakage from
                    // unrelated nearby frequencies and callback-boundary effects.
                    let n_total = (STAGE_SECONDS * in_rate as u64).max(2) as f64;
                    let position = stage_samples as f64;
                    let window = 0.5 - 0.5 * (std::f64::consts::TAU * position / (n_total - 1.0)).cos();
                    let angle = std::f64::consts::TAU * TEST_HZ as f64
                        * position / in_rate as f64;
                    stage_i += mono * window * angle.cos();
                    stage_q += mono * window * angle.sin();
                    window_sum += window;
                    stage_samples += 1;
                }

                let frames = data.len() / in_channels;
                if frames > 0 {
                    if index == 0 {
                        baseline_sum_in.fetch_add((sum * 1_000_000_000.0) as u64, Ordering::Relaxed);
                        baseline_count_in.fetch_add((frames as u64) * 1_000_000_000, Ordering::Relaxed);
                    } else {
                        tone_sum_in.fetch_add((sum * 1_000_000_000.0) as u64, Ordering::Relaxed);
                        tone_count_in.fetch_add((frames as u64) * 1_000_000_000, Ordering::Relaxed);
                    }
                }
            }
        },
        |err| eprintln!("Input stream error: {err}"),
        None,
    ).context("Could not create input stream")?;

    let output_stream = output.build_output_stream(
        &out_config,
        move |data: &mut [f32], _| {
            if !running_out.load(Ordering::Relaxed) {
                data.fill(0.0);
                return;
            }
            let index = stage_out.load(Ordering::Relaxed);
            if index == 0 || index > 1 {
                data.fill(0.0);
                return;
            }
            let frequency = TEST_HZ;
            let mut sample_phase = f64::from_bits(phase_out.load(Ordering::Relaxed));
            let increment = TAU as f64 * frequency as f64 / out_rate as f64;
            for frame in data.chunks_mut(out_channels) {
                let value = (sample_phase.sin() as f32) * output_peak;
                for sample in frame.iter_mut() { *sample = value; }
                sample_phase = (sample_phase + increment) % (TAU as f64);
            }
            phase_out.store(sample_phase.to_bits(), Ordering::Relaxed);
        },
        |err| eprintln!("Output stream error: {err}"),
        None,
    ).context("Could not create output stream")?;

    input_stream.play().context("Could not start input stream")?;
    output_stream.play().context("Could not start output stream")?;

    let start = Instant::now();
    stage.store(0, Ordering::Release);
    println!("Silent baseline (no generated tone)");
    thread::sleep(Duration::from_secs(STAGE_SECONDS));
    stage.store(1, Ordering::Release);
    println!("100 Hz tone now — can you hear it?");
    thread::sleep(Duration::from_secs(STAGE_SECONDS));
    stage.store(2, Ordering::Release);
    running.store(false, Ordering::Release);
    drop(output_stream);
    drop(input_stream);

    println!("\nRESPONSE SUMMARY");
    let base_sum = baseline_sum.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let base_frames = baseline_count.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let baseline_rms = if base_frames > 0.0 { (base_sum / base_frames).sqrt() } else { 0.0 };
    let measured_sum = tone_sum.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let measured_frames = tone_count.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let tone_rms = if measured_frames > 0.0 { (measured_sum / measured_frames).sqrt() } else { 0.0 };
    let baseline_bin = baseline_bin.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let tone_bin = tone_bin.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    println!("Silent baseline broadband RMS: {:.7} ({} frames)", baseline_rms, base_frames as u64);
    println!("100 Hz stage broadband RMS: {:.7} ({} frames)", tone_rms, measured_frames as u64);
    println!("100 Hz Hann lock-in amplitude — baseline: {:.7}, tone stage: {:.7}", baseline_bin, tone_bin);
    if baseline_bin > 0.0 {
        println!("Tone/baseline 100 Hz ratio: {:.3}x", tone_bin / baseline_bin);
    } else {
        println!("Tone/baseline 100 Hz ratio: unavailable (baseline below measurement resolution)");
    }
    println!("\nElapsed: {:.1}s", start.elapsed().as_secs_f64());
    println!("Interpretation: Hann-windowed lock-in estimates the microphone component near 100 Hz. It does not measure output-to-input phase, calibrated SPL, or the complete secondary path; do not treat it as ANC validation.");
    println!("The inline microphone is outside the ear canal; results depend strongly on how it is held.");
    Ok(())
}
