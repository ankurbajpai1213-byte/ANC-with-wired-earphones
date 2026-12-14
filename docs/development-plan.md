# Development Plan

## Sprint 0 — prove the audio path
- [ ] Install stable Rust toolchain and build tools.
- [ ] Run `cargo run -p audio-prototype -- --list-devices`.
- [ ] Confirm default microphone and earphone output are correct.
- [ ] Run the low-level masking prototype.
- [ ] Confirm microphone RMS changes when the environment changes.
- [ ] Record device formats and driver details.
- [ ] Measure capture-to-output latency with a repeatable loopback test.

## Sprint 1 — harden audio I/O
- Support common integer and floating-point sample formats.
- Add explicit device selection.
- Add stream recovery and device-change handling.
- Add callback-safe shared state and bounded telemetry.
- Add unit tests for noise generators and level controls.

## Sprint 2 — environmental analysis
- Add windowed RMS, peak and FFT spectrum analysis.
- Add frequency-band energy metrics.
- Add noise stability and transient detection.
- Keep raw microphone audio in memory only.

## Sprint 3 — adaptive masking
- Add brown, pink and white noise generators.
- Add user-controlled fixed and adaptive modes.
- Smooth all transitions and enforce hard gain limits.
- Conduct small controlled listening tests.

## Sprint 4 — ANC feasibility
- Measure end-to-end latency per configuration.
- Build a controlled secondary-path identification experiment.
- Prototype FxLMS offline first, then in a bounded real-time harness.
- Use an independent measurement microphone near the listening position.
- Apply go/no-go criteria from `anc-feasibility.md`.

## Sprint 5 — desktop product shell
- Add Tauri 2 and React/TypeScript.
- Expose device, level and session controls.
- Keep audio callbacks independent of UI rendering.
- Add accessibility, keyboard controls and emergency bypass.

## Sprint 6 — browser companion
- Implement Web Audio capture and AudioWorklet masking.
- Explain browser permission and output-routing limitations.
- Do not advertise browser ANC parity.

## Release gates
No public ANC claim until repeatable acoustic tests demonstrate stable reduction at the listening position on the named hardware configurations.
