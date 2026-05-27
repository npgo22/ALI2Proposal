//! Pressure transducer DAQ firmware - STM32H563RIVx
//!
//! Two ADS131A04 chips on SPI1, both in fixed-frame mode, 4-channel simultaneous.
//! Outputs 8 pressure readings per conversion cycle via defmt/RTT.
//!
//! Pin map (from pressure.ioc):
//!   SPI1_SCK  = PB3   SPI1_MISO = PB4   SPI1_MOSI = PB5
//!   ADC1_nCS  = PC12  ADC1_nDRDY = PB6  ADC1_nRESET = PC13
//!   ADC2_nCS  = PC0   ADC2_nDRDY = PA4  ADC2_nRESET = PA6
//!   FDCAN_STDBY = PC10  USER_LED_1 = PB13

#![no_std]
#![no_main]

use core::cell::RefCell;

use embassy_executor::Spawner;
use embassy_stm32::{
    gpio::{Input, Level, Output, Pull, Speed},
    spi,
    time::Hertz,
};
use embassy_time::Timer;
use embedded_hal_bus::spi::RefCellDevice;
use ads131a04::{Ads131a04, ChannelConfig, Config, Gain, Osr};
use defmt::*;
use {defmt_rtt as _, panic_probe as _};

const PT_GAIN: Gain = Gain::G1;
const ADC_OSR:  Osr  = Osr::Osr400;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // FDCAN standby: drive low to enable the transceiver
    let _fdcan_stdby = Output::new(p.PC10, Level::Low, Speed::Low);
    let mut led = Output::new(p.PB13, Level::Low, Speed::Low);

    // SPI1: CPOL=0, CPHA=1 (Mode 1), 10 MHz
    let mut spi_cfg = spi::Config::default();
    spi_cfg.mode      = spi::MODE_1; // ADS131A04 CPOL=0, CPHA=1
    spi_cfg.frequency = Hertz(10_000_000);
    let spi_bus = RefCell::new(
        spi::Spi::new_blocking(p.SPI1, p.PB3, p.PB5, p.PB4, spi_cfg)
    );

    // Chip-select outputs (de-asserted high at startup)
    let cs1 = Output::new(p.PC12, Level::High, Speed::High);
    let cs2 = Output::new(p.PC0,  Level::High, Speed::High);

    // DRDY inputs (active low, pulled up)
    let drdy1 = Input::new(p.PB6, Pull::Up);
    let drdy2 = Input::new(p.PA4, Pull::Up);

    // Hardware-reset both ADCs simultaneously
    let mut rst1 = Output::new(p.PC13, Level::Low, Speed::Medium);
    let mut rst2 = Output::new(p.PA6,  Level::Low, Speed::Medium);
    Timer::after_millis(1).await;
    rst1.set_high();
    rst2.set_high();
    Timer::after_millis(10).await;

    let cfg = Config {
        osr:      ADC_OSR,
        channels: [ChannelConfig { gain: PT_GAIN }; 4],
    };

    let mut adc1 = Ads131a04::new(RefCellDevice::new_no_delay(&spi_bus, cs1).unwrap());
    let mut adc2 = Ads131a04::new(RefCellDevice::new_no_delay(&spi_bus, cs2).unwrap());
    adc1.reset().unwrap();
    adc1.configure(cfg).unwrap();
    adc2.reset().unwrap();
    adc2.configure(cfg).unwrap();

    info!("PT firmware ready");
    led.set_high();

    loop {
        // Read ADC1 when its DRDY asserts.
        if drdy1.is_low() {
            match adc1.read_all() {
                Ok(s) => info!(
                    "PT1 ch[0..3]: {=i32} {=i32} {=i32} {=i32}",
                    s.ch[0], s.ch[1], s.ch[2], s.ch[3]
                ),
                Err(_) => error!("PT1 SPI error"),
            }
        }
        // Read ADC2 when its DRDY asserts.
        if drdy2.is_low() {
            match adc2.read_all() {
                Ok(s) => info!(
                    "PT2 ch[0..3]: {=i32} {=i32} {=i32} {=i32}",
                    s.ch[0], s.ch[1], s.ch[2], s.ch[3]
                ),
                Err(_) => error!("PT2 SPI error"),
            }
        }
        // Yield to avoid starving the executor between conversions.
        Timer::after_micros(100).await;
        led.toggle();
    }
}
