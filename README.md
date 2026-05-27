# ALI2Proposal

APRL ALI-2 instrumentation and control — hardware designs and firmware.

## Repository layout

```
hardware/
  valve-driver/    IPS4140HQ valve driver, STM32H563 — 12-ch pneumatic solenoid control
  thermocouple/    MAX31856 TC board, STM32H563 — thermocouple DAQ
  load-cell/       ADS124S08 LC board, STM32H563 — bridge load cell DAQ
  pressure/        ADS131A04 PT board, STM32H563 — pressure transducer DAQ
  thermoboard/     Legacy TC board (v1, reference only)
  chickensticks/   Early prototype: thermocouple + LoRa, STM32L433
  accel/           Accelerometer board

firmware/
  valve-driver/    Binary crate — valve driver firmware
  thermocouple/    Binary crate — thermocouple DAQ firmware
  load-cell/       Binary crate — load cell DAQ firmware
  pressure/        Binary crate — pressure transducer DAQ firmware
  valve-fsm/       Library crate — no_std Moore FSM for the valve driver
  max31856/        Library crate — MAX31856 SPI driver
  ads131a04/       Library crate — ADS131A04 SPI driver
  ads124s08/       Library crate — ADS124S08 SPI driver
```

## Hardware

Each board directory contains:
- KiCad project (`.kicad_pro`, `.kicad_sch`, `.kicad_pcb`)
- KiBot config (`.kibot.yaml`) for automated DRC, gerber, BOM, iBOM generation
- `README.md` with IC summary

To run KiBot for a board:

```sh
cd hardware/<board>
kibot -c <board>.kibot.yaml
```

## Firmware

The firmware workspace is a standard Cargo workspace. Build from `firmware/`:

```sh
cd firmware
cargo build         # all crates
cargo test          # unit tests (including valve-fsm)
```

Driver crates are `#![no_std]` and built on `embedded-hal` 1.0 `SpiDevice`.
Binary crates target the STM32H563RIV6 (Cortex-M33) and are currently stubs
pending HAL and board bring-up.

### Fuzz testing (valve-fsm)

```sh
cargo install cargo-fuzz
cd firmware/valve-fsm
cargo fuzz run fuzz_fsm
```

## Chip summary

| Driver crate | Chip | Board | Interface |
|---|---|---|---|
| `max31856` | MAX31856 | thermocouple | SPI Mode 3, up to 5 MHz |
| `ads131a04` | ADS131A04 | pressure | SPI Mode 1, 24-bit frame words |
| `ads124s08` | ADS124S08 | load-cell | SPI Mode 1, byte commands |
