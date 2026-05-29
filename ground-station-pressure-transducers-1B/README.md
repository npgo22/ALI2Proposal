# Pressure Transducer DAQ (PT)

4-layer PCB. Reads pressure transducers across the propellant and pressurant system.

## Microcontroller

**STM32H563RIV6** - Cortex-M33, 250 MHz, 2 MB flash, 640 KB SRAM, VFQFPN68 package.

## Key ICs

| Ref | Part | Function |
|-----|------|----------|
| - | ADS131A04 | 4-ch 24-bit simultaneous-sampling delta-sigma ADC |

The ADS131A04 samples all 4 channels simultaneously, which eliminates phase error between
channels. PGA gain 1–128 per channel. Data rate up to 32 kSPS. SPI Mode 1.

## Firmware

`crates/pressure` - Embassy async firmware, uses `ads131a04` driver crate.

## KiBot

```sh
kibot -c pressure.kibot.yaml
```
