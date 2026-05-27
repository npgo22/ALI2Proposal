# ALI2Proposal

APRL ALI-2 instrumentation and control monorepo — hardware, firmware, and drivers.

## Repository layout

```
crates/                                     Rust workspace (no_std drivers + firmware stubs)
  valve-fsm/                                  Moore FSM for the valve driver
  valve-driver/                               VD firmware binary (STM32H563)
  thermocouple/                               TC firmware binary (STM32H563)
  load-cell/                                  LC firmware binary (STM32H563)
  pressure/                                   PT firmware binary (STM32H563)
  max31856/                                   MAX31856 SPI driver library
  ads131a04/                                  ADS131A04 SPI driver library
  ads124s08/                                  ADS124S08 SPI driver library

valve-driver-v1/                            IPS4140HQ valve driver board (STM32H563)
ground-station-thermocouples-v1/            Legacy TC board (reference; git history preserved)
ground-station-thermocouples-v2/            Current TC board — MAX31856 (STM32H563)
ground-station-loadcells-v1/               Load cell DAQ — ADS124S08 (STM32H563)
ground-station-pressure-transducers-v1/    Pressure transducer DAQ — ADS131A04 (STM32H563)
flight-computer-gps-v1/                    Flight computer / GPS board
chickenstick-locator-v1/                   Early TC + LoRa prototype — STM32L433 (git history preserved)
injector-accelerometer-v1/                 Accelerometer / vibration board

documents/                                 Datasheets and application notes
```

## Quick start

```sh
# Rust checks and tests
make check
make test

# KiBot gerber/BOM output for one board
make kibot-valve-driver

# Run all KiBot jobs
make kibot-all

# Fuzz test the valve FSM
make fuzz

# Generate CHANGELOG.md (requires: cargo install git-cliff)
make changelog
```

## Firmware / driver crates

All crates are `#![no_std]` and use `embedded-hal` 1.0 (`SpiDevice` trait).
Binary crates target the STM32H563RIV6 (Cortex-M33, 250 MHz) and are stubs
pending HAL bringup.

| Crate | Type | Purpose |
|---|---|---|
| `valve-fsm` | library | Moore FSM — valve sequencing and safety interlocks |
| `max31856` | library | MAX31856 thermocouple-to-digital converter driver |
| `ads131a04` | library | ADS131A04 4-ch simultaneous ADC driver |
| `ads124s08` | library | ADS124S08 12-ch precision ADC driver |
| `valve-driver` | binary | Valve driver firmware |
| `thermocouple` | binary | Thermocouple DAQ firmware |
| `load-cell` | binary | Load cell DAQ firmware |
| `pressure` | binary | Pressure transducer DAQ firmware |

## Changelog

Generated with [git-cliff](https://git-cliff.org/) from conventional commits.

```sh
cargo install git-cliff
make changelog
```

## Importing git histories from external repos

For boards that were previously in their own repositories, use `git subtree pull`
to bring in new commits:

```sh
# One-time remote setup (only needed after a fresh clone)
git remote add chickensticks-src /path/to/chickensticks
git remote add thermoboard-src   /path/to/ThermoBoard

# Pull latest commits
make pull-chickensticks
make pull-thermoboard
```

The subtree prefixes are `chickenstick-locator-v1/` and `ground-station-thermocouples-v1/`.
