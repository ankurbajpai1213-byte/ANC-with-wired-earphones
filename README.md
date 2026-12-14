# Software-First Active Noise Cancellation

A local-first, cross-platform application whose **primary objective is genuine acoustic Active Noise Cancellation (ANC)** using ordinary microphones and existing wired, USB or Bluetooth earphones wherever the hardware can support it. Sound masking is a secondary fallback, not the product objective.

> **Engineering honesty:** Software cannot guarantee ANC on every arbitrary microphone/earphone combination. ANC depends on reference-signal quality, acoustic geometry, output latency, transducer response and a characterised secondary path. A microphone near the laptop or on an inline cable is not an in-ear error microphone. The application must measure compatibility and never claim cancellation without acoustic validation.

## Product direction

- Windows desktop first; macOS and Linux follow.
- Browser companion later, with clearly stated browser audio-routing and latency limits.
- No proprietary headphones or mandatory customer hardware.
- ANC-first research and implementation; adaptive masking only when ANC is unavailable or ineffective.
- Local processing by default; no microphone recording or upload by default.

## Repository status

Initial Rust audio I/O and masking harness exists. It is a diagnostic foundation only; it does **not** implement ANC.

## Current development priorities

1. Enumerate devices, formats, sample rates and channel layouts.
2. Measure capture-to-playback latency and stream stability.
3. Characterise the reference microphone and output acoustic path.
4. Build a controlled, bounded feedforward FxLMS research prototype.
5. Validate sound-pressure reduction at/near the listener's ear using independent measurement equipment.
6. Add feedback/hybrid ANC only where a suitable error microphone is available.
7. Retain masking as an explicitly labelled fallback.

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
```

The second command runs the **masking diagnostic**, not ANC. Start at low system volume. The digital output ceiling is not a calibrated SPL limit. The `earpath-calibration` command plays seven low-level tones through the selected output while measuring the selected microphone. Set Windows volume low first, hold the inline mic near (not inside) the ear, and stop if uncomfortable. Its digital peak is not an SPL guarantee. `duplex-engine` opens independently selected capture/render devices, reports input RMS, and deliberately sends digital silence. `anc-engine` opens the laptop/reference microphone, EarPods inline/error microphone and EarPods output concurrently, reports both microphone levels, and deliberately keeps output at digital silence. It is the three-stream runtime foundation—not yet an ANC controller or anti-noise generator. Replace device-name fragments with the exact names shown by `--list-devices`.

## Architecture

- `crates/audio-prototype`: current diagnostic capture/playback and masking experiment.
- `crates/audio-prototype/src/bin/mic-correlation.rs`: initial raw-sample correlation experiment; its independently started streams are not sample-synchronised.
- `crates/audio-prototype/src/bin/mic-envelope.rs`: callback-time loudness-envelope comparison.
- `crates/audio-prototype/src/bin/mic-waveform.rs`: short in-memory capture comparing low-frequency waveform structure in early, middle and late windows. Raw samples are not written to disk. Callback timing remains approximate; this is not full-band coherence or an ANC controller.
- `crates/audio-prototype/src/bin/audio-devices.rs`: enumerates available input/output devices and supported sample formats, channel counts and sample-rate ranges; it does not measure latency.
- `crates/audio-prototype/src/bin/duplex-check.rs`: opens a selected input stream and output stream simultaneously, captures input statistics, and sends digital silence to the output. It checks stream operation and callback cadence only.
- `crates/audio-prototype/src/bin/duplex-engine.rs`: fail-safe two-stream engine skeleton with input/output name selection, stream-fault shutdown and digital-silence output. It does not route microphone audio or generate anti-noise.
- `crates/audio-prototype/src/bin/anc-engine.rs`: three-stream runtime foundation for a separate reference microphone, EarPods inline error microphone and EarPods output. It runs all endpoints concurrently, reports independent input levels, stops on stream faults and keeps output silent. It does not yet synchronise samples, estimate the secondary path or generate anti-noise.
- `crates/audio-prototype/src/anc.rs`: bounded FxLMS DSP core with allocation-free sample/block processing, circular histories, output/coefficient limits, non-finite-input reset and deterministic synthetic convergence tests. It is not connected to live audio; caller-supplied sample synchronisation and a measured secondary-path model remain mandatory.
- `crates/audio-prototype/src/audio_sync.rs`: host-monotonic-clock callback-cadence estimator with drift reporting and regression tests. It characterises callback delivery rate only; CPAL callback-arrival timing is not a sample-accurate capture timestamp and is not yet used to align audio.
- `crates/audio-prototype/src/bin/earpath-calibration.rs`: low-level six-tone EarPods output/inline-microphone response check. It reports relative microphone RMS only; it does not estimate phase, a full secondary-path model, calibrated SPL or ANC performance.
- `crates/audio-prototype/src/bin/stream-timestamps.rs`: reports CPAL per-stream input capture-to-callback and output callback-to-playback timestamp intervals while outputting digital silence. These are not an end-to-end round-trip or acoustic latency measurement.
- `crates/audio-prototype/src/bin/wasapi-timing.rs`: Windows-only native WASAPI diagnostic. Reads capture packet QPC timestamps, render audio-clock QPC, device periods, stream-latency estimates and render padding while sending digital silence. It reports a capture-to-render pipeline horizon estimate, not calibrated acoustic latency or proof of ANC.
- `docs/technical-spec.md`: ANC-first technical specification.
- `docs/anc-feasibility.md`: ANC constraints and validation protocol.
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
