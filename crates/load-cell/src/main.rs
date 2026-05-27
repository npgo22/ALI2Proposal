//! Load cell DAQ firmware - STM32H563RIVx
//!
//! Two ADS124S08 chips on SPI1, one differential channel each, continuous
//! conversion. Logs raw 24-bit counts via defmt/RTT.
//!
//! Pin map (from load-cell.ioc):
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
use ads124s08::{Ads124s08, Config, DataRate, Gain, Input as AdcInput, Reference};
use defmt::*;
use {defmt_rtt as _, panic_probe as _};

/// ADC1: Ain0(+) / Ain1(−)  - adjust for actual load cell wiring.
const ADC1_MUX_P: AdcInput = AdcInput::Ain0;
const ADC1_MUX_N: AdcInput = AdcInput::Ain1;
/// ADC2: Ain0(+) / Ain1(−)
const ADC2_MUX_P: AdcInput = AdcInput::Ain0;
const ADC2_MUX_N: AdcInput = AdcInput::Ain1;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    let _fdcan_stdby = Output::new(p.PC10, Level::Low, Speed::Low);
    let mut led = Output::new(p.PB13, Level::Low, Speed::Low);

    // SPI1: ADS124S08 Mode 1, up to 25 MHz - use 10 MHz for reliability
    let mut spi_cfg = spi::Config::default();
    spi_cfg.mode      = spi::MODE_1; // ADS124S08 CPOL=0, CPHA=1
    spi_cfg.frequency = Hertz(10_000_000);
    let spi_bus = RefCell::new(
        spi::Spi::new_blocking(p.SPI1, p.PB3, p.PB5, p.PB4, spi_cfg)
    );

    let cs1   = Output::new(p.PC12, Level::High, Speed::High);
    let cs2   = Output::new(p.PC0,  Level::High, Speed::High);
    let drdy1 = Input::new(p.PB6, Pull::Up); // ADS124S08 /DRDY: active low
    let drdy2 = Input::new(p.PA4, Pull::Up);

    // Hardware reset: assert low, wait, release
    let mut rst1 = Output::new(p.PC13, Level::Low, Speed::Medium);
    let mut rst2 = Output::new(p.PA6,  Level::Low, Speed::Medium);
    Timer::after_millis(1).await;
    rst1.set_high();
    rst2.set_high();
    Timer::after_millis(10).await;

    // Bridge configuration: external reference, PGA gain 128, 20 SPS
    let cfg1 = Config::default()
        .mux(ADC1_MUX_P, ADC1_MUX_N)
        .gain(Gain::G128)
        .data_rate(DataRate::Sps20)
        .reference(Reference::External0);

    let cfg2 = Config::default()
        .mux(ADC2_MUX_P, ADC2_MUX_N)
        .gain(Gain::G128)
        .data_rate(DataRate::Sps20)
        .reference(Reference::External0);

    let mut adc1 = Ads124s08::new(RefCellDevice::new_no_delay(&spi_bus, cs1).unwrap());
    let mut adc2 = Ads124s08::new(RefCellDevice::new_no_delay(&spi_bus, cs2).unwrap());

    adc1.reset().unwrap();
    Timer::after_millis(1).await;
    adc1.configure(&cfg1).unwrap();
    adc1.start().unwrap();

    adc2.reset().unwrap();
    Timer::after_millis(1).await;
    adc2.configure(&cfg2).unwrap();
    adc2.start().unwrap();

    info!("LC firmware ready");
    led.set_high();

    loop {
        Timer::after_micros(100).await;

        if drdy1.is_low() {
            match adc1.read_data() {
                Ok(v) => info!("LC1 raw={=i32}", v),
                Err(_) => error!("LC1 SPI error"),
            }
        }

        if drdy2.is_low() {
            match adc2.read_data() {
                Ok(v) => info!("LC2 raw={=i32}", v),
                Err(_) => error!("LC2 SPI error"),
            }
        }

        led.toggle();
    }
}
