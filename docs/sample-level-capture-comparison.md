# Sample-level WASAPI capture comparison

## Purpose

Compare Windows shared-mode (Default) microphone capture with a simultaneous WASAPI Raw capture request on the same endpoint. The diagnostic measures waveform similarity after packet-timestamp alignment and reports filtered frequency-band levels.

This is a diagnostic only. It does not generate anti-noise, alter the microphone path, or record audio to disk.

## Build and run (Windows)

From the repository root in PowerShell:

```powershell
git fetch origin
git checkout diagnostic/sample-level-capture-comparison
git pull
cargo run -p audio-prototype --bin wasapi-waveform-compare -- --input 0 --seconds 20 --max-lag-ms 30
```

Use the microphone endpoint index previously enumerated for the Senary Microphone Array. If the index has changed, run the audio device listing command first and substitute the current index. Do not assume endpoint indexes remain stable after reconnecting devices.

## Test setup

1. Keep the laptop, microphone position, and iPad position unchanged.
2. Play the same YouTube song on the iPad at a steady, comfortable volume.
3. Avoid touching the laptop, microphone, table, or cable during capture.
4. Run the command once. Both streams are captured simultaneously.
5. Do not increase playback or headphone volume to unsafe levels.

The program averages the microphone's channels to mono for comparison. Captured samples remain in memory and are discarded when the process exits; no audio file is written.

## What the output means

- **First-packet QPC offset:** estimated starting offset between the two capture streams from their first non-zero packet timestamps.
- **Best residual lag:** small additional sample shift selected by correlation within the configured search window.
- **Pearson correlation:** waveform similarity after alignment. A value close to +1 means the waveforms have similar shape.
- **Difference RMS / relative dB:** residual between aligned samples. More negative relative dB means a smaller residual relative to the Default signal.
- **Raw minus Default level:** overall level difference between the two aligned streams.
- **Filtered frequency bands:** relative levels after identical diagnostic band-pass filters centered at 125, 250, 500, 1,000, 2,000, 4,000 and 8,000 Hz.

## Interpretation cautions

- Near-identical waveforms indicate that the two capture clients received closely matching digital signals in this test. They do not prove that the microphone, firmware, driver, or hardware has no processing.
- A waveform difference does not by itself prove noise suppression. Independent stream timing, gain, resampling, packet discontinuities, beamforming, and endpoint-specific processing can contribute.
- WASAPI Raw requests system signal-processing effects off. Endpoint-specific always-on audio processing may remain.
- Filtered frequency-band values are comparative diagnostics, not calibrated microphone sensitivity or acoustic measurements at the ear.
- This test does not establish active-noise-cancellation feasibility or measure anti-noise performance.

## Report back

Share the complete terminal output. In particular, retain the capture-integrity counts, timestamp alignment, sample-level comparison, and filtered frequency-band table.
