# ANC Feasibility and Validation Plan

## Primary research question

Can the application use the microphones and earphones already available to a user to generate anti-noise that measurably reduces sound pressure at/near that user's ear?

This is the primary product question. Masking is a fallback, not a substitute for answering it.

## Physical constraints

ANC is an acoustic control problem, not simple waveform inversion. The controller needs:
- a reference signal sufficiently correlated with the disturbance at the listening position;
- a characterised secondary path from earphone output to the listening position;
- low and predictable end-to-end latency;
- adequate transducer bandwidth and output authority;
- stable control and a way to measure residual sound.

A laptop microphone or inline earphone microphone is not an in-ear error microphone. It is physically separated from the ear and may observe a different acoustic field. An ordinary wired earphone generally does not expose a microphone inside the ear canal. Therefore no universal ANC guarantee is technically defensible.

## Research hypotheses

1. Feedforward cancellation may be possible for some wired-earphone/microphone configurations, particularly for predictable low-frequency disturbances.
2. Microphone distance and spatial coherence may make laptop or inline microphones unsuitable for many users.
3. Latency, earphone fit, transducer response and movement will materially affect performance.
4. Bluetooth will often be a difficult or unsuitable class because of transport and codec buffering.
5. Masking remains useful when the reference signal or acoustic path is unsuitable.

These are hypotheses to test, not product claims.

## Experiment equipment

- Windows laptop.
- Existing wired earphones.
- Laptop microphone and inline earphone microphone, tested independently.
- Repeatable loudspeaker noise source.
- Independent measurement microphone positioned consistently at/near the ear.
- Audio capture/playback and latency measurement tools.

The independent measurement microphone is laboratory test equipment, not a required customer purchase.

## Experimental procedure

1. Record device identities, drivers, sample rates, channel formats and buffers.
2. Measure end-to-end capture-to-output latency.
3. Fix and document loudspeaker, reference microphone, earphone and measurement microphone geometry.
4. Measure baseline sound spectrum at/near the listening position.
5. Measure reference signal correlation with the disturbance at the listening position.
6. Identify the secondary path from output driver to measurement position using a low-level bounded test signal.
7. Implement and test FxLMS offline first.
8. Run a bounded real-time feedforward experiment only after offline stability and routing checks.
9. Measure ANC-on spectrum at the exact same position and geometry.
10. Repeat trials; report frequency-dependent reduction and amplification, latency, movement sensitivity and stability.
11. Repeat for each hardware configuration. Do not generalise one result to all earphones.

## Go/no-go criteria

A configuration may be labelled ANC-validated only if:
- reference signal and secondary path are usable and characterised;
- measured reduction at/near the listening position is repeatable and exceeds measurement variability;
- no unacceptable amplification bands occur;
- controller remains stable under the tested operating conditions;
- output is bounded and immediate bypass works;
- the result is reproducible after restarting the application.

If these criteria fail, ANC remains unavailable for that configuration. Offer masking only as a clearly labelled fallback.

## Safety rules

- Never send a guessed inverse waveform to headphones.
- Do not adapt without a characterised secondary path.
- Bound filter coefficients and output amplitude.
- Disable on clipping, lost reference, device switch, underrun or instability.
- Provide immediate mute/bypass.
- Do not equate masking with ANC or make hearing-protection claims.

## Research outputs

For each tested configuration, record:
- laptop, OS, driver and audio device details;
- microphone and earphone placement;
- sample rate, buffers and measured latency;
- reference-signal correlation;
- secondary-path estimate;
- baseline and ANC-on spectra;
- frequency-dependent attenuation/amplification;
- movement/fit sensitivity;
- stability observations;
- supported/unsupported conclusion.
