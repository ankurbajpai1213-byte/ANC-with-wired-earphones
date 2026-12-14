use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait};

fn print_input_devices(host: &cpal::Host) -> Result<()> {
    println!("INPUT DEVICES");
    let default_name = host.default_input_device().and_then(|d| d.name().ok());
    for (index, device) in host.input_devices()?.enumerate() {
        let name = device.name().unwrap_or_else(|_| "<unknown>".into());
        let default = if default_name.as_deref() == Some(name.as_str()) { " [DEFAULT]" } else { "" };
        println!("\n  [{index}] {name}{default}");
        match device.default_input_config() {
            Ok(config) => println!("      Default: {} Hz, {} channel(s), {:?}", config.sample_rate().0, config.channels(), config.sample_format()),
            Err(error) => println!("      Default config unavailable: {error}"),
        }
        match device.supported_input_configs() {
            Ok(configs) => {
                for config in configs {
                    println!(
                        "      Supported: {}-{} Hz, {} channel(s), {:?}",
                        config.min_sample_rate().0,
                        config.max_sample_rate().0,
                        config.channels(),
                        config.sample_format()
                    );
                }
            }
            Err(error) => println!("      Supported configs unavailable: {error}"),
        }
    }
    Ok(())
}

fn print_output_devices(host: &cpal::Host) -> Result<()> {
    println!("\nOUTPUT DEVICES");
    let default_name = host.default_output_device().and_then(|d| d.name().ok());
    for (index, device) in host.output_devices()?.enumerate() {
        let name = device.name().unwrap_or_else(|_| "<unknown>".into());
        let default = if default_name.as_deref() == Some(name.as_str()) { " [DEFAULT]" } else { "" };
        println!("\n  [{index}] {name}{default}");
        match device.default_output_config() {
            Ok(config) => println!("      Default: {} Hz, {} channel(s), {:?}", config.sample_rate().0, config.channels(), config.sample_format()),
            Err(error) => println!("      Default config unavailable: {error}"),
        }
        match device.supported_output_configs() {
            Ok(configs) => {
                for config in configs {
                    println!(
                        "      Supported: {}-{} Hz, {} channel(s), {:?}",
                        config.min_sample_rate().0,
                        config.max_sample_rate().0,
                        config.channels(),
                        config.sample_format()
                    );
                }
            }
            Err(error) => println!("      Supported configs unavailable: {error}"),
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let host = cpal::default_host();
    println!("Audio host: {:?}", host.id());
    print_input_devices(&host).context("Could not enumerate input devices")?;
    print_output_devices(&host).context("Could not enumerate output devices")?;
    println!("\nNote: device enumeration does not measure end-to-end latency or prove ANC feasibility.");
    Ok(())
}
