use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(
    name = "tone-cancel-lab",
    about = "Low-level phase sweep for a single steady tone; experimental acoustic cancellation, not general ANC"
)]
struct Args {
    #[arg(long, default_value = "Microphone Array")]
    reference: String,
    #[arg(long, default_value = "Headset")]
    error_mic: String,
    #[arg(long, default_value = "Headset")]
    output: String,
    #[arg(long, default_value_t = 100.0)]
    frequency: f32,
    /// Conservative digital peak; maximum is hard-capped at 0.005.
    #[arg(long, default_value_t = 0.005)]
    level: f32,
    #[arg(long, default_value_t = 2)]
    seconds_per_phase: u64,
}

fn device_name(device: &cpal::Device) -> String {
    device.name().unwrap_or_else(|_| "<unnamed device>".to_owned())
}

fn find(devices: Vec<cpal::Device>, requested: &str, kind: &str) -> Result<cpal::Device> {
    let needle = requested.to_lowercase();
    devices.into_iter()
        .find(|d| device_name(d).to_lowercase().contains(&needle))
        .with_context(|| format!("No {kind} contains '{requested}'."))
}

fn rms_of(data: &[f32], channels: usize) -> f32 {
    if channels == 0 || data.is_empty() { return 0.0; }
    let mut sum = 0.0f64;
    let mut n = 0u64;
    for frame in data.chunks(channels) {
        let x = frame.iter().map(|v| *v as f64).sum::<f64>() / frame.len() as f64;
        sum += x * x;
        n += 1;
    }
    if n == 0 { 0.0 } else { (sum / n as f64).sqrt() as f32 }
}

fn main() -> Result<()> {
    let args = Args::parse();
    if !args.frequency.is_finite() || !(40.0..=300.0).contains(&args.frequency) {
        bail!("Frequency must be between 40 and 300 Hz.");
    }
    if !args.level.is_finite() || args.level <= 0.0 || args.level > 0.005 {
        bail!("Level must be greater than zero and no more than 0.005 digital peak.");
    }
    if !(1..=5).contains(&args.seconds_per_phase) {
        bail!("Seconds per phase must be between 1 and 5.");
    }

    let host = cpal::default_host();
    let reference = find(host.input_devices()?.collect(), &args.reference, "reference input")?;
    let error_mic = find(host.input_devices()?.collect(), &args.error_mic, "error microphone")?;
    let output = find(host.output_devices()?.collect(), &args.output, "output")?;

    let ref_supported = reference.default_input_config().context("Reference format unavailable")?;
    let err_supported = error_mic.default_input_config().context("Error-mic format unavailable")?;
    let out_supported = output.default_output_config().context("Output format unavailable")?;
    if ref_supported.sample_format() != SampleFormat::F32
        || err_supported.sample_format() != SampleFormat::F32
        || out_supported.sample_format() != SampleFormat::F32 {
        bail!("This experiment requires f32 input and output formats. No streams started.");
    }
    let rate = out_supported.sample_rate().0;
    if rate != 48_000 || ref_supported.sample_rate().0 != rate || err_supported.sample_rate().0 != rate {
        bail!("All three devices must report 48 kHz. Reference={} Hz, error mic={} Hz, output={} Hz. No streams started.",
            ref_supported.sample_rate().0, err_supported.sample_rate().0, rate);
    }

    let ref_channels = ref_supported.channels() as usize;
    let err_channels = err_supported.channels() as usize;
    let out_channels = out_supported.channels() as usize;
    let ref_config: StreamConfig = ref_supported.into();
    let err_config: StreamConfig = err_supported.into();
    let out_config: StreamConfig = out_supported.into();

    let stage = Arc::new(AtomicUsize::new(0));
    let phase_offset = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let fault = Arc::new(AtomicBool::new(false));
    let reference_rms = Arc::new(AtomicU32::new(0.0f32.to_bits()));
    let error_rms = Arc::new(AtomicU32::new(0.0f32.to_bits()));

    let ref_stream = {
        let value = Arc::clone(&reference_rms);
        let fault = Arc::clone(&fault);
        reference.build_input_stream(
            &ref_config,
            move |data: &[f32], _| value.store(rms_of(data, ref_channels).to_bits(), Ordering::Relaxed),
            move |e| { eprintln!("Reference stream fault: {e}"); fault.store(true, Ordering::Release); },
            None,
        ).context("Could not create reference stream")?
    };

    let err_stream = {
        let stage = Arc::clone(&stage);
        let value = Arc::clone(&error_rms);
        let fault = Arc::clone(&fault);
        error_mic.build_input_stream(
            &err_config,
            {
                let mut observed_stage = usize::MAX;
                let mut frames_in_stage = 0u64;
                let mut sum_i = 0.0f64;
                let mut sum_q = 0.0f64;
                let mut count = 0u64;
                let mut lock_phase = 0.0f64;
                let lock_step = TAU as f64 * args.frequency as f64 / 48_000.0;
                move |data: &[f32], _| {
                    let current = stage.load(Ordering::Relaxed);
                    if current != observed_stage {
                        observed_stage = current;
                        frames_in_stage = 0;
                        sum_i = 0.0;
                        sum_q = 0.0;
                        count = 0;
                        lock_phase = 0.0;
                    }
                    for frame in data.chunks(err_channels) {
                        let x = frame.iter().map(|v| *v as f64).sum::<f64>() / frame.len() as f64;
                        // Ignore 250 ms after each phase change, then measure only
                        // the component coherent with the requested test frequency.
                        if frames_in_stage >= 12_000 {
                            sum_i += x * lock_phase.cos();
                            sum_q += x * lock_phase.sin();
                            count += 1;
                        }
                        lock_phase = (lock_phase + lock_step) % TAU as f64;
                        frames_in_stage += 1;
                    }
                    if count > 0 {
                        let amplitude = 2.0 * (sum_i.hypot(sum_q) / count as f64);
                        let estimated_rms = amplitude / 2.0f64.sqrt();
                        value.store((estimated_rms as f32).to_bits(), Ordering::Relaxed);
                    }
                }
            },
            move |e| { eprintln!("Error microphone stream fault: {e}"); fault.store(true, Ordering::Release); },
            None,
        ).context("Could not create error-microphone stream")?
    };

    let out_stage = Arc::clone(&stage);
    let out_offset = Arc::clone(&phase_offset);
    let out_fault = Arc::clone(&fault);
    let mut oscillator_phase = 0.0f32;
    let phase_step = TAU * args.frequency / rate as f32;
    let amplitude = args.level;
    let out_stream = output.build_output_stream(
        &out_config,
        move |data: &mut [f32], _| {
            let current_stage = out_stage.load(Ordering::Relaxed);
            let offset = f32::from_bits(out_offset.load(Ordering::Relaxed));
            for frame in data.chunks_mut(out_channels) {
                let sample = if current_stage == 0 { 0.0 } else {
                    amplitude * (oscillator_phase + offset).sin()
                };
                for channel in frame.iter_mut() { *channel = sample; }
                oscillator_phase = (oscillator_phase + phase_step) % TAU;
            }
        },
        move |e| { eprintln!("Output stream fault: {e}"); out_fault.store(true, Ordering::Release); },
        None,
    ).context("Could not create output stream")?;

    println!("SINGLE-TONE PHASE-SWEEP EXPERIMENT");
    println!("Reference: {} | Error mic: {} | Output: {}", device_name(&reference), device_name(&error_mic), device_name(&output));
    println!("Tone: {:.1} Hz | output peak: {:.4} digital | sample rate: {} Hz", args.frequency, amplitude, rate);
    println!("Keep Windows volume at the already-tested setting. Do NOT increase it.");
    println!("Wear EarPods normally and hold the inline mic steadily near the ear, outside the ear canal.");
    println!("Play a continuous {:.1} Hz tone from the iPad at a low, comfortable level before continuing.", args.frequency);
    println!("This is a low-level experiment, not a validated ANC product. Stop immediately if uncomfortable.");
    println!("Starting with output silent for baseline...");

    ref_stream.play().context("Could not start reference microphone")?;
    err_stream.play().context("Could not start error microphone")?;
    out_stream.play().context("Could not start output")?;
    thread::sleep(Duration::from_secs(2));
    if fault.load(Ordering::Acquire) { bail!("Audio stream fault; output stopped."); }
    let baseline = f32::from_bits(error_rms.load(Ordering::Relaxed));
    let ref_level = f32::from_bits(reference_rms.load(Ordering::Relaxed));
    println!("Baseline error-mic RMS: {:.7}; laptop reference RMS: {:.7}", baseline, ref_level);
    if ref_level < 0.00005 {
        bail!("The laptop microphone did not detect a strong enough reference tone. Output remains silent; check the iPad tone and microphone selection, then retry.");
    }

    let mut results = Vec::with_capacity(12);
    for index in 0..12 {
        let degrees = index as f32 * 30.0;
        phase_offset.store((degrees.to_radians()).to_bits(), Ordering::Relaxed);
        stage.store(index + 1, Ordering::Release);
        thread::sleep(Duration::from_secs(args.seconds_per_phase));
        if fault.load(Ordering::Acquire) { bail!("Audio stream fault; output stopped."); }
        let measured = f32::from_bits(error_rms.load(Ordering::Relaxed));
        results.push((degrees, measured));
        println!("phase={:>3.0} deg | inline-mic RMS={:.7}", degrees, measured);
    }

    let (best_phase, best_rms) = results.iter()
        .copied()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .context("No phase measurements were collected")?;
    phase_offset.store(best_phase.to_radians().to_bits(), Ordering::Relaxed);
    stage.store(13, Ordering::Release);
    println!("Best measured phase: {:.0} deg | RMS {:.7}", best_phase, best_rms);
    if baseline > 0.0 && best_rms > 0.0 {
        let reduction_db = 20.0 * (baseline / best_rms).log10();
        println!("Baseline-to-best change: {:.2} dB (positive means lower measured mic level).", reduction_db);
    } else {
        println!("Could not calculate a meaningful baseline comparison.");
    }
    println!("Holding the best phase for 5 seconds. This is still a single-tone trial, not proof of general ANC.");
    thread::sleep(Duration::from_secs(5));
    stage.store(0, Ordering::Release);
    drop(out_stream);
    drop(err_stream);
    drop(ref_stream);
    println!("Output is now silent. Experiment complete.");
    Ok(())
}
