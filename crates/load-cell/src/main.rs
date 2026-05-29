//! Load cell DAQ firmware — STM32H563RIVx  (ground-station-loadcells-1A)
//!
//! One ADS124S08 chip on SPI1, one differential channel, continuous conversion.
//! Logs raw 24-bit counts via defmt/RTT.
//!
//! Pin map (ground-station-loadcells-1A/load-cell.ioc):
//!   SPI1_SCK  = PB3   SPI1_MISO = PB4   SPI1_MOSI = PB5
//!   ADC_CS    = PB6   (active-low chip select; IOC direction = Input — treated as Output)
//!   ADC_START = PB7   (drive HIGH for continuous conversion)
//!   ADC_DRDY  = PC12  (active-low data ready; IOC direction = Output — treated as Input)
//!   ADC_RESET = PC14  (active-low hardware reset)
//!   FDCAN_STDBY = PC10  USER_LED_1 = PB13  USER_LED_2 = PB14

#![no_std]
#![no_main]

use core::cell::RefCell;

use ads124s08::{Ads124s08, Config, DataRate, Gain, Input as AdcInput, Reference};
use defmt::*;
use embassy_executor::Spawner;
use embassy_stm32::{
    gpio::{Input, Level, Output, Pull, Speed},
    spi,
    time::Hertz,
};
use embassy_time::Timer;
use embedded_hal_bus::spi::RefCellDevice;
use {defmt_rtt as _, panic_probe as _};

/// Ain0(+) / Ain1(−) — adjust for actual load cell wiring.
const MUX_P: AdcInput = AdcInput::Ain0;
const MUX_N: AdcInput = AdcInput::Ain1;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    let _fdcan_stdby = Output::new(p.PC10, Level::Low,  Speed::Low);
    let mut led1     = Output::new(p.PB13, Level::Low,  Speed::Low); // USER_LED_1
    let _led2        = Output::new(p.PB14, Level::Low,  Speed::Low); // USER_LED_2

    // -----------------------------------------------------------------------
    // Hardware reset via ADC_RESET (active-low).
    // -----------------------------------------------------------------------

    let mut adc_rst   = Output::new(p.PC14, Level::Low,  Speed::Medium); // ADC_RESET
    let mut adc_start = Output::new(p.PB7,  Level::Low,  Speed::High);   // ADC_START
    Timer::after_millis(1).await;
    adc_rst.set_high();
    Timer::after_millis(10).await;

    // DRDY: active-low; IOC marks as Output — treated as Input here.
    let drdy = Input::new(p.PC12, Pull::Up); // ADC_DRDY

    // -----------------------------------------------------------------------
    // SPI1: ADS124S08 Mode 1, 10 MHz.
    // -----------------------------------------------------------------------

    let mut spi_cfg = spi::Config::default();
    spi_cfg.mode      = spi::MODE_1; // ADS124S08 CPOL=0, CPHA=1
    spi_cfg.frequency = Hertz(10_000_000);
    let spi_bus = RefCell::new(
        spi::Spi::new_blocking(p.SPI1, p.PB3, p.PB5, p.PB4, spi_cfg)
    );

    // ADC_CS: IOC marks as Input — driven as Output (active-low chip select).
    let cs = Output::new(p.PB6, Level::High, Speed::High);

    // -----------------------------------------------------------------------
    // Configure and start the ADS124S08.
    // -----------------------------------------------------------------------

    let cfg = Config::default()
        .mux(MUX_P, MUX_N)
        .gain(Gain::G128)
        .data_rate(DataRate::Sps20)
        .reference(Reference::External0);

    let mut adc = Ads124s08::new(RefCellDevice::new_no_delay(&spi_bus, cs).unwrap());
    adc.reset().unwrap();
    Timer::after_millis(1).await;
    adc.configure(&cfg).unwrap();

    // Drive START high to enable continuous conversions.
    adc_start.set_high();
    adc.start().unwrap();

    info!("LC firmware ready");
    led1.set_high();

    loop {
        Timer::after_micros(100).await;

        if drdy.is_low() {
            match adc.read_data() {
                Ok(v)  => info!("LC raw={=i32}", v),
                Err(_) => error!("LC SPI error"),
            }
        }

        led1.toggle();
    }
}
