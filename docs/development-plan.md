# Development Plan — ANC First

The primary product outcome is measurable acoustic noise reduction at the listener's ear. The current brown-noise command-line program is only an audio I/O diagnostic and masking fallback; it is not the first ANC milestone.

## Sprint 0 — native audio and latency baseline
- [ ] Build and run the Rust workspace on Windows.
- [ ] Enumerate all input/output devices and supported formats.
- [ ] Add explicit device selection rather than relying only on defaults.
- [x] Run the silent full-duplex stream check for laptop microphone + EarPods output; 30 s, zero reported stream errors.
- [x] Run the silent full-duplex stream check for EarPods microphone + EarPods output; 30 s, zero reported stream errors.
- [x] Probe CPAL per-stream timestamps: output playback estimate available (10.004 ms mean); input capture-to-callback difference unavailable on the tested Windows headset endpoint (all 2,999 intervals unavailable). This is not zero capture latency.
- [x] Implement native WASAPI capture-packet QPC, render audio-clock QPC, device-period, stream-latency and output-padding diagnostic. It uses a common QPC time base to estimate the current capture-to-render presentation horizon; this remains a driver/pipeline estimate, not acoustic latency.
- [ ] Run the native WASAPI diagnostic on the Windows EarPods default endpoints; inspect timestamp validity, packet discontinuities, render clock monotonicity, buffer padding and pipeline horizon.
- [ ] Run the simultaneous WASAPI Default-vs-Raw microphone capture comparison; inspect RMS, peak, DC offset, clipping, discontinuities and whether Raw is accepted by the endpoint.
- [ ] Measure end-to-end acoustic latency using a repeatable calibrated loopback/impulse method; native per-stream estimates and callback cadence alone are not acoustic round-trip latency.
- [ ] Record sample rates, buffers, driver mode, underruns and stream stability.
- [ ] Test laptop microphone and inline earphone microphone separately.
- [ ] Inventory output devices and supported sample formats/rates/channels before full-duplex latency tests.
- [ ] Run the timestamp-aligned loudness-envelope diagnostic with real-world variable audio (e.g. movie dialogue/music).
- [ ] Record envelope correlation and approximate callback-time offset, noting this is not sample-accurate synchronisation.
- [ ] Run the in-memory low-frequency waveform comparison and check whether correlation/lag remain consistent across early, middle and late windows.
- [ ] Treat callback-arrival alignment as approximate; do not infer sample-accurate synchronisation or ANC lead time.
- [ ] Keep masking test available only as a diagnostic/fallback.

**Exit gate:** Stable, measurable, selectable full-duplex audio path with documented latency.

## Sprint 1 — acoustic measurement and microphone suitability
- [ ] Define repeatable noise-source and microphone/earphone geometry.
- [ ] Establish baseline spectrum at/near the listening position with processing off.
- [ ] Measure reference-microphone correlation with the disturbance at the listening position.
- [ ] Determine whether laptop and inline microphones provide a usable reference signal.
- [ ] Record limitations caused by movement, distance and fit.
- [ ] Use an independent measurement microphone for R&D validation.

**Exit gate:** At least one reproducible configuration with a usable reference signal and measurable output path. If none exists with the available setup, document the limitation before implementing real-time cancellation.

## Sprint 2 — secondary-path identification
- [ ] Build low-level test-signal generation with strict output bounds.
- [ ] Estimate the output-transducer-to-measurement-position acoustic path.
- [ ] Validate the estimate against independent measurements.
- [ ] Detect clipping, nonlinearities and changing path conditions.

**Exit gate:** A repeatable secondary-path estimate for a named hardware/geometry configuration.

## Sprint 3 — feedforward FxLMS laboratory prototype
- [x] Implement bounded FxLMS sample/block processing with preallocated circular histories, output/coefficient bounds and fail-closed non-finite handling.
- [x] Add deterministic synthetic convergence, output-bound and invalid-block regression tests (execution on Windows still pending).
- [ ] Validate the Rust test suite on Windows before integrating the controller with live streams.
- [ ] Move to a bounded real-time harness only after offline tests pass.
- [ ] Start with predictable low-frequency noise and fixed geometry.
- [ ] Implement immediate bypass and automatic disable on instability.
- [ ] Compare ANC-off/ANC-on spectra at the same listening position.

**Exit gate:** Repeatable reduction beyond measurement uncertainty, without unacceptable amplification bands or instability.

## Sprint 4 — Windows ANC-first prototype
- [ ] Add a minimal desktop UI for devices, calibration, ANC state and bypass.
- [ ] Show ANC unavailable/experimental/validated states honestly.
- [ ] Re-run validation after device or configuration changes.
- [ ] Retain masking as an explicitly labelled fallback only.
- [ ] Run extended stability and usability tests.

## Sprint 5 — feedback/hybrid research
- [ ] Investigate feedback ANC only with a suitable near-ear error microphone.
- [ ] Combine feedforward and feedback only after independent stability.
- [ ] Validate each hardware class separately.

## Sprint 6 — browser and additional OS
- [ ] Browser AudioWorklet capture/playback and latency study.
- [ ] Browser ANC only if its actual configuration passes acoustic validation.
- [ ] macOS Core Audio port.
- [ ] Linux PipeWire/ALSA port.

## Release gates
No public ANC performance claim until independent acoustic tests show repeatable reduction at/near the listening position for the named configuration. A masking-only configuration must be labelled masking-only.
