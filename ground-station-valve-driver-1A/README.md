# Valve Driver (VD)

4-layer PCB. Controls pneumatic solenoid valves for the APRL bipropellant engine.

## Microcontroller

**STM32H563RIV6** - Cortex-M33, 250 MHz, 2 MB flash, 640 KB SRAM, VFQFPN68 package.
Peripherals in use: ETH, FDCAN1, I2C3, USB.

## Key ICs

| Ref | Part | Function |
|-----|------|----------|
| - | IPS4140HQ | Smart quad high-side switch, drives solenoid coils |
| - | ADS131A04 | 4-ch 24-bit simultaneous ADC (current/voltage monitoring) |

The IPS4140HQ provides per-channel overcurrent, overtemperature, and open-load detection.
Its fault status pins are **not read by the FSM** - they are forwarded to telemetry only.
See `crates/valve-fsm` for the FSM design rationale.

## Channel Map

See `crates/valve-fsm/README.md` for the full channel table (G3, G5, A2, L1, K1, L2, K2,
L3, K3, L5, K5, IGN).

## Firmware

`crates/valve-driver` - Embassy async firmware, uses `valve-fsm` and `ads131a04` crates.

## KiBot

```sh
kibot -c valve-driver.kibot.yaml
```

Outputs: schematic PDF, PCB layer PDFs, JLCPCB gerbers + drill + BOM, iBOM, boardview.
