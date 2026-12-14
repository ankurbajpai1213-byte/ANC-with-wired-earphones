# ANC Hardware Prototype Plan

## Decision

Stop extending the laptop-microphone + EarPods experiment. Keep that setup as a software-development fallback, but do not use it as the reference ANC platform. The next prototype is a **single-ear, wired, low-frequency ANC bench rig** using one shared-clock USB audio interface.

This is a hardware feasibility prototype, not a claim that software can make arbitrary earphones universally ANC-compatible.

## Why the current setup is being retired

- The laptop microphone, EarPods inline microphone and EarPods output ran concurrently, but their streams were not sample-synchronised.
- The inline microphone is on the cable, outside the ear canal. It is not a stable measurement of residual sound at the eardrum.
- The open-fit EarPods do not provide a consistent acoustic seal.
- The 100 Hz phase sweep did not produce an audible improvement. Its small microphone-level change does not establish useful cancellation.
- The measured Windows capture/render timing is not sufficiently characterised to support a live adaptive controller.

No more phase sweeps or laptop/EarPods timing diagnostics are required for this hardware decision.

## Minimum prototype hardware

Use one USB audio interface for **all** microphone inputs and the headphone output. This keeps capture and playback on one device clock.

| Component | Minimum requirement | Purpose |
|---|---|---|
| USB audio interface | Windows ASIO driver (or reliable WASAPI exclusive mode); 48 kHz; two independent mic/line inputs; two independent outputs; direct headphone output; adjustable low buffer sizes | Common-clock capture and playback |
| Reference microphone | Small omnidirectional measurement microphone, connected to input 1 | Captures the incoming disturbance before it reaches the ear |
| Ear-position error microphone | Purpose-built probe microphone / probe-tube measurement microphone, connected to input 2 | Measures residual sound at the ear-position target |
| Output transducer | Wired, sealed in-ear monitor or closed-back headphone with a predictable fit | Produces the anti-noise |
| Test source | A separate speaker producing a repeatable low-frequency test tone or fan-like noise | Controlled acoustic disturbance |
| Measurement fixture | Ear simulator / acoustic coupler where available | Repeatable and safer initial transducer testing |

A 2-input / 2-output interface is sufficient for a **mono, one-ear** first prototype if its headphone output can be driven independently and safely. A 4-input / 4-output interface is preferable if the chosen device's routing or headphone output prevents the required independent paths.

## Important placement and safety constraints

- Do not insert a generic microphone, bare capsule, wire or improvised probe into the ear canal.
- Use a purpose-built probe microphone and follow its manufacturer's fitting instructions; otherwise use an ear simulator/coupler for bench work.
- Start with the output muted. Establish a conservative, measured acoustic level before any audible test.
- Do not increase headphone volume to compensate for weak measurements.
- Add a physical mute/bypass that immediately disconnects or silences the anti-noise path.
- Stop on discomfort, unexpected tones, clipping, stream faults or unstable output.
- The prototype is not hearing protection and must never be used to mask alarms, traffic or other safety-critical sounds.

## Signal architecture

```
External disturbance
      |
      +----> Reference microphone (Input 1) -----------+
      |                                                |
      +----> Ear / coupler acoustic path               |
                         |                              |
                         v                              v
                 Error microphone (Input 2)      ANC controller
                         ^                              |
                         |                              v
                  Residual sound <--- Earphone <--- Output 1
```

Both microphone channels and the output must use the same audio interface and sample clock. The controller remains disconnected from live output until input alignment, output-to-error secondary-path measurement and safety limits are implemented.

## Software work after the hardware is available

1. Add a dedicated Windows ASIO/WASAPI-exclusive backend for the selected interface.
2. Capture both microphone channels and render output from the same device clock.
3. Verify channel mapping, sample rate, buffer size, clipping and stream-fault handling.
4. Measure the output-to-error-microphone secondary path at a safe, calibrated level.
5. Measure reference-to-error coherence for a small set of controlled low-frequency disturbances.
6. Implement a conservative, bounded narrowband controller first; keep the output muted by default.
7. Compare ANC off/on using the error microphone and an independent measurement channel. Require repeatable reduction at the target position, with no material amplification at adjacent frequencies.
8. Only after this passes, consider a broader feedforward FxLMS controller.

## Go / no-go criteria

Proceed with live acoustic ANC only if all are true:

- The reference microphone contains a useful preview/correlated component of the disturbance at the ear.
- Reference and error samples are synchronised from one hardware clock.
- The output-to-error secondary path is measured and stable for the chosen fit.
- The controller can reduce the target disturbance repeatably without unsafe output or unstable amplification.
- Independent measurement confirms the reduction; a change in an uncalibrated inline-microphone RMS alone is insufficient.

If these criteria fail, do not keep tuning the algorithm. Reconsider the microphone position, acoustic seal, transducer or the ANC use case.

## What is deliberately out of scope

- Universal compatibility with arbitrary Bluetooth/wired headphones.
- Cancelling impulsive honks, hammer strikes or unpredictable broadband sounds with a laptop microphone.
- Two-ear or multi-user operation.
- macOS, Linux, browser or mobile support.
- Hearing-protection or medical claims.

## Procurement rule

Do not buy an interface based only on the number of sockets or advertised "low latency". Before purchase, verify that its Windows driver supports simultaneous two-channel capture and playback at 48 kHz, exposes a selectable small buffer, and allows the headphone/output routing needed for the diagram above. Select the exact model only after confirming the user's budget and local availability.
