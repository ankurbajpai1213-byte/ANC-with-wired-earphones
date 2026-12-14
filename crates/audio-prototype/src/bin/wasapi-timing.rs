#[cfg(target_os = "windows")]
mod windows_impl {
use anyhow::{bail, Context, Result};
use clap::Parser;
use std::time::{Duration, Instant};
use wasapi::{
    BufferFlags, DeviceEnumerator, Direction, StreamMode, initialize_mta,
};

const HNS_PER_SECOND: f64 = 10_000_000.0;

#[derive(Parser, Debug)]
#[command(
    name = "wasapi-timing",
    about = "Measures native WASAPI capture packet timestamps and render clock timing; outputs digital silence"
)]
struct Args {
    /// Optional capture endpoint index from WASAPI enumeration. Omit to use Windows default.
    #[arg(long)]
    input: Option<usize>,
    /// Optional render endpoint index from WASAPI enumeration. Omit to use Windows default.
    #[arg(long)]
    output: Option<usize>,
    /// Test duration in seconds.
    #[arg(long, default_value_t = 30)]
    seconds: u64,
}

#[derive(Default)]
struct CaptureStats {
    packets: u64,
    frames: u64,
    timestamp_valid: u64,
    timestamp_zero: u64,
    timestamp_errors: u64,
    discontinuities: u64,
    min_packet_frames: u32,
    max_packet_frames: u32,
    min_age_ms: f64,
    max_age_ms: f64,
    sum_age_ms: f64,
    age_samples: u64,
    first_discontinuity_packet: Option<u64>,
    first_discontinuity_qpc_hns: Option<u64>,
}

pub fn run() -> Result<()> {
    let args = Args::parse();
    if !(5..=120).contains(&args.seconds) {
        bail!("--seconds must be between 5 and 120.");
    }

    // WASAPI COM objects are created and used on this thread.
    initialize_mta().ok().context("Could not initialize COM MTA")?;

    let enumerator = DeviceEnumerator::new().context("Could not create WASAPI device enumerator")?;
    let input_devices = enumerator.get_device_collection(Direction::Capture)?;
    let output_devices = enumerator.get_device_collection(Direction::Render)?;
    let input_count = input_devices.get_nbr_devices()?;
    let output_count = output_devices.get_nbr_devices()?;

    let input_device = if let Some(index) = args.input {
        if index >= input_count as usize {
            bail!("Capture endpoint index {index} is out of range ({input_count} endpoints).");
        }
        input_devices.get_device_at_index(index as u32)?
    } else {
        enumerator.get_default_device(Direction::Capture)?
    };
    let output_device = if let Some(index) = args.output {
        if index >= output_count as usize {
            bail!("Render endpoint index {index} is out of range ({output_count} endpoints).");
        }
        output_devices.get_device_at_index(index as u32)?
    } else {
        enumerator.get_default_device(Direction::Render)?
    };
    let input_name = input_device.get_friendlyname().unwrap_or_else(|_| "<capture endpoint>".into());
    let output_name = output_device.get_friendlyname().unwrap_or_else(|_| "<render endpoint>".into());

    let mut capture = input_device.get_iaudioclient().context("Could not activate WASAPI capture client")?;
    let mut render = output_device.get_iaudioclient().context("Could not activate WASAPI render client")?;

    let capture_format = capture.get_mixformat().context("Could not read capture mix format")?;
    let render_format = render.get_mixformat().context("Could not read render mix format")?;
    let capture_rate = capture_format.get_samplespersec();
    let render_rate = render_format.get_samplespersec();
    let capture_block = capture_format.get_blockalign() as usize;
    let render_block = render_format.get_blockalign() as usize;

    if capture_rate == 0 || render_rate == 0 || capture_block == 0 || render_block == 0 {
        bail!("WASAPI returned an invalid mix format.");
    }

    let (capture_default_period, capture_min_period) =
        capture.get_device_period().context("Could not read capture device period")?;
    let (render_default_period, render_min_period) =
        render.get_device_period().context("Could not read render device period")?;

    // Request one engine default period in shared mode. The previous four-period
    // request produced 40 ms endpoint buffers on this laptop and dominated the
    // render queue. A one-period request is the lowest conservative shared-mode
    // baseline; Windows or the driver may still round it up.
    let capture_buffer_hns = capture_default_period.max(capture_min_period);
    let render_buffer_hns = render_default_period.max(render_min_period);

    capture.initialize_client(
        &capture_format,
        Direction::Capture,
        StreamMode::PollingShared {
            autoconvert: true,
            buffer_duration_hns: capture_buffer_hns,
        },
        None,
    ).context("Could not initialize WASAPI capture stream")?;

    render.initialize_client(
        &render_format,
        Direction::Render,
        StreamMode::PollingShared {
            autoconvert: true,
            buffer_duration_hns: render_buffer_hns,
        },
        None,
    ).context("Could not initialize WASAPI render stream")?;

    let capture_buffer_frames = capture.get_buffer_size()?;
    let render_buffer_frames = render.get_buffer_size()?;
    let capture_stream_latency = capture.get_stream_latency().ok();
    let render_stream_latency = render.get_stream_latency().ok();

    let capture_client = capture.get_audiocaptureclient()?;
    let render_client = render.get_audiorenderclient()?;
    let render_clock = render.get_audioclock().context("Could not get WASAPI render audio clock")?;
    let render_clock_frequency = render_clock.get_frequency().context("Could not read render clock frequency")?;

    println!("NATIVE WASAPI FULL-DUPLEX TIMING DIAGNOSTIC");
    println!("Capture: {input_name}");
    println!("  mix format: {} Hz, {} channel(s), {} bits/sample, block align {} bytes",
        capture_rate, capture_format.get_nchannels(), capture_format.get_bitspersample(), capture_block);
    println!("  device period default/min: {:.3} / {:.3} ms",
        capture_default_period as f64 / 10_000.0, capture_min_period as f64 / 10_000.0);
    println!("  buffer frames: {capture_buffer_frames}");
    if let Some(latency) = capture_stream_latency {
        println!("  WASAPI stream latency estimate: {:.3} ms", latency as f64 / 10_000.0);
    }
    println!("Render: {output_name}");
    println!("  mix format: {} Hz, {} channel(s), {} bits/sample, block align {} bytes",
        render_rate, render_format.get_nchannels(), render_format.get_bitspersample(), render_block);
    println!("  device period default/min: {:.3} / {:.3} ms",
        render_default_period as f64 / 10_000.0, render_min_period as f64 / 10_000.0);
    println!("  buffer frames: {render_buffer_frames}");
    if let Some(latency) = render_stream_latency {
        println!("  WASAPI stream latency estimate: {:.3} ms", latency as f64 / 10_000.0);
    }
    println!("Render clock frequency: {render_clock_frequency}");
    println!("Requested shared buffer duration capture/render: {:.3} / {:.3} ms",
        capture_buffer_hns as f64 / 10_000.0, render_buffer_hns as f64 / 10_000.0);
    println!("Duration: {} seconds", args.seconds);
    println!("Output mode: digital silence only; no test tone, anti-noise, or file recording.");

    // Keep only approximately one default device period queued. Filling the
    // entire shared-mode buffer would manufacture avoidable output latency and
    // make the capture-to-render horizon look worse than a paced stream.
    let target_padding_frames = ((render_rate as u64 * render_default_period.max(render_min_period) as u64)
        / HNS_PER_SECOND as u64).max(1) as u32;
    let initial_space = render.get_available_space_in_frames()?;
    let initial_frames = initial_space.min(target_padding_frames);
    if initial_frames > 0 {
        let silence = vec![0u8; initial_frames as usize * render_block];
        render_client.write_to_device(
            &silence,
            Some(BufferFlags { silent: true, ..BufferFlags::default() }),
        ).context("Could not prime render buffer with target-period silence")?;
    }
    println!("Target render padding: {target_padding_frames} frames ({:.3} ms)",
        target_padding_frames as f64 * 1000.0 / render_rate as f64);

    capture.start_stream().context("Could not start WASAPI capture")?;
    render.start_stream().context("Could not start WASAPI render")?;

    let mut stats = CaptureStats {
        min_packet_frames: u32::MAX,
        min_age_ms: f64::INFINITY,
        ..CaptureStats::default()
    };
    let start = Instant::now();
    let duration = Duration::from_secs(args.seconds);
    let mut last_capture_qpc_hns: Option<u64> = None;
    let mut last_render_qpc_hns: Option<u64> = None;
    let mut render_clock_samples = 0u64;
    let mut render_padding_min = u32::MAX;
    let mut render_padding_max = 0u32;
    let mut render_padding_sum = 0u64;
    let mut render_padding_samples = 0u64;
    let mut render_qpc_regressions = 0u64;
    let mut render_zero_padding_observations = 0u64;
    let mut render_below_target_observations = 0u64;
    let mut render_empty_streak = 0u64;
    let mut render_empty_streak_max = 0u64;
    let mut render_empty_transitions = 0u64;
    let mut previous_render_was_empty = false;

    while start.elapsed() < duration {
        // Take a render-clock/QPC and padding snapshot first. Both are sampled
        // before processing capture packets, so each pair uses one coherent
        // render observation rather than mixing timestamps from adjacent polls.
        let (_device_position, render_qpc) = render_clock.get_position()
            .context("Could not read WASAPI render clock")?;
        if render_qpc != 0 {
            if let Some(previous) = last_render_qpc_hns {
                if render_qpc < previous {
                    render_qpc_regressions += 1;
                }
            }
            last_render_qpc_hns = Some(render_qpc);
            render_clock_samples += 1;
        }
        let padding_at_observation = render.get_current_padding()?;
        let render_is_empty = padding_at_observation == 0;
        if render_is_empty {
            render_zero_padding_observations += 1;
            render_empty_streak += 1;
            render_empty_streak_max = render_empty_streak_max.max(render_empty_streak);
        } else {
            render_empty_streak = 0;
        }
        if render_is_empty && !previous_render_was_empty {
            render_empty_transitions += 1;
        }
        previous_render_was_empty = render_is_empty;
        if padding_at_observation < target_padding_frames {
            render_below_target_observations += 1;
        }
        render_padding_min = render_padding_min.min(padding_at_observation);
        render_padding_max = render_padding_max.max(padding_at_observation);
        render_padding_sum += padding_at_observation as u64;
        render_padding_samples += 1;

        // Drain every currently available capture packet.
        loop {
            let next_frames = capture_client.get_next_packet_size()?
                .context("Shared-mode capture did not report a packet size")?;
            if next_frames == 0 {
                break;
            }

            let mut packet = vec![0u8; next_frames as usize * capture_block];
            let (frames_read, info) = capture_client.read_from_device(&mut packet)
                .context("Could not read WASAPI capture packet")?;
            if frames_read == 0 {
                continue;
            }

            stats.packets += 1;
            stats.frames += frames_read as u64;
            stats.min_packet_frames = stats.min_packet_frames.min(frames_read);
            stats.max_packet_frames = stats.max_packet_frames.max(frames_read);
            if info.flags.timestamp_error {
                stats.timestamp_errors += 1;
            }
            if info.flags.data_discontinuity {
                stats.discontinuities += 1;
                if stats.first_discontinuity_packet.is_none() {
                    stats.first_discontinuity_packet = Some(stats.packets);
                    stats.first_discontinuity_qpc_hns = Some(info.timestamp);
                }
            }

            // BufferInfo.timestamp is the QPC timestamp, in 100-ns units,
            // for the first frame in this capture packet.
            if info.timestamp == 0 {
                stats.timestamp_zero += 1;
            } else {
                stats.timestamp_valid += 1;
                last_capture_qpc_hns = Some(info.timestamp);
                if let Some(render_qpc_hns) = last_render_qpc_hns {
                    // Estimate the next render presentation horizon by adding the
                    // current render padding to the render clock's QPC observation.
                    let padding_hns = padding_at_observation as f64 * HNS_PER_SECOND / render_rate as f64;
                    let estimated_presentation_qpc = render_qpc_hns as f64 + padding_hns;
                    let age_ms = (estimated_presentation_qpc - info.timestamp as f64) / 10_000.0;
                    if age_ms.is_finite() {
                        stats.min_age_ms = stats.min_age_ms.min(age_ms);
                        stats.max_age_ms = stats.max_age_ms.max(age_ms);
                        stats.sum_age_ms += age_ms;
                        stats.age_samples += 1;
                    }
                }
            }
        }

        // Refill only the deficit to the target padding. Do not keep the whole
        // shared-mode endpoint buffer full: that would add queueing delay.
        let available = render.get_available_space_in_frames()?;
        let current_padding = render.get_current_padding()?;
        let needed = target_padding_frames.saturating_sub(current_padding);
        let write_frames = available.min(needed);
        if write_frames > 0 {
            let silence = vec![0u8; write_frames as usize * render_block];
            render_client.write_to_device(
                &silence,
                Some(BufferFlags { silent: true, ..BufferFlags::default() }),
            ).context("Could not maintain target-period silent render queue")?;
        }

        std::thread::sleep(Duration::from_millis(2));
    }

    let _ = capture.stop_stream();
    let _ = render.stop_stream();

    println!("\nCAPTURE PACKET TIMING");
    println!("  packets: {}", stats.packets);
    println!("  frames: {}", stats.frames);
    println!("  packet size min/max: {} / {} frames",
        if stats.min_packet_frames == u32::MAX { 0 } else { stats.min_packet_frames },
        stats.max_packet_frames);
    println!("  valid capture QPC timestamps: {}", stats.timestamp_valid);
    println!("  zero capture timestamps: {}", stats.timestamp_zero);
    println!("  timestamp-error flags: {}", stats.timestamp_errors);
    println!("  data discontinuities: {}", stats.discontinuities);
    if let Some(packet_index) = stats.first_discontinuity_packet {
        println!("  first discontinuity packet index: {packet_index}");
        if let Some(qpc) = stats.first_discontinuity_qpc_hns {
            println!("  first discontinuity packet QPC timestamp: {qpc} (100-ns units)");
        }
    } else {
        println!("  first discontinuity packet: none");
    }
    if let Some(qpc) = last_capture_qpc_hns {
        println!("  last capture packet QPC timestamp: {qpc} (100-ns units)");
    }

    println!("\nRENDER CLOCK / QUEUE");
    println!("  render clock samples: {render_clock_samples}");
    println!("  render QPC regressions: {render_qpc_regressions}");
    println!("  padding min/mean/max: {} / {:.1} / {} frames",
        if render_padding_min == u32::MAX { 0 } else { render_padding_min },
        if render_padding_samples > 0 { render_padding_sum as f64 / render_padding_samples as f64 } else { 0.0 },
        render_padding_max);
    println!("  zero-padding observations: {render_zero_padding_observations}");
    println!("  observations below target: {render_below_target_observations}");
    println!("  empty-queue transitions: {render_empty_transitions}");
    println!("  longest consecutive empty observations: {render_empty_streak_max}");
    println!("  note: zero-padding observations are polling snapshots, not confirmed hardware underrun events.");

    println!("\nCAPTURE-TO-RENDER HORIZON ESTIMATE");
    println!("  paired samples: {}", stats.age_samples);
    if stats.age_samples > 0 {
        println!("  min/mean/max: {:.3} / {:.3} / {:.3} ms",
            stats.min_age_ms,
            stats.sum_age_ms / stats.age_samples as f64,
            stats.max_age_ms);
    } else {
        println!("  unavailable: capture packet QPC timestamps and render clock QPC were not both usable.");
    }

    println!("\nLIMITATIONS");
    println!("  This compares capture packet QPC time with a render-clock QPC observation plus current output padding.");
    println!("  It is a live pipeline horizon estimate, not a calibrated acoustic round-trip or ear-drum measurement.");
    println!("  It includes shared-mode engine buffering and polling effects; do not treat it as a direct ANC feasibility verdict.");
    println!("  Queue-empty counters are observations at polling instants, not proof of an endpoint underrun.");
    println!("  No audio samples are written to disk; capture buffers exist only briefly in memory and are discarded.");
    println!("  Output is digital silence throughout.");

    Ok(())
}
}

#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    windows_impl::run()
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("wasapi-timing is available only on Windows.");
}
