use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const TONES_HZ: [f32; 6] = [60.0, 80.0, 100.0, 140.0, 180.0, 220.0];
const TONE_SECONDS: u64 = 4;
const OUTPUT_PEAK: f32 = 0.002;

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
    let sums: Arc<Vec<AtomicU64>> = Arc::new((0..TONES_HZ.len()).map(|_| AtomicU64::new(0)).collect());
    let counts: Arc<Vec<AtomicU64>> = Arc::new((0..TONES_HZ.len()).map(|_| AtomicU64::new(0)).collect());
    let sums_in = Arc::clone(&sums);
    let counts_in = Arc::clone(&counts);
    let baseline_sum = Arc::new(AtomicU64::new(0));
    let baseline_count = Arc::new(AtomicU64::new(0));
    let baseline_sum_in = Arc::clone(&baseline_sum);
    let baseline_count_in = Arc::clone(&baseline_count);

    println!("EARPODS ACOUSTIC RESPONSE CHECK");
    println!("Input:  {in_name} ({in_rate} Hz, {in_channels} ch)");
    println!("Output: {out_name} ({out_rate} Hz, {out_channels} ch)");
    println!("Output peak: {OUTPUT_PEAK:.4} digital full scale (not an SPL calibration)");
    println!("One silent baseline, then six low-level tones, {} seconds each. Output is a test signal, NOT anti-noise.", TONE_SECONDS);
    println!("Wear EarPods normally. Hold the inline microphone near the ear, without inserting it into the ear canal.");
    println!("Set system volume low before starting. Stop with Ctrl+C if uncomfortable.");

    let input_stream = input.build_input_stream(
        &in_config,
        move |data: &[f32], _| {
            if data.is_empty() || in_channels == 0 { return; }
            let index = stage_in.load(Ordering::Relaxed);
            if index > TONES_HZ.len() { return; }
            let mut sum = 0.0f64;
            for frame in data.chunks(in_channels) {
                let mono = frame.iter().map(|x| *x as f64).sum::<f64>() / frame.len() as f64;
                sum += mono * mono;
            }
            let frames = data.len() / in_channels;
            if frames > 0 {
                if index == 0 {
                    baseline_sum_in.fetch_add((sum * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    baseline_count_in.fetch_add((frames as u64) * 1_000_000_000, Ordering::Relaxed);
                } else {
                    let tone_index = index - 1;
                    sums_in[tone_index].fetch_add((sum * 1_000_000_000.0) as u64, Ordering::Relaxed);
                    counts_in[tone_index].fetch_add((frames as u64) * 1_000_000_000, Ordering::Relaxed);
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
            if index == 0 || index > TONES_HZ.len() {
                data.fill(0.0);
                return;
            }
            let frequency = TONES_HZ[index - 1];
            let mut sample_phase = f64::from_bits(phase_out.load(Ordering::Relaxed));
            let increment = TAU as f64 * frequency as f64 / out_rate as f64;
            for frame in data.chunks_mut(out_channels) {
                let value = (sample_phase.sin() as f32) * OUTPUT_PEAK;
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
    thread::sleep(Duration::from_secs(TONE_SECONDS));
    for (i, frequency) in TONES_HZ.iter().enumerate() {
        stage.store(i + 1, Ordering::Release);
        println!("Tone {} Hz", frequency);
        thread::sleep(Duration::from_secs(TONE_SECONDS));
    }
    stage.store(TONES_HZ.len() + 1, Ordering::Release);
    running.store(false, Ordering::Release);
    drop(output_stream);
    drop(input_stream);

    println!("\nRESPONSE SUMMARY");
    let base_sum = baseline_sum.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let base_frames = baseline_count.load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
    let baseline_rms = if base_frames > 0.0 { (base_sum / base_frames).sqrt() } else { 0.0 };
    println!("Silent baseline RMS: {:.7} ({} frames)", baseline_rms, base_frames as u64);
    for (i, frequency) in TONES_HZ.iter().enumerate() {
        let scaled_sum = sums[i].load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
        let scaled_frames = counts[i].load(Ordering::Relaxed) as f64 / 1_000_000_000.0;
        if scaled_frames > 0.0 {
            let rms = (scaled_sum / scaled_frames).sqrt();
            let excess_power = (rms * rms - baseline_rms * baseline_rms).max(0.0).sqrt();
            println!("{:>3} Hz: total RMS {:.7} | baseline-adjusted RMS {:.7} ({} frames)",
                frequency, rms, excess_power, scaled_frames as u64);
        } else {
            println!("{:>3} Hz: no input samples collected", frequency);
        }
    }
    println!("\nElapsed: {:.1}s", start.elapsed().as_secs_f64());
    println!("Interpretation: relative response only. This does not estimate phase, calibrated SPL, a complete secondary-path FIR, or ANC performance.");
    println!("The inline microphone is outside the ear canal; results depend strongly on how it is held.");
    Ok(())
}
