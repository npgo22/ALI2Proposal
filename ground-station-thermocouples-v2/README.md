# Thermocouple DAQ (TC)

4-layer PCB. Measures thermocouple temperatures across the engine and propellant system.

## Microcontroller

**STM32H563RIV6** — Cortex-M33, 250 MHz, 2 MB flash, 640 KB SRAM, VFQFPN68 package.

## Key ICs

| Ref | Part | Function |
|-----|------|----------|
| — | MAX31856 | Thermocouple-to-digital converter with cold-junction compensation |

The MAX31856 supports K, J, T, E, N, S, R, B thermocouple types (configurable per channel).
SPI Mode 1 or 3. Up to 5 MHz clock. 19-bit thermocouple temperature resolution (1/128 °C).

## Firmware

`firmware/thermocouple` — uses `max31856` driver crate.

## KiBot

```sh
kibot -c thermocouple.kibot.yaml
```
