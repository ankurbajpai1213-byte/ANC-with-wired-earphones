# ANC Feasibility and Validation Plan

## Why this is a hard problem

Active noise cancellation is an acoustic control problem, not simply audio inversion. The controller needs a reference correlated with the disturbance, a known/estimated secondary path from output transducer to listening position, sufficient processing and transducer bandwidth, and a stable control loop.

A microphone on a laptop or on an earphone cable near the user's mouth is not an in-ear error microphone. It cannot directly measure the residual sound at the eardrum. A microphone far from the ear also observes a different acoustic field from the one at the ear.

Ordinary earphones remain the product compatibility goal, but universal genuine ANC cannot be assumed.

## Research hypotheses

1. Feedforward cancellation may be measurable in a controlled setup for some wired earphones and microphone geometries.
2. Performance will be strongly dependent on reference microphone placement, acoustic path, output latency and earphone fit.
3. A single laptop microphone may be useful for noise analysis and adaptive masking even when it is unsuitable for ANC.
4. Bluetooth transport latency is likely to make many configurations unsuitable for effective ANC.

These are hypotheses to test, not product claims.

## Initial experiment

### Equipment
- Windows laptop.
- Existing wired earphones.
- Laptop microphone and earphone microphone, tested separately.
- Repeatable loudspeaker noise source.
- Measurement microphone positioned consistently near the ear/listening position.
- Audio capture and playback measurement software.

No additional customer hardware is required by the product vision. Laboratory measurement equipment may be used during R&D to determine whether an ANC configuration works.

### Procedure
1. Record device identities, sample rates, channel formats and buffer settings.
2. Measure input-to-output latency using a loopback/impulse method.
3. Establish a repeatable noise source and fixed geometry.
4. Measure baseline spectrum at the listening position with processing off.
5. Run a low-level, bounded feedforward experiment only after checking routing and output safety.
6. Measure the spectrum at the same position with the controller enabled.
7. Repeat trials and compare frequency-dependent levels.
8. Test for amplification bands, oscillation, clipping and instability.
9. Record configuration and results; do not generalise beyond tested hardware.

## Go/no-go criteria

Proceed with ANC integration for a device class only if:
- Reduction is repeatable at the listening position.
- Results are better than measurement variability.
- No material amplification occurs in other bands.
- The controller remains stable under expected movement and noise variation.
- Output is bounded and immediate bypass is reliable.

If these criteria are not met, keep that configuration in masking-only mode.

## Safety rules

- Do not send a guessed inverse waveform to headphones.
- Do not adapt an ANC filter without a characterised secondary path.
- Bound coefficients and output amplitude.
- Disable the controller on clipping, lost reference signal, device switch or underrun.
- Provide a physical/keyboard-accessible stop path.
- Never describe masking as ANC.

## Research outputs

For each tested configuration, publish internally:
- Device and driver details.
- Microphone and earphone placement.
- Sample rate and buffer settings.
- Measured end-to-end latency.
- Baseline and processed spectra.
- Frequency-dependent attenuation/amplification.
- Stability observations.
- Supported/unsupported conclusion.
