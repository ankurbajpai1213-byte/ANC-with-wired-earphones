# Hardware Baseline — Windows Feasibility Session

**Test platform:** Windows 11, Lenovo IdeaPad Slim 5 16IMH9  
**CPU:** Intel Core Ultra 5 125H  
**RAM:** 16 GB  
**Audio host:** WASAPI  
**Test date:** 2026-12-14

## Enumerated devices

### Inputs

| Index | Device | Default | Format | Channels | Sample rate |
|---:|---|---|---|---:|---:|
| 0 | Microphone Array (Senary Audio) | No | F32 | 2 | 48,000 Hz |
| 1 | Headset (2-AirPods) | Yes | F32 | 2 | 48,000 Hz |

Both devices report support for U8, I16, I32 and F32 at 48,000 Hz, two channels.

### Outputs

| Index | Device | Default | Format | Channels | Sample rate |
|---:|---|---|---|---:|---:|
| 0 | Speakers (Senary Audio) | No | F32 | 2 | 48,000 Hz |
| 1 | Headset (2-AirPods) | Yes | F32 | 2 | 48,000 Hz |

Both devices report support for U8, I16, I32 and F32 at 48,000 Hz, two channels.

**Physical headset reported by user:** Apple wired EarPods through a USB-C adapter. Windows names the endpoint "Headset (2-AirPods)". The endpoint label is not proof that the physical device is Bluetooth.

## Existing microphone experiments

### Raw independent-stream correlation
- Maximum absolute cross-correlation: 0.0608
- Approximate relative lag: 49 ms
- Not reliable for ANC conclusions because independently started streams were compared without a shared sample clock.

### Callback-timestamped loudness envelopes
- Best absolute envelope correlation: 0.2770
- Approximate envelope offset: 640 ms
- 20 ms windows, 30 s capture
- Callback-arrival timestamps are coarse and not sample-accurate.

### Low-frequency waveform screening
- Early segment: correlation -0.2346, reported best lag 60 ms
- Middle segment: correlation 0.4074, reported best lag 62 ms
- Late segment: correlation 0.6228, reported best lag 82 ms
- Approximate callback-start difference: 217.7 ms
- Signals were block-averaged to approximately 1 kHz.
- This is not full-band coherence, sample-accurate synchronisation, or a measurement of reference lead time at the eardrum.

## Interpretation

1. The Windows audio stack exposes both the laptop microphone array and headset microphone as 48 kHz, stereo, F32 endpoints.
2. The headset endpoint is the default input and output.
3. Device enumeration does not measure capture-to-playback latency, DAC/ADC latency, acoustic propagation, or ANC feasibility.
4. The current measurements do not establish that either microphone is a usable feedforward reference.
5. The EarPods inline microphone is not a near-ear residual-error microphone. It must not be treated as an in-ear feedback sensor.
6. The next engineering task is a proper Windows full-duplex timing/loopback harness and a documented acoustic measurement plan. Callback timestamps alone are insufficient.
7. No anti-noise output or adaptive ANC controller should be enabled on the basis of these screening tests.

## Next test requirements

- Select the headset input and output explicitly.
- Use WASAPI-supported capture/render timing or a calibrated physical loopback method; do not label callback scheduling intervals as end-to-end latency.
- Record device period/buffer configuration, stream start/stop timing, underruns and discontinuities.
- For acoustic secondary-path validation, use a measurement microphone at a repeatable position close to the listening position. The inline EarPods microphone cannot supply that measurement.
- Keep test tones at conservative levels, provide immediate stop/mute, and do not run adaptive anti-noise during feasibility measurements.

## Silent full-duplex stream tests

Both tests ran for 30 seconds with digital silence sent to the EarPods output. No audible probe or anti-noise was generated.

### Laptop microphone input (index 0) + EarPods output (index 1)
- Input: 48 kHz, 2 channels; 2,976 callbacks; 1,428,480 frames; average callback interval 10.007 ms; maximum 26.837 ms; 0 stream errors; RMS 0.033540.
- Output: 48 kHz, 2 channels; 3,023 callbacks; 1,451,616 frames; average callback interval 10.001 ms; maximum 17.198 ms; 0 stream errors.

### EarPods microphone input (index 1) + EarPods output (index 1)
- Input: 48 kHz, 2 channels; 2,999 callbacks; 1,439,520 frames; average callback interval 10.000 ms; maximum 16.692 ms; 0 stream errors; RMS 0.002887.
- Output: 48 kHz, 2 channels; 3,001 callbacks; 1,441,056 frames; average callback interval 10.002 ms; maximum 16.785 ms; 0 stream errors.

### Interpretation
- Both input/output combinations opened and ran concurrently for 30 seconds with no reported stream errors.
- Callback intervals are scheduling observations, not device or acoustic latency.
- RMS values from different microphone endpoints must not be compared as sensitivity measurements without gain calibration.
- Next: collect CPAL per-stream capture and playback timestamps, then perform a calibrated loopback/impulse measurement. No ANC feasibility conclusion follows from silent stream stability alone.


## CPAL stream timestamp experiment — 2026-12-14

Command: `cargo run -p audio-prototype --bin stream-timestamps -- --input 1 --output 1 --seconds 30`

- Input: headset/EarPods, 48 kHz, stereo; 2,999 timestamp samples; all 2,999 capture-to-callback differences unavailable (the diagnostic reports them as zero/equal); 0 stream errors.
- Output: headset/EarPods, 48 kHz, stereo; 3,002 timestamp samples; callback-to-playback estimate min/mean/max 10.000 / 10.004 / 22.000 ms; 0 zero/equal intervals; 0 stream errors.
- The input result is not zero capture latency. CPAL's input timestamp pair did not yield a usable duration on this Windows endpoint.
- The output result is a per-stream driver estimate, not an acoustic or end-to-end round-trip measurement.
- Next: use native WASAPI capture-buffer QPC/device-position timestamps and render clock/padding/stream-latency information. Establish a shared QPC time base before comparing capture and render. Then validate with an independent calibrated acoustic/loopback measurement.


## Native WASAPI diagnostic implementation

Added `crates/audio-prototype/src/bin/wasapi-timing.rs` using the `wasapi` Rust crate. It opens the Windows default capture and render endpoints by default (optional endpoint indices are available), uses shared-mode polling, captures WASAPI packet timestamps and flags, samples the render audio clock/QPC and output padding, reports device periods and WASAPI stream-latency estimates, and keeps render output at digital silence. Capture buffers are held briefly in memory and discarded; no audio file is written.

The diagnostic estimates the current capture-packet timestamp to next-render-presentation horizon by combining capture packet QPC timestamps with a render-clock QPC observation and output padding. These are intended to be in the same QPC time base. This remains a live pipeline estimate affected by shared-mode engine buffering and polling; it is not a calibrated acoustic round-trip or eardrum measurement. The diagnostic has been committed but has not yet been compiled or run on the user's Windows laptop.


## Native WASAPI baseline — laptop microphone + EarPods output

Command: `cargo run -p audio-prototype --bin wasapi-timing -- --input 0 --output 1 --seconds 30`

- Capture: Microphone Array (Senary Audio), 48 kHz, stereo, 32-bit; 2,958 packets; 1,419,840 frames; all 2,958 capture QPC timestamps valid; zero timestamp errors; one data discontinuity.
- Render: Headset (2-EarPods), 48 kHz, stereo, 32-bit; render clock frequency 384,000; zero QPC regressions.
- Device periods: default 10 ms, minimum 3 ms for both endpoints.
- Endpoint buffers: 1,920 frames (40 ms) for both endpoints under the initial four-period shared-mode request.
- Render padding: min/mean/max 960 / 1,790.1 / 1,920 frames (20 / 37.3 / 40 ms).
- Capture-to-render horizon estimate: min/mean/max 39.531 / 52.018 / 65.530 ms.

Interpretation: The initial diagnostic requested four default device periods (40 ms) in shared mode. This deliberately conservative buffer setting materially inflated the endpoint queue. It is not evidence that the hardware itself has a 52 ms irreducible latency, and the horizon remains an uncalibrated pipeline estimate rather than acoustic round-trip latency.

Follow-up implementation: reduce the shared-mode diagnostic request to one default device period (bounded below by the reported minimum period), and print the requested duration. Re-run the same command to see whether Windows/driver accepts or rounds the request and whether endpoint buffers/padding decrease. This is still a diagnostic change only; no ANC signal is generated.


## WASAPI Default vs Raw capture comparison — implementation added

Added `crates/audio-prototype/src/bin/wasapi-capture-modes.rs`.

The diagnostic opens two shared-mode capture clients on the same physical microphone endpoint at the same time:
- Default client: normal Windows shared-mode processing.
- Raw client: requests `AUDCLNT_STREAMOPTIONS_RAW` through `IAudioClient2::SetClientProperties` before stream initialization.

Both clients use the endpoint mix format and are sampled concurrently to reduce variation from a changing movie or noise source. The program calculates in-memory RMS, peak absolute amplitude, mean/DC offset, min/max, near-full-scale sample count, packet/frame counts, discontinuities and timestamp errors. It writes no audio to disk.

Run after pulling the commit:

```powershell
cargo run -p audio-prototype --bin wasapi-capture-modes -- --input 0 --seconds 30
```

During the test, keep the laptop and microphone stationary and play the same movie/noise source at a normal, safe volume. Do not change the Windows device settings between streams.

Interpretation limits:
- Raw mode requests that Windows bypass system signal-processing effects; it does not disable endpoint-specific always-on APO, driver or hardware processing.
- A Raw-mode request failure is reported explicitly; the tool does not silently fall back and label the stream Raw.
- A difference in RMS/peak alone does not prove noise suppression was active. Gain control, beamforming and other processing can also change signal levels.
- Similar results do not prove the entire capture path is unprocessed.
- This is a digital capture comparison, not a calibrated microphone sensitivity, sound-pressure or ANC-feasibility measurement.
- No anti-noise is generated and no samples are saved.
