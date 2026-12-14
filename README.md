# Wired ANC Hardware Prototype — Windows First

A Windows-first research prototype for genuine acoustic Active Noise Cancellation (ANC), with software microphone-noise-reduction experiments kept separate. The immediate objective is a single-ear, wired, low-frequency ANC bench rig using synchronised microphone capture and headphone playback from one audio interface. Software signal processing alone cannot create an acoustic barrier in a room.

> **Engineering honesty:** Software cannot guarantee ANC on every arbitrary microphone/earphone combination. ANC depends on reference-signal quality, acoustic geometry, output latency, transducer response and a characterised secondary path. A microphone near the laptop or on an inline cable is not an in-ear error microphone. The application must measure compatibility and never claim cancellation without acoustic validation.

## Product direction

- Immediate next milestone: obtain suitable shared-clock ANC test hardware and validate one-ear low-frequency cancellation.
- Distinguish microphone cleanup (processed voice/audio signal) from acoustic ANC (physical reduction in sound pressure at the ear).
- No claim that hammer impacts, honks, random speech or broadband room noise can be cancelled by a laptop microphone and ordinary wired EarPods.
- Do not continue tuning the current laptop-microphone + open-fit EarPods setup as the ANC reference platform; its phase-sweep test produced no audible improvement.
- Windows first; defer macOS, Linux and browser until the first Windows mode is useful and validated.
- Local processing by default; no microphone recording or upload by default.

## Next hardware milestone

See [ANC Hardware Prototype Plan](docs/anc-hardware-prototype-plan.md) for the minimum interface, microphones, transducer, safe test arrangement and go/no-go criteria. Do not purchase an interface until its Windows driver, simultaneous input/output support and low-buffer operation are verified.

## Repository status

The repository contains Rust audio I/O diagnostics, a synthetic FxLMS research core, an experimental adaptive tonal-reduction DSP module, and a low-level single-tone phase-sweep experiment. The phase-sweep tool is an experimental acoustic trial, not general ANC and not yet a validated user-facing feature.

## Current development priorities

1. Turn the tonal-reduction DSP into a selectable live microphone-monitor / communications processing mode with bypass and conservative controls.
2. Add broadband noise reduction only where it improves intelligibility without damaging speech quality.
3. Verify the processed signal with recorded/synthetic test fixtures and controlled listening comparisons.
4. Keep physical ANC as a separate feasibility track: common-clock sample capture, reference coherence, measured secondary path and independent ear-position validation.
5. Do not run FxLMS against unsynchronised streams or an unmeasured secondary path.

## Quick start

Prerequisites: stable Rust toolchain, a microphone and an audio output device.

```powershell
cargo run -p audio-prototype -- --list-devices
cargo run -p audio-prototype -- --level 0.01
cargo run -p audio-prototype --bin mic-envelope -- --list-devices
cargo run -p audio-prototype --bin mic-envelope -- --input-a 0 --input-b 1 --seconds 30
cargo run -p audio-prototype --bin mic-waveform -- --input-a 0 --input-b 1 --seconds 15
cargo run -p audio-prototype --bin audio-devices
cargo run -p audio-prototype --bin duplex-check -- --input 0 --output 1 --seconds 30
cargo run -p audio-prototype --bin stream-timestamps -- --input 1 --output 1 --seconds 30
cargo run -p audio-prototype --bin wasapi-timing -- --seconds 30
cargo run -p audio-prototype --bin fxlms-lab
cargo run -p audio-prototype --bin earpath-calibration -- --list-devices
cargo run -p audio-prototype --bin earpath-calibration -- --input "Headset (2- EarPods)" --output "Headset (2- EarPods)"
cargo run -p audio-prototype --bin duplex-engine -- --list-devices
cargo run -p audio-prototype --bin duplex-engine -- --input "Microphone" --output "EarPods" --duration-secs 30
cargo run -p audio-prototype --bin anc-engine -- --list-devices
cargo run -p audio-prototype --bin anc-engine -- --reference "Microphone Array" --error-mic "Headset" --output "Headset" --duration-secs 30
cargo run -p audio-prototype --bin anc-engine -- --reference "Microphone Array" --error-mic "Headset" --output "Headset" --duration-secs 30 --tonal-reduction
cargo run -p audio-prototype --bin tone-cancel-lab -- --reference "Microphone Array" --error-mic "Headset" --output "Headset" --frequency 100 --level 0.005 --seconds-per-phase 2
```

The second command runs the **masking diagnostic**, not ANC. Start at low system volume. The digital output ceiling is not a calibrated SPL limit. The `earpath-calibration` command plays seven low-level tones through the selected output while measuring the selected microphone. Set Windows volume low first, hold the inline mic near (not inside) the ear, and stop if uncomfortable. Its digital peak is not an SPL guarantee. `duplex-engine` opens independently selected capture/render devices, reports input RMS, and deliberately sends digital silence. `anc-engine` opens the laptop/reference microphone, EarPods inline/error microphone and EarPods output concurrently, reports both microphone levels, and deliberately keeps output at digital silence. `--tonal-reduction` runs the experimental tonal reducer on reference-microphone samples in shadow mode and reports raw versus processed RMS; it does not route processed audio to the EarPods. This lets us verify algorithm behaviour before a safe, user-selectable monitor-output path is implemented. Replace device-name fragments with the exact names shown by `--list-devices`. `tone-cancel-lab` is the first audible anti-tone experiment: play a continuous sine tone from a separate source (for example, the iPad), hold the EarPods inline mic steadily near the ear, and let the program sweep 12 output phases while measuring the inline mic. Keep Windows volume at the already-tested setting and do not raise it. The generated output is capped at 0.005 digital peak (default 0.005). It reports the phase with the lowest measured microphone RMS and then returns to silence. The result is only meaningful if the external tone is stable and dominates the measurement; room noise, mic placement and independent device clocks can affect it. A lower RMS is not by itself proof of eardrum-level cancellation.

## Architecture

- `crates/audio-prototype`: current diagnostic capture/playback and masking experiment.
- `crates/audio-prototype/src/bin/mic-correlation.rs`: initial raw-sample correlation experiment; its independently started streams are not sample-synchronised.
- `crates/audio-prototype/src/bin/mic-envelope.rs`: callback-time loudness-envelope comparison.
- `crates/audio-prototype/src/bin/mic-waveform.rs`: short in-memory capture comparing low-frequency waveform structure in early, middle and late windows. Raw samples are not written to disk. Callback timing remains approximate; this is not full-band coherence or an ANC controller.
- `crates/audio-prototype/src/bin/audio-devices.rs`: enumerates available input/output devices and supported sample formats, channel counts and sample-rate ranges; it does not measure latency.
- `crates/audio-prototype/src/bin/duplex-check.rs`: opens a selected input stream and output stream simultaneously, captures input statistics, and sends digital silence to the output. It checks stream operation and callback cadence only.
- `crates/audio-prototype/src/bin/duplex-engine.rs`: fail-safe two-stream engine skeleton with input/output name selection, stream-fault shutdown and digital-silence output. It does not route microphone audio or generate anti-noise.
- `crates/audio-prototype/src/bin/anc-engine.rs`: three-stream runtime foundation for a separate reference microphone, EarPods inline error microphone and EarPods output. It runs all endpoints concurrently, reports independent input levels, stops on stream faults and keeps output silent. It does not synchronise samples or estimate the secondary path.
- `crates/audio-prototype/src/bin/tone-cancel-lab.rs`: low-level single-frequency phase sweep. It generates a bounded anti-tone, sweeps 12 phase offsets and selects the phase with the lowest inline-microphone RMS. It is an experimental narrowband acoustic test, not a general adaptive ANC controller.
- `crates/audio-prototype/src/anc.rs`: bounded FxLMS research core with synthetic convergence tests. It is not connected to live audio; caller-supplied sample synchronisation and a measured secondary-path model remain mandatory.
- `crates/audio-prototype/src/noise_reduction.rs`: experimental causal tonal component estimator/subtractor for a microphone signal. This is software signal cleanup, not acoustic ANC, and still needs robust quality evaluation before user-facing release.
- `crates/audio-prototype/src/audio_sync.rs`: host-monotonic-clock callback-cadence estimator with drift reporting and regression tests. It characterises callback delivery rate only; CPAL callback-arrival timing is not a sample-accurate capture timestamp and is not yet used to align audio.
- `crates/audio-prototype/src/bin/earpath-calibration.rs`: low-level six-tone EarPods output/inline-microphone response check. It reports relative microphone RMS only; it does not estimate phase, a full secondary-path model, calibrated SPL or ANC performance.
- `crates/audio-prototype/src/bin/stream-timestamps.rs`: reports CPAL per-stream input capture-to-callback and output callback-to-playback timestamp intervals while outputting digital silence. These are not an end-to-end round-trip or acoustic latency measurement.
- `crates/audio-prototype/src/bin/wasapi-timing.rs`: Windows-only native WASAPI diagnostic. Reads capture packet QPC timestamps, render audio-clock QPC, device periods, stream-latency estimates and render padding while sending digital silence. It reports a capture-to-render pipeline horizon estimate, not calibrated acoustic latency or proof of ANC.
- `docs/technical-spec.md`: ANC-first technical specification.
- `docs/anc-feasibility.md`: ANC constraints and validation protocol.
- `docs/anc-hardware-prototype-plan.md`: next hardware prototype specification and procurement gates.
- `docs/development-plan.md`: development milestones.

Core DSP is Rust. Desktop shell is planned as Tauri + React. Windows audio I/O is first; macOS Core Audio and Linux PipeWire/ALSA follow. Browser processing uses Web Audio/AudioWorklet and is not assumed to have native ANC parity.

## Safety and privacy

- Never send an arbitrary inverted microphone waveform to headphones.
- ANC remains disabled until the device path is measured and the controller is bounded and validated.
- Immediate mute/bypass is mandatory.
- Disable ANC on clipping, underruns, device changes, lost reference signal or instability.
- No recording retention or cloud audio upload by default.
- No medical or hearing-protection claims.

## Validation standard

ANC success means repeatable, frequency-dependent acoustic reduction measured at/near the listening position under controlled, documented conditions—not merely a changed microphone RMS value elsewhere.
