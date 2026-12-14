#[cfg(target_os = "windows")]
mod windows_impl {
    use anyhow::{bail, Context, Result};
    use clap::Parser;
    use std::time::{Duration, Instant};
    use wasapi::{
        initialize_mta, AudioClientProperties, DeviceEnumerator, Direction, SampleType, StreamMode,
        StreamOption,
    };

    #[derive(Parser, Debug)]
    #[command(
        name = "wasapi-capture-modes",
        about = "Compares Windows default and WASAPI Raw microphone capture simultaneously; no audio is saved"
    )]
    struct Args {
        /// Capture endpoint index from WASAPI enumeration. Omit to use Windows default.
        #[arg(long)]
        input: Option<usize>,
        /// Test duration in seconds.
        #[arg(long, default_value_t = 30)]
        seconds: u64,
    }

    #[derive(Default)]
    struct Stats {
        samples: u64,
        sum: f64,
        sum_squares: f64,
        peak: f64,
        min: f64,
        max: f64,
        clipped: u64,
        non_finite: u64,
        packets: u64,
        frames: u64,
        discontinuities: u64,
        timestamp_errors: u64,
    }

    impl Stats {
        fn new() -> Self {
            Self {
                min: f64::INFINITY,
                max: f64::NEG_INFINITY,
                ..Self::default()
            }
        }

        fn add(&mut self, value: f64) {
            if !value.is_finite() {
                self.non_finite += 1;
                return;
            }
            self.samples += 1;
            self.sum += value;
            self.sum_squares += value * value;
            self.peak = self.peak.max(value.abs());
            self.min = self.min.min(value);
            self.max = self.max.max(value);
            if value.abs() >= 0.999 {
                self.clipped += 1;
            }
        }

        fn report(&self, label: &str) {
            let rms = if self.samples > 0 {
                (self.sum_squares / self.samples as f64).sqrt()
            } else {
                0.0
            };
            let mean = if self.samples > 0 {
                self.sum / self.samples as f64
            } else {
                0.0
            };
            let min = if self.samples > 0 { self.min } else { 0.0 };
            let max = if self.samples > 0 { self.max } else { 0.0 };
            let clipped_pct = if self.samples > 0 {
                self.clipped as f64 * 100.0 / self.samples as f64
            } else {
                0.0
            };
            println!("{label}:");
            println!("  packets / frames: {} / {}", self.packets, self.frames);
            println!("  samples: {}", self.samples);
            println!("  RMS: {:.8}", rms);
            println!("  peak absolute amplitude: {:.8}", self.peak);
            println!("  mean (DC offset): {:.8}", mean);
            println!("  min / max: {:.8} / {:.8}", min, max);
            println!(
                "  samples >= 0.999 full scale: {} ({:.5}%)",
                self.clipped, clipped_pct
            );
            println!("  non-finite samples: {}", self.non_finite);
            println!(
                "  discontinuities / timestamp errors: {} / {}",
                self.discontinuities, self.timestamp_errors
            );
        }
    }

    fn accumulate_samples(
        stats: &mut Stats,
        bytes: &[u8],
        sample_type: SampleType,
        bits: u16,
    ) -> Result<()> {
        match (sample_type, bits) {
            (SampleType::Float, 32) => {
                for chunk in bytes.chunks_exact(4) {
                    stats.add(f32::from_le_bytes(chunk.try_into()?) as f64);
                }
            }
            (SampleType::Int, 8) => {
                for &sample in bytes {
                    stats.add((sample as f64 - 128.0) / 128.0);
                }
            }
            (SampleType::Int, 16) => {
                for chunk in bytes.chunks_exact(2) {
                    stats.add(i16::from_le_bytes(chunk.try_into()?) as f64 / 32768.0);
                }
            }
            (SampleType::Int, 24) => {
                for chunk in bytes.chunks_exact(3) {
                    let raw =
                        (chunk[0] as i32) | ((chunk[1] as i32) << 8) | ((chunk[2] as i32) << 16);
                    let signed = if raw & 0x0080_0000 != 0 {
                        raw | !0x00ff_ffff
                    } else {
                        raw
                    };
                    stats.add(signed as f64 / 8_388_608.0);
                }
            }
            (SampleType::Int, 32) => {
                for chunk in bytes.chunks_exact(4) {
                    stats.add(i32::from_le_bytes(chunk.try_into()?) as f64 / 2_147_483_648.0);
                }
            }
            (kind, depth) => bail!("Unsupported capture sample format: {kind:?}, {depth} bits."),
        }
        Ok(())
    }

    fn drain_capture(
        client: &wasapi::AudioCaptureClient,
        stats: &mut Stats,
        block_align: usize,
        sample_type: SampleType,
        bits: u16,
    ) -> Result<()> {
        loop {
            let next_frames = client
                .get_next_packet_size()?
                .context("Shared-mode capture did not report a packet size")?;
            if next_frames == 0 {
                break;
            }
            let mut packet = vec![0u8; next_frames as usize * block_align];
            let (frames, info) = client
                .read_from_device(&mut packet)
                .context("Could not read microphone packet")?;
            if frames == 0 {
                continue;
            }
            stats.packets += 1;
            stats.frames += frames as u64;
            stats.discontinuities += if info.flags.data_discontinuity { 1 } else { 0 };
            stats.timestamp_errors += if info.flags.timestamp_error { 1 } else { 0 };
            let used_bytes = frames as usize * block_align;
            accumulate_samples(stats, &packet[..used_bytes], sample_type, bits)?;
        }
        Ok(())
    }

    pub fn run() -> Result<()> {
        let args = Args::parse();
        if !(5..=120).contains(&args.seconds) {
            bail!("--seconds must be between 5 and 120.");
        }

        initialize_mta()
            .ok()
            .context("Could not initialize COM MTA")?;
        let enumerator =
            DeviceEnumerator::new().context("Could not create WASAPI device enumerator")?;
        let devices = enumerator.get_device_collection(Direction::Capture)?;
        let count = devices.get_nbr_devices()?;
        let device = if let Some(index) = args.input {
            if index >= count as usize {
                bail!("Capture endpoint index {index} is out of range ({count} endpoints).");
            }
            devices.get_device_at_index(index as u32)?
        } else {
            enumerator.get_default_device(Direction::Capture)?
        };
        let name = device
            .get_friendlyname()
            .unwrap_or_else(|_| "<capture endpoint>".into());

        // Two independent shared-mode clients read the same physical endpoint at once.
        // Only the Raw client receives AUDCLNT_STREAMOPTIONS_RAW; both use the same mix format.
        let mut default_client = device
            .get_iaudioclient()
            .context("Could not activate default-mode capture client")?;
        let mut raw_client = device
            .get_iaudioclient()
            .context("Could not activate Raw-mode capture client")?;
        let format = default_client
            .get_mixformat()
            .context("Could not read microphone mix format")?;
        let raw_format = raw_client
            .get_mixformat()
            .context("Could not read Raw microphone mix format")?;
        if format != raw_format {
            bail!("Default and Raw clients returned different mix formats; refusing an invalid comparison.");
        }

        let sample_type = format
            .get_subformat()
            .context("Unsupported microphone sample subtype")?;
        let bits = format.get_bitspersample();
        let channels = format.get_nchannels();
        let rate = format.get_samplespersec();
        let block_align = format.get_blockalign() as usize;
        if block_align == 0 || channels == 0 || rate == 0 {
            bail!("WASAPI returned an invalid microphone mix format.");
        }

        // Set stream properties before Initialize. A failure is reported rather than
        // silently falling back to processed audio and labelling it Raw.
        raw_client.set_properties(
            AudioClientProperties::new().set_option(StreamOption::Raw)
        ).context("This endpoint/driver does not accept a WASAPI Raw stream request (IAudioClient2 SetClientProperties failed)")?;

        let (default_period, default_min) = default_client.get_device_period()?;
        let (raw_period, raw_min) = raw_client.get_device_period()?;
        let default_buffer = default_period.max(default_min);
        let raw_buffer = raw_period.max(raw_min);

        default_client
            .initialize_client(
                &format,
                Direction::Capture,
                StreamMode::PollingShared {
                    autoconvert: false,
                    buffer_duration_hns: default_buffer,
                },
                None,
            )
            .context("Could not initialize default-mode capture stream")?;
        raw_client
            .initialize_client(
                &raw_format,
                Direction::Capture,
                StreamMode::PollingShared {
                    autoconvert: false,
                    buffer_duration_hns: raw_buffer,
                },
                None,
            )
            .context("Could not initialize Raw-mode capture stream")?;

        let default_capture = default_client.get_audiocaptureclient()?;
        let raw_capture = raw_client.get_audiocaptureclient()?;
        println!("SIMULTANEOUS WASAPI DEFAULT vs RAW CAPTURE COMPARISON");
        println!("Input: {name}");
        println!("Format: {sample_type:?}, {bits} bits, {channels} channel(s), {rate} Hz");
        println!(
            "Default / Raw requested buffer: {:.3} / {:.3} ms",
            default_buffer as f64 / 10_000.0,
            raw_buffer as f64 / 10_000.0
        );
        println!("Duration: {} seconds", args.seconds);
        println!("Keep the laptop, microphone and sound source stationary. Play the same steady source at a normal, safe volume.");
        println!("Raw means Windows requests AUDCLNT_STREAMOPTIONS_RAW; endpoint-specific always-on APO/driver/hardware processing may remain.");
        println!("No audio is saved. Samples are analyzed in memory and discarded.");

        default_client
            .start_stream()
            .context("Could not start default capture stream")?;
        raw_client
            .start_stream()
            .context("Could not start Raw capture stream")?;

        let mut default_stats = Stats::new();
        let mut raw_stats = Stats::new();
        let start = Instant::now();
        let duration = Duration::from_secs(args.seconds);
        while start.elapsed() < duration {
            drain_capture(
                &default_capture,
                &mut default_stats,
                block_align,
                sample_type,
                bits,
            )
            .context("Default capture failed")?;
            drain_capture(&raw_capture, &mut raw_stats, block_align, sample_type, bits)
                .context("Raw capture failed")?;
            std::thread::sleep(Duration::from_millis(2));
        }

        let default_stop = default_client.stop_stream();
        let raw_stop = raw_client.stop_stream();
        default_stop.context("Could not stop default capture stream")?;
        raw_stop.context("Could not stop Raw capture stream")?;

        println!("\nRESULTS");
        default_stats.report("DEFAULT (normal Windows shared-mode processing)");
        raw_stats.report("RAW (system signal-processing effects requested off)");
        if default_stats.samples > 0 && raw_stats.samples > 0 {
            let default_rms = (default_stats.sum_squares / default_stats.samples as f64).sqrt();
            let raw_rms = (raw_stats.sum_squares / raw_stats.samples as f64).sqrt();
            if default_rms > 0.0 {
                println!(
                    "\nRMS ratio Raw/Default: {:.4} ({:.2} dB)",
                    raw_rms / default_rms,
                    20.0 * (raw_rms / default_rms).log10()
                );
            } else {
                println!("\nRMS ratio Raw/Default: unavailable (Default RMS is zero)");
            }
        }

        println!("\nINTERPRETATION LIMITS");
        println!("This is a simultaneous digital capture comparison, not a calibrated microphone sensitivity or acoustic pressure measurement.");
        println!("The two streams may still be affected by endpoint-specific always-on APO, driver and hardware processing.");
        println!("Different RMS values alone do not prove that noise suppression was active; gain, beamforming and other processing can also change levels.");
        println!("A similar result does not prove the entire capture path is unprocessed.");
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    windows_impl::run()
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("wasapi-capture-modes is available only on Windows.");
}
