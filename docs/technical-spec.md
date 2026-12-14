# Product and Technical Specification — Adaptive Noise Reduction

**Status:** Revised product direction  
**Platform:** Windows first  
**Product name:** TBD

## 1. Product definition

Build useful software noise reduction for audio signals, starting with steady tonal noise (mains hum, fan/engine harmonics) in a microphone-monitor or communications path. Maintain a separate research track for physical acoustic ANC.

These are different products technically:
- **Signal noise reduction:** processes audio captured by a microphone before it is monitored, recorded or transmitted. It can reduce components in that signal, but does not make the room quieter.
- **Acoustic ANC:** plays anti-noise through an earphone/speaker to reduce sound pressure at a specific listening position. It requires a predictable/correlated reference, sufficient preview or predictability, low stable latency, a characterised speaker-to-error-microphone path and a suitable error measurement.

The current laptop microphone array and wired EarPods inline microphone can support software signal-processing experiments. They do not, by themselves, establish a reliable in-ear ANC feedback path.

## 2. Product scope

### P0 — Windows software noise reduction
- Select microphone input and playback/monitor output.
- Start with adaptive tonal noise reduction for steady hum and harmonics.
- Provide explicit bypass, reset and conservative processing strength.
- Keep output gain fixed or user-limited; never auto-raise volume.
- Display input/output clipping and stream health.
- Provide clean microphone monitoring and, later, virtual-microphone integration for communications apps if Windows routing permits.
- Keep speech quality and latency as first-class acceptance criteria.

### P1 — Broader signal noise reduction
- Evaluate spectral noise suppression for relatively stationary broadband noise.
- Add speech-preserving reduction only after objective and listening tests.
- Do not promise removal of impulsive hammering, honks or arbitrary transient sounds.
- State clearly which path is processed (microphone input, monitor output, or application audio); do not imply system-wide audio capture where the platform does not provide it.

### P2 — Acoustic ANC feasibility research
- Capture reference and error signals with a shared clock or reliable hardware timestamps.
- Measure reference-to-ear-position coherence under controlled repeatable noise.
- Characterise output-transducer-to-error-sensor secondary path, including phase and delay.
- Estimate actual end-to-end latency and drift using native timestamp facilities; callback cadence is not sample alignment.
- Keep controller disconnected from live output until the above gates pass.
- Validate ANC-off/on with an independent microphone at/near the listening position.

## 3. Current hardware assessment

Laptop microphone array + wired EarPods + inline cable microphone:
- Plausible for a software microphone noise-reduction prototype.
- May permit controlled tonal reference experiments.
- Not proven suitable for everyday acoustic ANC.
- Inline cable microphone is not an in-ear error microphone; holding it near the ear is a temporary measurement arrangement and is not a stable end-user configuration.
- Open-fit EarPods have limited passive isolation, reducing achievable perceived reduction even where electronic cancellation is possible.

## 4. Architecture

- Core DSP: Rust.
- Windows audio I/O: CPAL/WASAPI, with a future dedicated WASAPI engine for common-clock capture/render where needed.
- Separate modules: device I/O, signal noise reduction, ANC research controller, safety supervision and UI.
- Real-time callbacks must avoid blocking, dynamic allocation and locks with unbounded wait.
- Windows desktop UI follows only after a useful and validated processing path exists.

## 5. Safety, privacy and honesty

- No arbitrary inverse-microphone playback.
- No live ANC without measured secondary path, timestamp alignment and independent acoustic validation.
- Hard output limits, immediate mute/bypass and fault shutdown.
- No audio retention or cloud upload by default.
- A digital amplitude limit is not a calibrated sound-pressure limit.
- No medical or hearing-protection claims.
- Label tonal reduction as microphone/audio signal processing, not room noise cancellation.

## 6. Acceptance criteria

### Software noise reduction
- Processing can be bypassed instantly and bypass is bit-transparent.
- Stable output with no NaN/Inf, clipping or runaway coefficients.
- Tonal test fixtures show repeatable reduction at targeted frequencies.
- Speech/noise listening tests document artefacts and intelligibility.
- End-to-end monitor latency and CPU usage measured on Windows.
- User can select device and processing strength without unexpected level changes.

### Acoustic ANC
- Shared-clock or timestamp-aligned reference/error streams.
- Measured reference coherence at target location.
- Measured secondary path including phase/delay.
- Independent ear-position microphone confirms repeatable reduction beyond measurement variability.
- No unacceptable amplification bands; immediate bypass and stable operation.
- Compatibility claim limited to the exact tested hardware/geometry.

## 7. Release sequence

1. Windows tonal microphone-noise-reduction MVP.
2. Speech-preserving broadband reduction assessment.
3. Desktop interface and communications routing.
4. Acoustic ANC feasibility decision by hardware configuration.
5. Only if feasibility gates pass: controlled low-frequency ANC experiment.
6. Additional platforms after Windows product value is demonstrated.
