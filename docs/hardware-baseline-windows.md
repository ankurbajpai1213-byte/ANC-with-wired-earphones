# Hardware Baseline — Windows Feasibility Session

**Test platform:** Windows 11, Lenovo IdeaPad Slim 5 16IMH9  
**CPU:** Intel Core Ultra 5 125H  
**RAM:** 16 GB  
**Audio host:** WASAPI  
**Test date:** 2026-12-14

## Enumerated devices

### Inputs

| Index | Device | Default | Format | Channels | Sample rate |
|---:|---|---|---|---:|---:|
| 0 | Microphone Array (Senary Audio) | No | F32 | 2 | 48,000 Hz |
| 1 | Headset (2-AirPods) | Yes | F32 | 2 | 48,000 Hz |

Both devices report support for U8, I16, I32 and F32 at 48,000 Hz, two channels.

### Outputs

| Index | Device | Default | Format | Channels | Sample rate |
|---:|---|---|---|---:|---:|
| 0 | Speakers (Senary Audio) | No | F32 | 2 | 48,000 Hz |
| 1 | Headset (2-AirPods) | Yes | F32 | 2 | 48,000 Hz |

Both devices report support for U8, I16, I32 and F32 at 48,000 Hz, two channels.

**Physical headset reported by user:** Apple wired EarPods through a USB-C adapter. Windows names the endpoint "Headset (2-AirPods)". The endpoint label is not proof that the physical device is Bluetooth.

## Existing microphone experiments

### Raw independent-stream correlation
- Maximum absolute cross-correlation: 0.0608
- Approximate relative lag: 49 ms
- Not reliable for ANC conclusions because independently started streams were compared without a shared sample clock.

### Callback-timestamped loudness envelopes
- Best absolute envelope correlation: 0.2770
- Approximate envelope offset: 640 ms
- 20 ms windows, 30 s capture
- Callback-arrival timestamps are coarse and not sample-accurate.

### Low-frequency waveform screening
- Early segment: correlation -0.2346, reported best lag 60 ms
- Middle segment: correlation 0.4074, reported best lag 62 ms
- Late segment: correlation 0.6228, reported best lag 82 ms
- Approximate callback-start difference: 217.7 ms
- Signals were block-averaged to approximately 1 kHz.
- This is not full-band coherence, sample-accurate synchronisation, or a measurement of reference lead time at the eardrum.

## Interpretation

1. The Windows audio stack exposes both the laptop microphone array and headset microphone as 48 kHz, stereo, F32 endpoints.
2. The headset endpoint is the default input and output.
3. Device enumeration does not measure capture-to-playback latency, DAC/ADC latency, acoustic propagation, or ANC feasibility.
4. The current measurements do not establish that either microphone is a usable feedforward reference.
5. The EarPods inline microphone is not a near-ear residual-error microphone. It must not be treated as an in-ear feedback sensor.
6. The next engineering task is a proper Windows full-duplex timing/loopback harness and a documented acoustic measurement plan. Callback timestamps alone are insufficient.
7. No anti-noise output or adaptive ANC controller should be enabled on the basis of these screening tests.

## Next test requirements

- Select the headset input and output explicitly.
- Use WASAPI-supported capture/render timing or a calibrated physical loopback method; do not label callback scheduling intervals as end-to-end latency.
- Record device period/buffer configuration, stream start/stop timing, underruns and discontinuities.
- For acoustic secondary-path validation, use a measurement microphone at a repeatable position close to the listening position. The inline EarPods microphone cannot supply that measurement.
- Keep test tones at conservative levels, provide immediate stop/mute, and do not run adaptive anti-noise during feasibility measurements.
