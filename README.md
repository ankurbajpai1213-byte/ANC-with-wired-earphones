# Universal Noise Reduction

A local-first, cross-platform audio application exploring the best practical noise-reduction experience with ordinary microphones and earphones.

> **Important:** The first prototype is an ambient sound-masking experiment, not active noise cancellation (ANC). Playing inverse audio from a microphone near a laptop or mouth does not reliably cancel sound at the listener's eardrum. Genuine ANC requires a suitable reference signal, a characterised acoustic path, sufficiently low latency, and usually an error microphone near the ear.

## Product direction

- **Windows first**, followed by macOS and Linux.
- Desktop application first; browser companion later.
- No proprietary headphones or mandatory external microphone.
- Reliable sound masking and environmental analysis as the baseline.
- Experimental ANC only on hardware configurations that pass acoustic validation.

## Repository status

This repository is at the initial engineering-prototype stage.

### Current milestone

The first executable prototype is a Rust command-line audio test harness that:
- lists available audio devices;
- captures microphone input and reports its RMS level;
- plays low-level brown-noise masking through the selected default output;
- keeps capture and playback separate from any ANC claims.

## Quick start

Prerequisites:
- Rust toolchain (stable)
- A microphone and an audio output device
- On Windows, the standard Windows audio stack and device drivers

Run:

```powershell
cargo run -p audio-prototype -- --list-devices
cargo run -p audio-prototype -- --level 0.015
```

Start at a low listening volume. The application limits its digital output level, but actual sound pressure depends on the operating system, device and earphones. Stop immediately if the sound is uncomfortable.

The first prototype currently expects the default input and output devices to expose 32-bit floating-point audio streams. Device-format support will be expanded after the first hardware test.

## Architecture

- `crates/audio-prototype`: initial Rust audio capture/playback experiment.
- `docs/technical-spec.md`: product and engineering specification.
- `docs/anc-feasibility.md`: ANC constraints, test method and go/no-go criteria.

The long-term architecture separates platform audio I/O, noise analysis, masking, experimental ANC, calibration and safety control. The desktop and browser interfaces will consume different platform adapters; the browser cannot access arbitrary system audio and will not be represented as equivalent to the native application.

## Safety and privacy

- Microphone audio is processed locally and is not recorded or uploaded by this prototype.
- No ANC algorithm is enabled in this prototype.
- Never route an unvalidated anti-noise signal into headphones.
- Use conservative output levels and retain an immediate stop/bypass path.

## Development status

See the repository issues and milestone documentation for the next steps. Acoustic performance must be measured at the listening position; a lower microphone RMS reading elsewhere is not proof of ANC.
