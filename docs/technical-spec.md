# Technical Specification — ANC-First Universal Audio Application

**Status:** Engineering baseline  
**Version:** 3.0 — ANC-first  
**Platform sequence:** Windows → macOS → Linux; browser companion after native audio feasibility  
**Product name:** TBD

## 1. Product objective

The primary objective is to actively reduce environmental sound pressure reaching a user's ears by generating an appropriately phased anti-noise signal through their existing earphones. The product should work with ordinary available hardware wherever acoustic and latency conditions permit, without requiring proprietary headphones.

Universal compatibility is a product aspiration, not a technically guaranteed property. The application must assess the actual microphone, output transducer, acoustic geometry and latency. It must report unsupported configurations honestly.

Adaptive sound masking is a secondary fallback. It must never be labelled ANC.

## 2. Product principles

1. Genuine acoustic ANC is the primary engineering objective.
2. No proprietary headset is required by the product vision.
3. Hardware qualification is configuration-specific; do not promise ANC on every device.
4. Local processing by default; no audio recording/upload by default.
5. No unbounded adaptive filter, runaway gain or uncontrolled anti-noise output.
6. Immediate mute/bypass and fail-safe disable are mandatory.
7. Browser and native desktop capabilities must be distinguished.

## 3. User-facing capability priorities

### P0 — Native audio feasibility
- Enumerate input/output devices, formats, sample rates, channels and supported buffer configurations.
- Select reference microphone and earphone output independently.
- Measure round-trip and capture-to-playback latency.
- Detect clipping, underruns, stream discontinuity and device changes.
- Provide a safe bypass/mute path.
- Capture and playback test signals for controlled system identification.

### P1 — Feedforward ANC research prototype
- Acquire a reference signal from the best available ambient microphone.
- Estimate/characterise the secondary path from output transducer to measurement position.
- Implement bounded FxLMS as the first adaptive-control candidate.
- Use conservative output bounds, coefficient bounds and convergence monitoring.
- Initially test on repeatable low-frequency noise in a controlled acoustic setup.
- Do not enable user-facing ANC until independent acoustic measurements demonstrate stable reduction.

### P1 — Hardware suitability and calibration
- Determine whether laptop microphone, inline earphone microphone or another already-present microphone provides a sufficiently correlated reference.
- Characterise earphone fit, seal, output response and acoustic path.
- Where a suitable near-ear error microphone exists, investigate feedback and hybrid ANC.
- Provide configuration states: ANC unavailable, research/experimental, validated for this configuration.
- Revalidate after device changes and relevant geometry changes.

### P2 — Feedback and hybrid ANC
- Feedback ANC uses a microphone measuring residual sound close to the ear.
- Hybrid ANC combines reference feedforward and near-ear feedback.
- Do not imply that an inline voice microphone is equivalent to an in-ear error microphone.
- If no suitable error microphone exists, limit the system to validated feedforward experiments.

### P2 — Secondary adaptive masking
- Brown/pink/white noise and optional soundscapes.
- User-controlled level and conservative output ceiling.
- Optional adaptive level based on environmental analysis.
- Clearly presented as masking, not cancellation.
- Never auto-increase volume without user-set limits.

### P3 — Browser companion
- Explicit microphone permission and Web Audio/AudioWorklet processing.
- Measure browser path latency and output constraints.
- Browser cannot access arbitrary system audio or guarantee exclusive low-latency routing.
- ANC is available only if a browser/device configuration passes the same acoustic validation; otherwise offer masking only.

### P3 — Additional operating systems
- macOS Core Audio adapter.
- Linux PipeWire/ALSA adapter.
- Shared DSP and controller code where platform-independent.

## 4. Architecture

- Desktop shell: Tauri 2 + React + TypeScript.
- Core DSP/control: Rust.
- Windows audio: WASAPI adapter.
- macOS audio: Core Audio adapter.
- Linux audio: PipeWire, with ALSA compatibility as appropriate.
- Browser: Web Audio API + AudioWorklet.
- Settings: SQLite when persistence is introduced.

Separate device I/O, signal conditioning, system identification, ANC control, safety supervision, masking fallback and UI. Real-time audio callbacks must avoid blocking, allocation and locks with unbounded wait.

## 5. ANC signal path

### Feedforward
Reference microphone → conditioning/synchronisation → reference signal → secondary-path model → FxLMS controller → safety supervisor/limiter → earphone output → acoustic path → listening position.

### Feedback
Near-ear error microphone → residual-noise conditioning → feedback controller → safety supervisor → earphone output.

### Hybrid
Combine feedforward prediction with feedback correction only after each path is independently stable and characterised.

### Why microphone placement matters
A laptop microphone or inline cable microphone is physically separated from the ear. It may observe a different acoustic field and may not provide a sufficiently correlated preview of the sound at the eardrum. It cannot be treated as an in-ear error sensor. Ordinary earphones usually do not expose a microphone inside the ear canal.

## 6. Latency and acoustic constraints

- Measure actual capture-to-output latency; buffer size alone is not a sufficient measurement.
- Record sample-rate conversion, driver, device, transport and scheduling contributions.
- Treat Bluetooth as a separate, likely high-latency compatibility class.
- Start with low-frequency, relatively predictable disturbances; broadband/transient noise is harder.
- ANC is most practical where the disturbance is predictable and the earphone provides adequate acoustic isolation and output authority.
- Spatial mismatch, head movement, fit changes and reflections can reduce cancellation or create amplification.

## 7. Safety and privacy

- ANC disabled by default until configuration validation.
- Hard digital output and adaptive-coefficient bounds.
- Smooth transitions; no sudden gain changes.
- Immediate mute/bypass.
- Disable on clipping, underrun, device switch, lost reference, unstable coefficients or failed health checks.
- No recording retention or cloud audio upload by default.
- A digital amplitude limit is not a calibrated sound-pressure limit.
- No medical or hearing-protection claims.

## 8. Acceptance criteria

### Native audio foundation
- Stable capture/playback on supported formats.
- Device selection and graceful device disconnect/recovery.
- Measured latency with documented test conditions.
- No persistent underruns during a 30-minute test.

### ANC
- Independent measurement microphone at/near the listening position.
- Identical source, geometry and output conditions for ANC-off and ANC-on trials.
- Repeatable frequency-dependent reduction beyond measurement variability.
- Report both reduction and any amplification bands.
- Stable controller under tested movement/noise conditions.
- Immediate bypass and automatic disable on fault.
- Compatibility claim limited to the tested device/microphone/earphone configuration.

### Masking fallback
- Clearly distinguished from ANC.
- No clipping, abrupt gain changes or uncontrolled loudness.
- User-controlled level with conservative limit.

## 9. Development milestones

1. Device/format discovery, latency and stream stability.
2. Acoustic measurement harness and microphone suitability assessment.
3. Secondary-path identification.
4. Bounded feedforward FxLMS laboratory prototype.
5. Independent acoustic validation and configuration compatibility report.
6. Windows ANC-first desktop MVP for validated configurations; masking fallback for others.
7. Feedback/hybrid research where suitable near-ear error sensing exists.
8. Browser masking and ANC feasibility assessment.
9. macOS/Linux ports and broader compatibility testing.

ANC feasibility and acoustic validation are critical path gates, not assumed deliverables.
