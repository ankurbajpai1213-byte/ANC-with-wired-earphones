use anyhow::{bail, Context, Result};
use audio_prototype::noise_reduction::TonalReducer;
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Parser)]
#[command(
    name = "anc-engine",
    about = "Three-stream ANC runtime foundation; output remains fail-safe silent until acoustic calibration is validated"
)]
struct Args {
    /// External reference microphone device-name substring.
    #[arg(long, default_value = "Microphone Array")]
    reference: String,
    /// EarPods inline error microphone device-name substring.
    #[arg(long, default_value = "Headset")]
    error_mic: String,
    /// EarPods playback device-name substring.
    #[arg(long, default_value = "Headset")]
    output: String,
    /// Runtime in seconds.
    #[arg(long, default_value_t = 30)]
    duration_secs: u64,
    /// Enable experimental tonal microphone noise reduction in the capture/monitor path. Output remains disabled in this build.
    #[arg(long)]
    tonal_reduction: bool,
    /// List devices and exit.
    #[arg(long)]
    list_devices: bool,
}

fn name(device: &cpal::Device) -> String {
    device.name().unwrap_or_else(|_| "<unnamed device>".to_owned())
}

fn find(devices: Vec<cpal::Device>, requested: &str, kind: &str) -> Result<cpal::Device> {
    let needle = requested.to_lowercase();
    devices.into_iter()
        .find(|d| name(d).to_lowercase().contains(&needle))
        .with_context(|| format!("No {kind} device contains '{requested}'. Use --list-devices."))
}

fn list(host: &cpal::Host) -> Result<()> {
    println!("INPUT DEVICES:");
    for d in host.input_devices()? { println!("  {}", name(&d)); }
    println!("OUTPUT DEVICES:");
    for d in host.output_devices()? { println!("  {}", name(&d)); }
    Ok(())
}

fn rms_callback(data: &[f32], channels: usize, rms: &AtomicU32, peak: &AtomicU32, frames: &AtomicU64) {
    if data.is_empty() || channels == 0 { return; }
    let mut sum = 0.0f64;
    let mut max = 0.0f32;
    let mut count = 0u64;
    for frame in data.chunks(channels) {
        let mono = frame.iter().map(|v| *v as f64).sum::<f64>() / frame.len() as f64;
        sum += mono * mono;
        max = max.max(mono.abs() as f32);
        count += 1;
    }
    if count > 0 {
        rms.store(((sum / count as f64).sqrt() as f32).to_bits(), Ordering::Relaxed);
        peak.store(max.to_bits(), Ordering::Relaxed);
        frames.fetch_add(count, Ordering::Relaxed);
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    let host = cpal::default_host();
    if args.list_devices { return list(&host); }
    if args.duration_secs == 0 { bail!("--duration-secs must be greater than zero."); }

    let reference = find(host.input_devices()?.collect(), &args.reference, "reference input")?;
    let error_mic = find(host.input_devices()?.collect(), &args.error_mic, "error input")?;
    let output = find(host.output_devices()?.collect(), &args.output, "output")?;

    let reference_name = name(&reference);
    let error_name = name(&error_mic);
    let output_name = name(&output);
    let ref_supported = reference.default_input_config().context("Cannot read reference-mic format")?;
    let err_supported = error_mic.default_input_config().context("Cannot read EarPods-mic format")?;
    let out_supported = output.default_output_config().context("Cannot read EarPods output format")?;

    for (device, format) in [
        ("reference microphone", ref_supported.sample_format()),
        ("EarPods inline microphone", err_supported.sample_format()),
        ("EarPods output", out_supported.sample_format()),
    ] {
        if format != SampleFormat::F32 {
            bail!("{device} uses {format:?}; this runtime currently requires f32. No streams started.");
        }
    }

    let rate = ref_supported.sample_rate().0;
    let err_rate = err_supported.sample_rate().0;
    let out_rate = out_supported.sample_rate().0;
    if rate != err_rate || rate != out_rate {
        bail!("Sample rates must match. Reference={rate} Hz, EarPods mic={err_rate} Hz, output={out_rate} Hz. No streams started.");
    }
    if rate != 48_000 {
        bail!("This first runtime is configured for 48 kHz; devices report {rate} Hz. No streams started.");
    }

    let ref_channels = ref_supported.channels() as usize;
    let err_channels = err_supported.channels() as usize;
    let out_channels = out_supported.channels() as usize;
    let ref_config: StreamConfig = ref_supported.into();
    let err_config: StreamConfig = err_supported.into();
    let out_config: StreamConfig = out_supported.into();

    let ref_rms = Arc::new(AtomicU32::new(0));
    let ref_peak = Arc::new(AtomicU32::new(0));
    let ref_processed_rms = Arc::new(AtomicU32::new(0));
    let ref_processed_peak = Arc::new(AtomicU32::new(0));
    let ref_frames = Arc::new(AtomicU64::new(0));
    let err_rms = Arc::new(AtomicU32::new(0));
    let err_peak = Arc::new(AtomicU32::new(0));
    let err_frames = Arc::new(AtomicU64::new(0));
    let fault = Arc::new(AtomicBool::new(false));

    let tonal_enabled = args.tonal_reduction;
    let tonal_frequencies = vec![50.0, 60.0, 100.0, 120.0];
    let ref_stream = {
        let rms = Arc::clone(&ref_rms);
        let peak = Arc::clone(&ref_peak);
        let processed_rms = Arc::clone(&ref_processed_rms);
        let processed_peak = Arc::clone(&ref_processed_peak);
        let frames = Arc::clone(&ref_frames);
        let fault = Arc::clone(&fault);
        reference.build_input_stream(
            &ref_config,
            {
                let mut reducer = TonalReducer::new(tonal_frequencies, rate as f32, 0.000002, 0.005)
                    .expect("fixed tonal reducer configuration is valid");
                reducer.set_enabled(tonal_enabled);
                move |data: &[f32], _| {
                    if tonal_enabled {
                        let mut before = 0.0f64;
                        let mut after = 0.0f64;
                        let mut processed_peak_value = 0.0f32;
                        for frame in data.chunks(ref_channels) {
                            let x = frame.iter().copied().sum::<f32>() / frame.len() as f32;
                            let y = reducer.process_sample(x);
                            before += (x as f64) * (x as f64);
                            after += (y as f64) * (y as f64);
                            processed_peak_value = processed_peak_value.max(y.abs());
                        }
                        let count = (data.len() / ref_channels).max(1) as f64;
                        rms.store(((before / count).sqrt() as f32).to_bits(), Ordering::Relaxed);
                        peak.store(((before / count).sqrt() as f32).to_bits(), Ordering::Relaxed);
                        processed_rms.store(((after / count).sqrt() as f32).to_bits(), Ordering::Relaxed);
                        processed_peak.store(processed_peak_value.to_bits(), Ordering::Relaxed);
                        frames.fetch_add(count as u64, Ordering::Relaxed);
                    } else {
                        rms_callback(data, ref_channels, &rms, &peak, &frames);
                    }
                }
            },
            move |e| { eprintln!("Reference microphone stream fault: {e}"); fault.store(true, Ordering::Release); },
            None,
        ).context("Could not create reference microphone stream")?
    };

    let err_stream = {
        let rms = Arc::clone(&err_rms);
        let peak = Arc::clone(&err_peak);
        let frames = Arc::clone(&err_frames);
        let fault = Arc::clone(&fault);
        error_mic.build_input_stream(
            &err_config,
            move |data: &[f32], _| rms_callback(data, err_channels, &rms, &peak, &frames),
            move |e| { eprintln!("EarPods microphone stream fault: {e}"); fault.store(true, Ordering::Release); },
            None,
        ).context("Could not create EarPods microphone stream")?
    };

    let out_fault = Arc::clone(&fault);
    let out_stream = output.build_output_stream(
        &out_config,
        move |data: &mut [f32], _| {
            // Deliberate fail-closed behaviour. No raw mic passthrough,
            // polarity inversion, or uncalibrated adaptive output.
            data.fill(0.0);
        },
        move |e| { eprintln!("EarPods output stream fault: {e}"); out_fault.store(true, Ordering::Release); },
        None,
    ).context("Could not create EarPods output stream")?;

    println!("ANC THREE-STREAM RUNTIME");
    println!("Reference: {reference_name} ({rate} Hz, {ref_channels} ch)");
    println!("Error mic: {error_name} ({rate} Hz, {err_channels} ch)");
    println!("Output:    {output_name} ({rate} Hz, {out_channels} ch)");
    println!("Mode: SAFE BYPASS — output is digital silence.");
    println!("Tonal reduction shadow mode: {}", if args.tonal_reduction { "enabled on reference samples; experimental processed signal is analysed only, never played" } else { "disabled" });
    println!("All three streams will run concurrently. No microphone audio is routed to the EarPods.");
    println!("This validates concurrent endpoint operation, not acoustic alignment or ANC performance.");

    ref_stream.play().context("Could not start reference microphone")?;
    err_stream.play().context("Could not start EarPods microphone")?;
    out_stream.play().context("Could not start EarPods output")?;

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(args.duration_secs) {
        if fault.load(Ordering::Acquire) {
            bail!("A stream fault occurred. All streams are being stopped.");
        }
        let rr = f32::from_bits(ref_rms.load(Ordering::Relaxed));
        let rp = f32::from_bits(ref_peak.load(Ordering::Relaxed));
        let er = f32::from_bits(err_rms.load(Ordering::Relaxed));
        let ep = f32::from_bits(err_peak.load(Ordering::Relaxed));
        let processed = f32::from_bits(ref_processed_rms.load(Ordering::Relaxed));
        let processed_peak_value = f32::from_bits(ref_processed_peak.load(Ordering::Relaxed));
        let drift = "independent callbacks; no sample alignment inferred";
        println!(
            "t={:>3}s reference_rms={:.6} peak={:.6} processed_rms={:.6} processed_peak={:.6} | earpods_mic_rms={:.6} peak={:.6} | {}",
            start.elapsed().as_secs(), rr, rp, processed, processed_peak_value, er, ep, drift
        );
        thread::sleep(Duration::from_secs(1));
    }

    drop(out_stream);
    drop(err_stream);
    drop(ref_stream);
    println!("Completed {} seconds with all three streams active and no reported stream fault.", args.duration_secs);
    println!("Captured frames: reference={} error_mic={}", ref_frames.load(Ordering::Relaxed), err_frames.load(Ordering::Relaxed));
    Ok(())
}
