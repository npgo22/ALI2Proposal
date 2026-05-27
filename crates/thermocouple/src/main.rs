//! Thermocouple DAQ firmware - STM32H563RIVx
//!
//! Two MAX31856 chips on SPI1, automatic conversion mode, K-type thermocouples.
//! Logs cold-junction and thermocouple temperatures via defmt/RTT.
//!
//! Pin map (from thermocouple.ioc):
//!   SPI1_SCK  = PB3   SPI1_MISO = PB4   SPI1_MOSI = PB5
//!   TC1_nCS   = PC12  TC1_nDRDY = PB6
//!   TC2_nCS   = PC0   TC2_nDRDY = PA4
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
use max31856::{Config, ConversionMode, Max31856, NoiseFilter, ThermocoupleType};
use defmt::*;
use {defmt_rtt as _, panic_probe as _};

// Conversion time for K-type, 1 sample, 60 Hz filter ≈ 143 ms (Table 2).
// We poll faster and gate on the DRDY pin.
const POLL_US: u64 = 5_000;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    let _fdcan_stdby = Output::new(p.PC10, Level::Low, Speed::Low);
    let mut led = Output::new(p.PB13, Level::Low, Speed::Low);

    // SPI1: MAX31856 supports Mode 1 or Mode 3; we use Mode 3 (CPOL=1, CPHA=1).
    let mut spi_cfg = spi::Config::default();
    spi_cfg.mode      = spi::MODE_3; // MAX31856 CPOL=1, CPHA=1
    spi_cfg.frequency = Hertz(5_000_000);
    let spi_bus = RefCell::new(
        spi::Spi::new_blocking(p.SPI1, p.PB3, p.PB5, p.PB4, spi_cfg)
    );

    let cs1   = Output::new(p.PC12, Level::High, Speed::High);
    let cs2   = Output::new(p.PC0,  Level::High, Speed::High);
    let drdy1 = Input::new(p.PB6, Pull::Up); // MAX31856 /DRDY: active low
    let drdy2 = Input::new(p.PA4, Pull::Up);

    let tc_cfg = Config::default()
        .thermocouple_type(ThermocoupleType::K)
        .conversion_mode(ConversionMode::Automatic)
        .noise_filter(NoiseFilter::Hz60);

    let mut tc1 = Max31856::new(RefCellDevice::new_no_delay(&spi_bus, cs1).unwrap());
    let mut tc2 = Max31856::new(RefCellDevice::new_no_delay(&spi_bus, cs2).unwrap());
    tc1.configure(tc_cfg).unwrap();
    tc2.configure(tc_cfg).unwrap();

    info!("TC firmware ready");
    led.set_high();

    loop {
        Timer::after_micros(POLL_US).await;

        // TC1: DRDY asserts (low) when a new result is available.
        if drdy1.is_low() {
            match tc1.thermocouple_temp_celsius() {
                Ok(t) => {
                    let cj = tc1.cold_junction_temp_celsius().unwrap_or(f32::NAN);
                    info!("TC1  tc={=f32}C  cj={=f32}C", t, cj);
                }
                Err(max31856::Error::Fault(f)) => warn!("TC1 fault: {=bool}", f.any()),
                Err(_) => error!("TC1 SPI error"),
            }
        }

        if drdy2.is_low() {
            match tc2.thermocouple_temp_celsius() {
                Ok(t) => {
                    let cj = tc2.cold_junction_temp_celsius().unwrap_or(f32::NAN);
                    info!("TC2  tc={=f32}C  cj={=f32}C", t, cj);
                }
                Err(max31856::Error::Fault(f)) => warn!("TC2 fault: {=bool}", f.any()),
                Err(_) => error!("TC2 SPI error"),
            }
        }

        led.toggle();
    }
}
