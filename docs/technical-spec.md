# Technical Specification — Universal Noise Reduction

**Status:** Initial engineering baseline  
**Version:** 2.0  
**Platform sequence:** Windows → macOS → Linux; browser companion in parallel after desktop audio proof  
**Product name:** TBD

## 1. Product objective

Build the best practical noise-reduction experience using ordinary computer microphones and existing wired, USB or Bluetooth earphones. The product combines dependable sound masking and environmental analysis with experimental, hardware-dependent active noise cancellation (ANC).

The product must not promise that genuine ANC works on every computer/earphone combination. Hardware compatibility is measured and disclosed.

## 2. Product principles

1. No proprietary headphones or mandatory external microphone.
2. Local audio processing by default.
3. Masking remains useful when ANC is unavailable.
4. ANC is disabled unless a hardware configuration passes stability and acoustic validation.
5. No unbounded gain, automatic loudness escalation or unstable adaptive filter.
6. Desktop and browser capabilities are described separately.

## 3. User-facing capabilities

### P0 — Desktop foundation
- Enumerate input and output devices.
- Select microphone and earphone output.
- Capture ambient microphone audio.
- Display input signal level and clipping status.
- Generate low-level brown/pink/white noise.
- Manual masking level with conservative ceiling.
- Immediate mute/stop.
- No audio recording or network upload by default.

### P1 — Adaptive masking
- RMS and peak level estimation.
- Frequency-band and spectral analysis.
- Continuous/intermittent noise characterisation.
- Optional lightweight noise classification.
- User-controlled adaptive masking with smoothing and hard output limits.
- Presets and focus sessions.

Adaptive masking is not ANC. It makes external noise less perceptually prominent by adding sound.

### P1 — Experimental ANC research
- Reference microphone acquisition.
- Secondary-path estimation.
- FxLMS research implementation.
- Error microphone input where hardware provides a suitable measurement near the ear.
- Stability monitoring, coefficient bounds and immediate bypass.
- Acoustic measurement at the listening position.
- Explicit states: unavailable, experimental, validated for tested configuration.

No ANC signal is sent to a user's earphones until the test harness has a validated safe output path and repeatable acoustic test results.

### P2 — Browser companion
- Microphone capture through explicit browser permission.
- AudioWorklet-based masking and analysis.
- User-selected browser output where supported.
- No claim of unrestricted system-audio capture.
- No promise of equivalent native ANC performance.

### P2 — Additional operating systems
- macOS Core Audio adapter.
- Linux PipeWire/ALSA adapter.
- Shared DSP logic where platform-independent.

## 4. Proposed architecture

- **Desktop shell:** Tauri 2 + React + TypeScript.
- **Core and DSP:** Rust.
- **Windows audio:** WASAPI through a platform audio adapter.
- **macOS audio:** Core Audio adapter.
- **Linux audio:** PipeWire, with ALSA compatibility as appropriate.
- **Browser:** Web Audio API and AudioWorklet.
- **Local settings:** SQLite when persistent settings are introduced.

Keep DSP independent of UI and isolate platform-specific audio APIs behind stable interfaces.

## 5. Audio pipeline

### Baseline masking path
Input microphone → level/spectrum analysis → masking controller → noise generator → safety limiter → output device.

### Experimental ANC path
Reference microphone → reference conditioning → adaptive controller (FxLMS candidate) → safety/stability gate → output transducer. An error microphone near the listening position is required for closed-loop adaptation and objective residual-noise measurement. Without one, only limited feedforward experiments are possible and performance is highly dependent on the acoustic path.

### Latency
Measure capture-to-playback latency on each device configuration. Do not infer end-to-end latency from buffer size alone. Bluetooth is a separate compatibility class because codec and transport buffering can make cancellation impractical.

## 6. Safety and privacy requirements

- Hard digital output ceiling and conservative defaults.
- Smooth gain changes; no sudden volume jumps.
- Immediate mute and bypass.
- Disable ANC on clipping, device change, stream underrun, unstable coefficients or loss of required input.
- No recording retention by default.
- No microphone upload by default.
- Clear UI label for experimental ANC.
- No medical or hearing-protection claims.

A digital amplitude limit is not a calibrated sound-pressure limit. Actual SPL depends on device gain and transducer sensitivity.

## 7. Acceptance criteria

### Audio engine
- Stable capture and playback on supported device formats.
- No persistent underruns during a 30-minute test.
- Correct device selection and graceful device-disconnect handling.
- Measured input/output latency recorded with test conditions.

### Masking
- Noise profiles play without clipping.
- User-controlled level and hard cap work.
- Environmental analysis does not cause abrupt loudness changes.
- User testing demonstrates reduced perceived distraction without uncomfortable listening levels.

### ANC
- Repeatable controlled acoustic test.
- Measurement microphone positioned at/near the listening position.
- Compare ANC-off and ANC-on spectra under identical source and geometry.
- Report frequency-dependent reduction and any amplification bands.
- Stable operation with no runaway gain or sustained oscillation.
- No “validated” label until configuration-specific acceptance criteria pass.

## 8. Development milestones

1. Audio device and latency feasibility.
2. Stable native capture/playback engine.
3. Environmental analysis.
4. Safe adaptive masking.
5. ANC laboratory prototype and acoustic validation.
6. Windows desktop MVP.
7. Browser masking companion.
8. macOS/Linux ports.
9. External beta and compatibility matrix.

Milestone durations are estimates. ANC feasibility is the largest technical uncertainty and is a go/no-go gate, not a guaranteed deliverable.
