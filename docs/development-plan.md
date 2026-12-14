# Development Plan — Adaptive Noise Reduction First, ANC Research Gated

## Sprint 1 — usable tonal signal-noise-reduction MVP
- [x] Add an experimental adaptive tonal reducer module with enable/bypass, bounded coefficient state and finite-input handling.
- [ ] Validate algorithm on synthetic tones plus mixed speech/noise fixtures.
- [ ] Verify bypass is transparent and reset behaves correctly.
- [ ] Connect processed reference-mic samples to an explicitly selected monitor-output path, initially at conservative output level.
- [ ] Add a true immediate mute/bypass control and output clipping/stream-fault shutdown.
- [ ] Compare clean input, processed output and speech artefacts using listening tests.
- [ ] Measure Windows monitor latency and CPU use.
**Exit gate:** useful, repeatable reduction of steady tonal components without unacceptable speech degradation or unstable output.

## Sprint 2 — practical Windows product
- [ ] Device selection and processing controls.
- [ ] Clear modes: Off, Tonal reduction (experimental), later Broadband (experimental).
- [ ] Local-only processing; no audio storage/upload by default.
- [ ] Packaging and simple Windows UI after audio path is stable.
- [ ] Optional virtual microphone/communications routing only after Windows routing feasibility is confirmed.

## Sprint 3 — broader signal noise reduction
- [ ] Evaluate spectral subtraction / Wiener or neural suppression for stationary broadband noise.
- [ ] Measure speech quality, intelligibility, latency and artefacts.
- [ ] Explicitly exclude promises for impulsive hammering, honks and arbitrary transients.

## Separate ANC feasibility track
- [ ] Obtain shared-clock/timestamped capture of reference and target-position error signal.
- [ ] Measure coherence between laptop reference microphone and sound at the listening position.
- [ ] Estimate complete output-to-error secondary path, including phase and delay.
- [ ] Validate with independent measurement microphone.
- [ ] Go/no-go by exact hardware and geometry. No live FxLMS output before all gates pass.

## Current confirmed hardware facts
- [x] Laptop microphone array + EarPods inline microphone + EarPods output ran concurrently for 30 seconds at 48 kHz with no reported stream fault.
- [x] Rust FxLMS synthetic convergence regression passed on the user's Windows run.
- [x] A tonal reducer DSP module exists, but has not yet been integrated into a playback path or validated perceptually.
- [x] All earlier calibration programs were experimental; their RMS/lock-in readings are not a calibrated secondary-path measurement.

## Release rule
Never label microphone signal cleanup as acoustic ANC. Never claim cancellation at the listener's ear without independent acoustic measurements.
