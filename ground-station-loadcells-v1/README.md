# Load Cell DAQ (LC)

4-layer PCB. Reads bridge-type load cells (thrust, weight).

## Microcontroller

**STM32H563RIV6** - Cortex-M33, 250 MHz, 2 MB flash, 640 KB SRAM, VFQFPN68 package.

## Key ICs

| Ref | Part | Function |
|-----|------|----------|
| - | ADS124S08 | 12-ch 24-bit precision delta-sigma ADC with integrated PGA and excitation current sources |

The ADS124S08 supports up to 12 single-ended or 6 differential channels, PGA gain 1–128,
and built-in excitation current sources (IDAC1/IDAC2) for bridge sensor excitation.
SPI Mode 1. Data rate 2.5 SPS – 4 kSPS.

## Firmware

`crates/load-cell` - Embassy async firmware, uses `ads124s08` driver crate.

## KiBot

```sh
kibot -c load-cell.kibot.yaml
```
