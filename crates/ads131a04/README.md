# ads131a04

Driver for the Texas Instruments [ADS131A04] 4-channel, 24-bit, simultaneous-sampling
delta-sigma ADC.

[ADS131A04]: https://www.ti.com/lit/ds/symlink/ads131a04.pdf

## SPI protocol

CPOL=0, CPHA=1 (Mode 1). Commands are 16-bit words packed into the two MSBs of each
24-bit device word (M1 pin tied to GND → 24-bit word length). Every transaction is one
complete data frame under a single CS assertion. This driver uses FIXED=1 (6-word fixed
frame):

```text
TX: [command (3 B)] [zero ×5 (3 B each)]
RX: [status  (3 B)] [CH1–CH4 (3 B each)] [CRC (3 B, ignored)]
```

## Quick start

```rust,ignore
use ads131a04::{Ads131a04, Config, Gain, Osr};

let mut adc = Ads131a04::new(spi);
adc.reset().unwrap();
adc.configure(Config::default()).unwrap();
let samples = adc.read_all().unwrap();
// samples.ch[0..4] are i32 values; full-scale ±(V_REF / gain)
```

## Startup

After power-on the device is locked (READY response = 0xFFdd). Call `reset`
issues `RESET → NULL → UNLOCK` before any register writes.

## Board usage - ground-station-pressure-transducers-1B

| Signal | Pin | Notes |
|--------|-----|-------|
| SPI1_SCK  | PB3  | |
| SPI1_MISO | PB4  | |
| SPI1_MOSI | PB5  | |
| ADC1 nCS  | PC12 | |
| ADC1 nDRDY | PB6 | active-low |
| ADC1 RESET | PC13 | active-low hardware reset |
| ADC1 nDONE | PB7 | conversion-done indicator |
| ADC2 nCS  | PC0  | |
| ADC2 nDRDY | PA4 | active-low |
| ADC2 nRESET | PA6 | active-low hardware reset |
| ADC2 nDONE | PA5 | conversion-done indicator |
