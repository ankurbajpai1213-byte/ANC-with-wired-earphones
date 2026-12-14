#[cfg(target_os = "windows")]
mod windows_impl {
    use anyhow::{bail, Context, Result};
    use clap::Parser;
    use std::time::{Duration, Instant};
    use wasapi::{
        initialize_mta, AudioClientProperties, DeviceEnumerator, Direction, SampleType,
        StreamMode, StreamOption,
    };

    const HNS_PER_SECOND: f64 = 10_000_000.0;

    #[derive(Parser, Debug)]
    #[command(
        name = "wasapi-waveform-compare",
        about = "Compares sample-level Default and WASAPI Raw capture from one microphone; audio stays in RAM"
    )]
    struct Args {
        /// Capture endpoint index from WASAPI enumeration. Omit for Windows default.
        #[arg(long)]
        input: Option<usize>,
        /// Capture duration in seconds.
        #[arg(long, default_value_t = 20)]
        seconds: u64,
        /// Maximum residual alignment search around the QPC-derived offset.
        #[arg(long, default_value_t = 30)]
        max_lag_ms: u64,
    }

    #[derive(Default)]
    struct Capture {
        samples: Vec<f32>,
        first_qpc: Option<u64>,
        packets: u64,
        frames: u64,
        discontinuities: u64,
        timestamp_errors: u64,
        zero_timestamps: u64,
    }

    fn decode_sample(bytes: &[u8], kind: SampleType, bits: u16) -> Result<f32> {
        let value = match (kind, bits) {
            (SampleType::Float, 32) => f32::from_le_bytes(bytes[..4].try_into()?),
            (SampleType::Int, 8) => (bytes[0] as f32 - 128.0) / 128.0,
            (SampleType::Int, 16) => i16::from_le_bytes(bytes[..2].try_into()?) as f32 / 32768.0,
            (SampleType::Int, 24) => {
                let raw = (bytes[0] as i32)
                    | ((bytes[1] as i32) << 8)
                    | ((bytes[2] as i32) << 16);
                let signed = if raw & 0x0080_0000 != 0 { raw | !0x00ff_ffff } else { raw };
                signed as f32 / 8_388_608.0
            }
            (SampleType::Int, 32) => {
                i32::from_le_bytes(bytes[..4].try_into()?) as f32 / 2_147_483_648.0
            }
            (kind, depth) => bail!("Unsupported capture sample format: {kind:?}, {depth} bits."),
        };
        if !value.is_finite() {
            bail!("Capture contained a non-finite sample.");
        }
        Ok(value)
    }

    fn decode_packet(
        bytes: &[u8],
        kind: SampleType,
        bits: u16,
        channels: usize,
        block_align: usize,
    ) -> Result<Vec<f32>> {
        let bytes_per_sample = (bits / 8) as usize;
        if channels == 0 || bytes_per_sample * channels > block_align {
            bail!("Invalid channel count or block alignment.");
        }
        let mut mono = Vec::with_capacity(bytes.len() / block_align);
        for frame in bytes.chunks_exact(block_align) {
            let mut sum = 0.0f32;
            for channel in 0..channels {
                let start = channel * bytes_per_sample;
                sum += decode_sample(&frame[start..start + bytes_per_sample], kind, bits)?;
            }
            mono.push(sum / channels as f32);
        }
        Ok(mono)
    }

    fn drain(
        client: &wasapi::AudioCaptureClient,
        capture: &mut Capture,
        kind: SampleType,
        bits: u16,
        channels: usize,
        block_align: usize,
    ) -> Result<()> {
        loop {
            let frames_available = client
                .get_next_packet_size()?
                .context("Shared-mode capture did not report packet size")?;
            if frames_available == 0 {
                break;
            }
            let mut packet = vec![0u8; frames_available as usize * block_align];
            let (frames_read, info) = client
                .read_from_device(&mut packet)
                .context("Could not read microphone packet")?;
            if frames_read == 0 {
                continue;
            }
            capture.packets += 1;
            capture.frames += frames_read as u64;
            capture.discontinuities += u64::from(info.flags.data_discontinuity);
            capture.timestamp_errors += u64::from(info.flags.timestamp_error);
            if info.timestamp == 0 {
                capture.zero_timestamps += 1;
            } else if capture.first_qpc.is_none() {
                capture.first_qpc = Some(info.timestamp);
            }
            let used = frames_read as usize * block_align;
            capture.samples.extend(decode_packet(
                &packet[..used], kind, bits, channels, block_align,
            )?);
        }
        Ok(())
    }

    fn correlation(a: &[f32], b: &[f32], a0: usize, b0: usize, len: usize, step: usize) -> f64 {
        let mut n = 0.0;
        let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut i = 0;
        while i < len {
            let x = a[a0 + i] as f64;
            let y = b[b0 + i] as f64;
            n += 1.0;
            sa += x;
            sb += y;
            saa += x * x;
            sbb += y * y;
            sab += x * y;
            i += step;
        }
        let cov = sab - sa * sb / n;
        let va = (saa - sa * sa / n).max(0.0);
        let vb = (sbb - sb * sb / n).max(0.0);
        if va == 0.0 || vb == 0.0 { 0.0 } else { cov / (va * vb).sqrt() }
    }

    fn best_lag(a: &[f32], b: &[f32], a_base: usize, b_base: usize, max_lag: usize)
        -> Result<(isize, f64, usize, usize, usize)>
    {
        let coarse_step = 8usize;
        let probe_len = a.len().min(b.len()).min(8 * 48_000);
        if probe_len < 8_000 { bail!("Not enough overlapping audio was captured."); }
        let mut best = (0isize, f64::NEG_INFINITY);
        let mut lag = -(max_lag as isize);
        while lag <= max_lag as isize {
            let (aa, bb) = if lag >= 0 {
                (a_base, b_base.saturating_add(lag as usize))
            } else {
                (a_base.saturating_add((-lag) as usize), b_base)
            };
            if aa < a.len() && bb < b.len() {
                let len = probe_len.min(a.len() - aa).min(b.len() - bb);
                if len >= 8_000 {
                    let score = correlation(a, b, aa, bb, len, coarse_step);
                    if score > best.1 { best = (lag, score); }
                }
            }
            lag += coarse_step as isize;
        }

        let coarse = best.0;
        let mut fine_best = best;
        for candidate in (coarse - 8)..=(coarse + 8) {
            if candidate.unsigned_abs() > max_lag { continue; }
            let (aa, bb) = if candidate >= 0 {
                (a_base, b_base.saturating_add(candidate as usize))
            } else {
                (a_base.saturating_add((-candidate) as usize), b_base)
            };
            if aa < a.len() && bb < b.len() {
                let len = a.len().saturating_sub(aa).min(b.len().saturating_sub(bb));
                if len >= 8_000 {
                    let score = correlation(a, b, aa, bb, len.min(8 * 48_000), 1);
                    if score > fine_best.1 { fine_best = (candidate, score); }
                }
            }
        }

        let (aa, bb) = if fine_best.0 >= 0 {
            (a_base, b_base + fine_best.0 as usize)
        } else {
            (a_base + (-fine_best.0) as usize, b_base)
        };
        let len = a.len().saturating_sub(aa).min(b.len().saturating_sub(bb));
        if len < 8_000 { bail!("Insufficient overlap after timestamp alignment."); }
        Ok((fine_best.0, fine_best.1, aa, bb, len))
    }

    fn rms(samples: &[f32]) -> f64 {
        if samples.is_empty() { return 0.0; }
        (samples.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>()
            / samples.len() as f64).sqrt()
    }

    // RBJ constant-skirt-gain band-pass filter. This is a diagnostic comparison,
    // not a calibrated microphone frequency-response measurement.
    fn band_rms(samples: &[f32], sample_rate: f64, center_hz: f64) -> f64 {
        let q = 1.41421356237;
        let omega = 2.0 * std::f64::consts::PI * center_hz / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b0 = alpha / a0;
        let b1 = 0.0;
        let b2 = -alpha / a0;
        let a1 = -2.0 * omega.cos() / a0;
        let a2 = (1.0 - alpha) / a0;
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        let mut sum = 0.0;
        let mut count = 0usize;
        for &sample in samples {
            let x = sample as f64;
            let y = b0*x + b1*x1 + b2*x2 - a1*y1 - a2*y2;
            x2 = x1; x1 = x; y2 = y1; y1 = y;
            if count > 256 { sum += y*y; }
            count += 1;
        }
        if count <= 256 { 0.0 } else { (sum / (count - 256) as f64).sqrt() }
    }

    pub fn run() -> Result<()> {
        let args = Args::parse();
        if !(5..=60).contains(&args.seconds) { bail!("--seconds must be between 5 and 60."); }
        if !(1..=100).contains(&args.max_lag_ms) { bail!("--max-lag-ms must be between 1 and 100."); }

        initialize_mta().ok().context("Could not initialize COM MTA")?;
        let enumerator = DeviceEnumerator::new().context("Could not create WASAPI device enumerator")?;
        let devices = enumerator.get_device_collection(Direction::Capture)?;
        let count = devices.get_nbr_devices()?;
        let device = if let Some(index) = args.input {
            if index >= count as usize { bail!("Capture endpoint index {index} is out of range ({count} endpoints)."); }
            devices.get_device_at_index(index as u32)?
        } else {
            enumerator.get_default_device(Direction::Capture)?
        };
        let name = device.get_friendlyname().unwrap_or_else(|_| "<capture endpoint>".into());

        let mut default_client = device.get_iaudioclient().context("Could not activate Default capture client")?;
        let mut raw_client = device.get_iaudioclient().context("Could not activate Raw capture client")?;
        let format = default_client.get_mixformat().context("Could not read microphone mix format")?;
        let raw_format = raw_client.get_mixformat().context("Could not read Raw microphone mix format")?;
        if format != raw_format { bail!("Default and Raw clients returned different mix formats."); }

        let kind = format.get_subformat().context("Unsupported microphone sample subtype")?;
        let bits = format.get_bitspersample();
        let channels = format.get_nchannels() as usize;
        let rate = format.get_samplespersec();
        let block_align = format.get_blockalign() as usize;
        if block_align == 0 || channels == 0 || rate == 0 { bail!("Invalid WASAPI mix format."); }
        if !matches!((kind, bits), (SampleType::Float, 32) | (SampleType::Int, 8) | (SampleType::Int, 16) | (SampleType::Int, 24) | (SampleType::Int, 32)) {
            bail!("Unsupported endpoint format {kind:?}, {bits} bits.");
        }

        raw_client.set_properties(AudioClientProperties::new().set_option(StreamOption::Raw))
            .context("Endpoint/driver rejected the WASAPI Raw stream request; no fallback was attempted")?;
        let (default_period, default_min) = default_client.get_device_period()?;
        let (raw_period, raw_min) = raw_client.get_device_period()?;
        default_client.initialize_client(
            &format, Direction::Capture,
            StreamMode::PollingShared { autoconvert: false, buffer_duration_hns: default_period.max(default_min) },
            None,
        ).context("Could not initialize Default capture stream")?;
        raw_client.initialize_client(
            &raw_format, Direction::Capture,
            StreamMode::PollingShared { autoconvert: false, buffer_duration_hns: raw_period.max(raw_min) },
            None,
        ).context("Could not initialize Raw capture stream")?;

        let default_capture = default_client.get_audiocaptureclient()?;
        let raw_capture = raw_client.get_audiocaptureclient()?;
        println!("WASAPI DEFAULT vs RAW SAMPLE-LEVEL COMPARISON");
        println!("Input: {name}");
        println!("Format: {kind:?}, {bits} bits, {channels} channel(s), {rate} Hz");
        println!("Duration: {} seconds | residual lag search: +/- {} ms", args.seconds, args.max_lag_ms);
        println!("Play the iPad YouTube song at a steady, safe volume. Keep the laptop and microphone stationary.");
        println!("Both streams are captured simultaneously. Audio is held in RAM only and discarded at exit.");
        println!("Raw requests AUDCLNT_STREAMOPTIONS_RAW; endpoint-specific driver/hardware processing may still remain.");

        default_client.start_stream().context("Could not start Default capture")?;
        raw_client.start_stream().context("Could not start Raw capture")?;
        let mut default_data = Capture::default();
        let mut raw_data = Capture::default();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(args.seconds) {
            drain(&default_capture, &mut default_data, kind, bits, channels, block_align)
                .context("Default capture failed")?;
            drain(&raw_capture, &mut raw_data, kind, bits, channels, block_align)
                .context("Raw capture failed")?;
            std::thread::sleep(Duration::from_millis(2));
        }
        let default_stop = default_client.stop_stream();
        let raw_stop = raw_client.stop_stream();
        default_stop.context("Could not stop Default capture")?;
        raw_stop.context("Could not stop Raw capture")?;

        println!("\nCAPTURE INTEGRITY");
        println!("Default: {} frames, {} packets, {} discontinuities, {} timestamp errors, {} zero timestamps",
            default_data.frames, default_data.packets, default_data.discontinuities, default_data.timestamp_errors, default_data.zero_timestamps);
        println!("Raw:     {} frames, {} packets, {} discontinuities, {} timestamp errors, {} zero timestamps",
            raw_data.frames, raw_data.packets, raw_data.discontinuities, raw_data.timestamp_errors, raw_data.zero_timestamps);
        println!("Default / Raw samples: {} / {}", default_data.samples.len(), raw_data.samples.len());

        let ta = default_data.first_qpc.context("Default stream supplied no non-zero packet QPC timestamp")?;
        let tb = raw_data.first_qpc.context("Raw stream supplied no non-zero packet QPC timestamp")?;
        let raw_offset = ((tb as i128 - ta as i128) as f64 * rate as f64 / HNS_PER_SECOND).round() as isize;
        let (a_base, b_base) = if raw_offset >= 0 {
            (raw_offset as usize, 0usize)
        } else {
            (0usize, (-raw_offset) as usize)
        };
        let max_lag = (args.max_lag_ms as f64 * rate as f64 / 1000.0).round() as usize;
        let (lag, corr, a0, b0, len) = best_lag(&default_data.samples, &raw_data.samples, a_base, b_base, max_lag)?;

        let a = &default_data.samples[a0..a0 + len];
        let b = &raw_data.samples[b0..b0 + len];
        let rms_a = rms(a);
        let rms_b = rms(b);
        let mut diff_sq = 0.0;
        let mut abs_diff = 0.0;
        let mut peak_diff = 0.0f64;
        for i in 0..len {
            let d = (a[i] - b[i]) as f64;
            diff_sq += d*d;
            abs_diff += d.abs();
            peak_diff = peak_diff.max(d.abs());
        }
        let diff_rms = (diff_sq / len as f64).sqrt();
        let diff_db = if rms_a > 0.0 && diff_rms > 0.0 { 20.0 * (diff_rms / rms_a).log10() } else { f64::NEG_INFINITY };
        let level_delta = if rms_a > 0.0 && rms_b > 0.0 { 20.0 * (rms_b / rms_a).log10() } else { f64::NAN };

        println!("\nTIMESTAMP ALIGNMENT");
        println!("First-packet QPC offset (Raw relative to Default): {raw_offset} frames ({:.3} ms)",
            raw_offset as f64 * 1000.0 / rate as f64);
        println!("Best residual lag (Raw relative to Default): {lag} frames ({:.3} ms)",
            lag as f64 * 1000.0 / rate as f64);
        println!("Compared overlap: {len} samples ({:.2} seconds)", len as f64 / rate as f64);
        println!("\nSAMPLE-LEVEL COMPARISON");
        println!("Pearson correlation: {:.8}", corr);
        println!("Default RMS: {:.9}", rms_a);
        println!("Raw RMS: {:.9}", rms_b);
        println!("Raw minus Default level: {:.3} dB", level_delta);
        println!("Difference RMS: {:.9}", diff_rms);
        println!("Difference RMS relative to Default: {:.3} dB", diff_db);
        println!("Mean absolute sample difference: {:.9}", abs_diff / len as f64);
        println!("Peak absolute sample difference: {:.9}", peak_diff);

        println!("\nFILTERED FREQUENCY-BAND COMPARISON");
        println!("Band centre | Default RMS | Raw RMS | Raw-Default dB");
        for center in [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0] {
            if center >= rate as f64 * 0.45 { continue; }
            let ea = band_rms(a, rate as f64, center);
            let eb = band_rms(b, rate as f64, center);
            let delta = if ea > 0.0 && eb > 0.0 { 20.0 * (eb / ea).log10() } else { f64::NAN };
            println!("{:>6.0} Hz | {:>11.8} | {:>8.8} | {:>+8.3} dB", center, ea, eb, delta);
        }

        println!("\nINTERPRETATION LIMITS");
        println!("Correlation near +1 and a very low difference indicate closely matching captured waveforms after alignment.");
        println!("A difference does not by itself prove noise suppression: independent stream timing, gain, resampling or driver processing can contribute.");
        println!("The filtered bands are diagnostic comparisons, not calibrated acoustic frequency-response measurements.");
        println!("WASAPI Raw requests system effects off; endpoint-specific APO, driver and hardware processing may remain.");
        println!("No recording was written to disk. All captured samples are discarded when this process exits.");
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    windows_impl::run()
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("wasapi-waveform-compare is available only on Windows.");
}
