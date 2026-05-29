//! Thermocouple DAQ firmware — STM32H563RIVx  (ground-station-thermocouples-2A)
//!
//! Two MAX31856 chips on SPI1, automatic conversion mode, K-type thermocouples.
//! Logs cold-junction and thermocouple raw counts via defmt/RTT.
//!
//! Pin map (ground-station-thermocouples-2A/thermocouple.ioc):
//!   SPI1_SCK  = PB3   SPI1_MISO = PB4   SPI1_MOSI = PB5
//!   ADC1 nCS   = PC12  ADC1 nDRDY = PB6   ADC1 RESET = PC13
//!   ADC1 nDONE = PB7   (FAULT out from MAX31856, active-low)
//!   ADC2 nCS   = PC0   ADC2 nDRDY = PA4   ADC2 nRESET = PA6
//!   ADC2 nDONE = PA5   (FAULT out from MAX31856, active-low)
//!   FDCAN1_TX  = PB9   FDCAN1_RX = PE0   FDCAN_STDBY = PC10
//!   USER_LED_1 = PB13  USER_LED_2 = PB14  USER_LED_3 = PD11
//!   ETH_nRST   = PA0   (drive HIGH to release PHY reset)

#![no_std]
#![no_main]

use core::cell::RefCell;

use defmt::*;
use embassy_executor::Spawner;
use embassy_stm32::{
    gpio::{Input, Level, Output, Pull, Speed},
    spi,
    time::Hertz,
};
use embassy_time::Timer;
use embedded_hal_bus::spi::RefCellDevice;
use max31856::{Config, ConversionMode, Max31856, NoiseFilter, ThermocoupleType};
use {defmt_rtt as _, panic_probe as _};

// Conversion time for K-type, 1 sample, 60 Hz filter ≈ 143 ms (Table 2).
// We poll faster and gate on the DRDY pin.
const POLL_US: u64 = 5_000;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Ethernet PHY reset: release immediately (drive high).
    let _eth_nrst = Output::new(p.PA0, Level::High, Speed::Low);

    // FDCAN standby: drive low to enable transceiver.
    let _fdcan_stdby = Output::new(p.PC10, Level::Low, Speed::Low);

    let mut led1 = Output::new(p.PB13, Level::Low, Speed::Low); // USER_LED_1
    let _led2    = Output::new(p.PB14, Level::Low, Speed::Low); // USER_LED_2
    let _led3    = Output::new(p.PD11, Level::Low, Speed::Low); // USER_LED_3

    // -----------------------------------------------------------------------
    // Hardware reset both MAX31856 chips via dedicated RESET pins.
    // Active-low: assert low, wait, then release.
    // -----------------------------------------------------------------------

    let mut rst1 = Output::new(p.PC13, Level::Low,  Speed::Medium); // ADC1 RESET
    let mut rst2 = Output::new(p.PA6,  Level::Low,  Speed::Medium); // ADC2 nRESET
    Timer::after_millis(1).await;
    rst1.set_high();
    rst2.set_high();
    Timer::after_millis(10).await;

    // nDONE = active-low FAULT indicator from MAX31856.
    let fault1 = Input::new(p.PB7, Pull::Up); // ADC1 nDONE
    let fault2 = Input::new(p.PA5, Pull::Up); // ADC2 nDONE

    // -----------------------------------------------------------------------
    // SPI1: MAX31856 Mode 3 (CPOL=1, CPHA=1), 5 MHz.
    // -----------------------------------------------------------------------

    let mut spi_cfg = spi::Config::default();
    spi_cfg.mode      = spi::MODE_3;
    spi_cfg.frequency = Hertz(5_000_000);
    let spi_bus = RefCell::new(
        spi::Spi::new_blocking(p.SPI1, p.PB3, p.PB5, p.PB4, spi_cfg)
    );

    let cs1   = Output::new(p.PC12, Level::High, Speed::High); // ADC1 nCS
    let cs2   = Output::new(p.PC0,  Level::High, Speed::High); // ADC2 nCS
    let drdy1 = Input::new(p.PB6, Pull::Up);                   // ADC1 nDRDY (active-low)
    let drdy2 = Input::new(p.PA4, Pull::Up);                   // ADC2 nDRDY (active-low)

    let tc_cfg = Config::default()
        .thermocouple_type(ThermocoupleType::K)
        .conversion_mode(ConversionMode::Automatic)
        .noise_filter(NoiseFilter::Hz60);

    let mut tc1 = Max31856::new(RefCellDevice::new_no_delay(&spi_bus, cs1).unwrap());
    let mut tc2 = Max31856::new(RefCellDevice::new_no_delay(&spi_bus, cs2).unwrap());
    tc1.configure(tc_cfg).unwrap();
    tc2.configure(tc_cfg).unwrap();

    info!("TC firmware ready");
    led1.set_high();

    loop {
        Timer::after_micros(POLL_US).await;

        // Check and log hardware fault lines.
        if fault1.is_low() { warn!("TC1 hardware FAULT asserted"); }
        if fault2.is_low() { warn!("TC2 hardware FAULT asserted"); }

        if drdy1.is_low() {
            match tc1.thermocouple_temp_raw() {
                Ok(tc) => {
                    let cj = tc1.cold_junction_temp_raw().unwrap_or(0);
                    info!("TC1  tc_raw={=i32}  cj_raw={=i16}", tc, cj);
                }
                Err(max31856::Error::Fault(f)) => warn!("TC1 fault: {=bool}", f.any()),
                Err(_) => error!("TC1 SPI error"),
            }
        }

        if drdy2.is_low() {
            match tc2.thermocouple_temp_raw() {
                Ok(tc) => {
                    let cj = tc2.cold_junction_temp_raw().unwrap_or(0);
                    info!("TC2  tc_raw={=i32}  cj_raw={=i16}", tc, cj);
                }
                Err(max31856::Error::Fault(f)) => warn!("TC2 fault: {=bool}", f.any()),
                Err(_) => error!("TC2 SPI error"),
            }
        }

        led1.toggle();
    }
}
