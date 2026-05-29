# ads124s08

Driver for the Texas Instruments [ADS124S08] 12-channel, 24-bit precision delta-sigma ADC.

[ADS124S08]: https://www.ti.com/lit/ds/symlink/ads124s08.pdf

## SPI protocol

Uses SPI Mode 1 (CPOL=0, CPHA=1). Commands are single bytes; `RREG`/`WREG` take two
command bytes followed by data. Conversion data is read with the `RDATA` command (0x12),
which returns 3 bytes of 24-bit two's-complement data.

## Quick start

```rust,ignore
use ads124s08::{Ads124s08, Config, DataRate, Gain, Input};

let mut adc = Ads124s08::new(spi);
adc.reset().unwrap();

let cfg = Config::default()
    .mux(Input::Ain0, Input::Aincom)
    .gain(Gain::G1)
    .data_rate(DataRate::Sps20);
adc.configure(&cfg).unwrap();
adc.start().unwrap(); // begin continuous conversions

// Poll DRDY (active-low) externally, then:
let raw = adc.read_data().unwrap();
// Convert to voltage: V = (raw as f32 / 8_388_607.0) * v_ref / gain
```

## Board usage - ground-station-loadcells-1A

| Signal | Pin | Notes |
|--------|-----|-------|
| SPI1_SCK  | PB3  | |
| SPI1_MISO | PB4  | |
| SPI1_MOSI | PB5  | |
| ADC_CS    | PB6  | active-low chip select |
| ADC_START | PB7  | drive HIGH for continuous conversions |
| ADC_DRDY  | PC12 | active-low data ready |
| ADC_RESET | PC14 | active-low hardware reset |
