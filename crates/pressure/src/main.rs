//! Pressure transducer DAQ firmware — STM32H563RIVx  (ground-station-pressure-transducers-1B)
//!
//! Two ADS131A04 chips on SPI1, fixed-frame mode, 4-channel simultaneous.
//! Outputs 8 pressure readings per conversion cycle via defmt/RTT.
//!
//! Pin map (ground-station-pressure-transducers-1B/pressure.ioc):
//!   SPI1_SCK   = PB3   SPI1_MISO = PB4   SPI1_MOSI = PB5
//!   ADC1 nCS   = PC12  ADC1 nDRDY = PB6  ADC1 RESET = PC13
//!   ADC1 nDONE = PB7   (conversion-done indicator; IOC dir = Output — treated as Input)
//!   ADC2 nCS   = PC0   ADC2 nDRDY = PA4  ADC2 nRESET = PA6
//!   ADC2 nDONE = PA5
//!   FDCAN_STDBY = PC10
//!   USER_LED_1  = PB13  USER_LED_2 = PB14  USER_LED_3 = PD11

#![no_std]
#![no_main]

use core::cell::RefCell;

use ads131a04::{Ads131a04, ChannelConfig, Config, Gain, Osr};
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

const PT_GAIN: Gain = Gain::G1;
const ADC_OSR: Osr  = Osr::Osr400;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    let _fdcan_stdby = Output::new(p.PC10, Level::Low, Speed::Low);
    let mut led1     = Output::new(p.PB13, Level::Low, Speed::Low); // USER_LED_1
    let _led2        = Output::new(p.PB14, Level::Low, Speed::Low); // USER_LED_2
    let _led3        = Output::new(p.PD11, Level::Low, Speed::Low); // USER_LED_3

    // -----------------------------------------------------------------------
    // Hardware reset both ADCs simultaneously via dedicated RESET pins.
    // -----------------------------------------------------------------------

    let mut rst1 = Output::new(p.PC13, Level::Low, Speed::Medium); // ADC1 RESET
    let mut rst2 = Output::new(p.PA6,  Level::Low, Speed::Medium); // ADC2 nRESET
    Timer::after_millis(1).await;
    rst1.set_high();
    rst2.set_high();
    Timer::after_millis(10).await;

    // nDONE: conversion-done indicators.
    // ADC1 nDONE (PB7) is marked GPIO_Output in the IOC — treated as Input here.
    let _done1 = Input::new(p.PB7, Pull::Up); // ADC1 nDONE
    let _done2 = Input::new(p.PA5, Pull::Up); // ADC2 nDONE

    // -----------------------------------------------------------------------
    // SPI1: CPOL=0, CPHA=1 (Mode 1), 10 MHz.
    // -----------------------------------------------------------------------

    let mut spi_cfg = spi::Config::default();
    spi_cfg.mode      = spi::MODE_1;
    spi_cfg.frequency = Hertz(10_000_000);
    let spi_bus = RefCell::new(
        spi::Spi::new_blocking(p.SPI1, p.PB3, p.PB5, p.PB4, spi_cfg)
    );

    let cs1   = Output::new(p.PC12, Level::High, Speed::High); // ADC1 nCS
    let cs2   = Output::new(p.PC0,  Level::High, Speed::High); // ADC2 nCS
    let drdy1 = Input::new(p.PB6, Pull::Up);                   // ADC1 nDRDY
    let drdy2 = Input::new(p.PA4, Pull::Up);                   // ADC2 nDRDY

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
    led1.set_high();

    loop {
        if drdy1.is_low() {
            match adc1.read_all() {
                Ok(s)  => info!("PT1 ch[0..3]: {=i32} {=i32} {=i32} {=i32}",
                                s.ch[0], s.ch[1], s.ch[2], s.ch[3]),
                Err(_) => error!("PT1 SPI error"),
            }
        }

        if drdy2.is_low() {
            match adc2.read_all() {
                Ok(s)  => info!("PT2 ch[0..3]: {=i32} {=i32} {=i32} {=i32}",
                                s.ch[0], s.ch[1], s.ch[2], s.ch[3]),
                Err(_) => error!("PT2 SPI error"),
            }
        }

        Timer::after_micros(100).await;
        led1.toggle();
    }
}
