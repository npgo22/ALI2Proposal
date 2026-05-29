# max31856

Driver for the Analog Devices [MAX31856] Precision Thermocouple-to-Digital Converter.

[MAX31856]: https://www.analog.com/media/en/technical-documentation/data-sheets/MAX31856.pdf

Communicates over SPI Mode 1 or Mode 3 (CPOL=0/CPHA=1 or CPOL=1/CPHA=1).
This crate exports [`MODE`] (= Mode 3) for convenience.

## Quick start

```rust,ignore
use max31856::{Config, Max31856, ThermocoupleType};

// `spi` implements `embedded_hal::spi::SpiDevice` (includes chip-select management).
let mut tc = Max31856::new(spi);
tc.configure(Config::default().thermocouple_type(ThermocoupleType::K)).unwrap();

let raw = tc.thermocouple_temp_raw().unwrap();
// Convert raw counts to °C: temp_c = raw as f32 / 128.0
```

## Raw counts

The driver intentionally returns raw counts rather than floating-point temperatures.
On a bare-metal `no_std` target without an FPU, converting in firmware would be
expensive. Convert on the host side:

| Reading | Conversion |
|---------|-----------|
| `thermocouple_temp_raw()` → `i32` | `temp_c = raw as f32 / 128.0` |
| `cold_junction_temp_raw()` → `i16` | `temp_c = raw as f32 / 256.0` |

## Board usage — ground-station-thermocouples-2A

| Signal | Pin | Notes |
|--------|-----|-------|
| SPI1_SCK | PB3 | |
| SPI1_MISO | PB4 | |
| SPI1_MOSI | PB5 | |
| ADC1 nCS | PC12 | |
| ADC1 nDRDY | PB6 | active-low |
| ADC1 RESET | PC13 | active-low hardware reset |
| ADC1 nDONE | PB7 | FAULT output from MAX31856 |
| ADC2 nCS | PC0 | |
| ADC2 nDRDY | PA4 | active-low |
| ADC2 nRESET | PA6 | active-low hardware reset |
| ADC2 nDONE | PA5 | FAULT output from MAX31856 |
