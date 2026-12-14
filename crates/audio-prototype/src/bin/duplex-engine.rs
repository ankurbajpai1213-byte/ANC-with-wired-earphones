use anyhow::{bail, Context, Result};
use clap::Parser;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Parser)]
#[command(
    name = "duplex-engine",
    about = "Fail-safe full-duplex audio engine skeleton; output is digital silence"
)]
struct Args {
    /// List devices and exit.
    #[arg(long)]
    list_devices: bool,

    /// Input-device name substring (case-insensitive). Defaults to system default.
    #[arg(long)]
    input: Option<String>,

    /// Output-device name substring (case-insensitive). Defaults to system default.
    #[arg(long)]
    output: Option<String>,

    /// Run duration in seconds. Defaults to 30.
    #[arg(long, default_value_t = 30)]
    duration_secs: u64,
}

fn device_name(device: &cpal::Device) -> String {
    device.name().unwrap_or_else(|_| "<unnamed device>".to_owned())
}

fn choose_device(
    devices: Vec<cpal::Device>,
    requested: Option<&str>,
    default: Option<cpal::Device>,
    kind: &str,
) -> Result<cpal::Device> {
    if let Some(requested) = requested {
        let needle = requested.to_lowercase();
        return devices
            .into_iter()
            .find(|device| device_name(device).to_lowercase().contains(&needle))
            .with_context(|| format!("No {kind} device name contains '{requested}'. Use --list-devices."));
    }

    default.with_context(|| format!("No default {kind} device found. Use --list-devices."))
}

fn list_devices(host: &cpal::Host) -> Result<()> {
    println!("Input devices:");
    for device in host.input_devices()? {
        println!("  {}", device_name(&device));
    }
    println!("Output devices:");
    for device in host.output_devices()? {
        println!("  {}", device_name(&device));
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse();
    let host = cpal::default_host();

    if args.list_devices {
        return list_devices(&host);
    }
    if args.duration_secs == 0 {
        bail!("--duration-secs must be greater than zero.");
    }

    let input_device = choose_device(
        host.input_devices()?.collect(),
        args.input.as_deref(),
        host.default_input_device(),
        "input",
    )?;
    let output_device = choose_device(
        host.output_devices()?.collect(),
        args.output.as_deref(),
        host.default_output_device(),
        "output",
    )?;

    let input_name = device_name(&input_device);
    let output_name = device_name(&output_device);
    let input_supported = input_device.default_input_config()
        .context("Could not read the selected input device's default configuration")?;
    let output_supported = output_device.default_output_config()
        .context("Could not read the selected output device's default configuration")?;

    if input_supported.sample_format() != SampleFormat::F32 {
        bail!(
            "Selected input '{input_name}' uses {:?}; this engine skeleton currently supports f32 only. No stream was started.",
            input_supported.sample_format()
        );
    }
    if output_supported.sample_format() != SampleFormat::F32 {
        bail!(
            "Selected output '{output_name}' uses {:?}; this engine skeleton currently supports f32 only. No stream was started.",
            output_supported.sample_format()
        );
    }

    let input_format = format!("{:?}", input_supported.sample_format());
    let output_format = format!("{:?}", output_supported.sample_format());
    let input_config: StreamConfig = input_supported.into();
    let output_config: StreamConfig = output_supported.into();
    let input_rms_bits = Arc::new(AtomicU32::new(0.0_f32.to_bits()));
    let callback_rms = Arc::clone(&input_rms_bits);
    let stream_fault = Arc::new(AtomicBool::new(false));
    let input_fault = Arc::clone(&stream_fault);
    let output_fault = Arc::clone(&stream_fault);

    println!("Input:  {input_name}");
    println!("Output: {output_name}");
    println!(
        "Input format: {:?}, {} Hz, {} channel(s)",
        input_format,
        input_config.sample_rate.0,
        input_config.channels
    );
    println!(
        "Output format: {:?}, {} Hz, {} channel(s)",
        output_format,
        output_config.sample_rate.0,
        output_config.channels
    );
    println!("Safety mode: output is DIGITAL SILENCE. Microphone audio is not routed to the earphones.");
    println!("This validates stream startup and health only; it is not ANC or acoustic-latency validation.");

    let input_stream = input_device.build_input_stream(
        &input_config,
        move |samples: &[f32], _| {
            if samples.is_empty() {
                return;
            }
            let sum_sq: f64 = samples.iter().map(|&x| (x as f64) * (x as f64)).sum();
            let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
            callback_rms.store(rms.to_bits(), Ordering::Relaxed);
        },
        move |error| {
            eprintln!("Input stream fault: {error}");
            input_fault.store(true, Ordering::Release);
        },
        None,
    ).context("Could not create input stream")?;

    let output_stream = output_device.build_output_stream(
        &output_config,
        move |samples: &mut [f32], _| {
            // Fail-closed output: no microphone passthrough and no generated anti-noise.
            samples.fill(0.0);
        },
        move |error| {
            eprintln!("Output stream fault: {error}");
            output_fault.store(true, Ordering::Release);
        },
        None,
    ).context("Could not create output stream")?;

    input_stream.play().context("Could not start input stream")?;
    output_stream.play().context("Could not start output stream")?;

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(args.duration_secs) {
        if stream_fault.load(Ordering::Acquire) {
            bail!("A stream reported an error. Engine stopped; output stream will be dropped.");
        }
        let rms = f32::from_bits(input_rms_bits.load(Ordering::Relaxed));
        println!("elapsed={:>3}s input_rms={:.6}", start.elapsed().as_secs(), rms);
        thread::sleep(Duration::from_secs(1));
    }

    drop(output_stream);
    drop(input_stream);
    println!("Completed {} seconds without a reported stream fault.", args.duration_secs);
    Ok(())
}
