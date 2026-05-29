//! Valve-driver firmware - STM32H563RIVx
//!
//! Runs the valve-driver Moore FSM, drives 12 channels via three IPS4140HQ
//! quad smart high-side switches, and monitors current via one ADS131A04.
//!
//! Confirmed pin map (from valve-driver.ioc):
//!   SPI1_SCK    = PB3   SPI1_MISO  = PB4   SPI1_MOSI = PB5
//!   ADC_nDRDY   = PA4   ADC_nDONE  = PA5   ADC_nRESET = PA6
//!   FDCAN1_TX   = PB9   FDCAN1_RX  = PE0   (FDCAN not yet wired - see TODO below)
//!   USER_LED_1  = PB13  USER_LED_2 = PB14  USER_LED_3 = PD11
//!
//! TODO: FDCAN command input - wire up once embassy-stm32 H5 FDCAN support is stable.
//!       Until then, commands must be injected at compile time (see DEMO_CMD).
//!
//! TODO: IPS4140HQ IN/STAT pin assignments are placeholders.
//!       Update every p.PX# marked TODO once valve-driver.ioc is finalized.
//!
//! TODO: buss_status, key_present, break_wire_open are hardcoded; wire to real GPIOs.
//!
//! CAN command protocol (for when FDCAN is implemented, ClassicFrame ID 0x100 DLC ≥ 1):
//!   data[0]: 1=N2Load 2=LoxLoad 3=KeroLoad 4=Pressurize 5=Fire 6=Abort
//!            7=Depressurize 8=Full 9=Origin 10=Stop 11..22=Toggle(G3..Ign)

#![no_std]
#![no_main]

use core::cell::RefCell;

use embassy_executor::Spawner;
use embassy_stm32::{
    gpio::{Input, Level, Output, Pull, Speed},
    spi,
    time::Hertz,
};
use embassy_time::{Duration, Instant, Timer};
use embedded_hal_bus::spi::RefCellDevice;
use valve_fsm::{Command, Config as FsmConfig, Input as FsmInput, ValveFsm};
use ads131a04::{Ads131a04, ChannelConfig, Config as AdcConfig, Gain, Osr};
use defmt::*;
use {defmt_rtt as _, panic_probe as _};

// ---------------------------------------------------------------------------
// FSM timing defaults (ms)
// ---------------------------------------------------------------------------

const IGNITION_TIMEOUT_MS: u32 = 3_000;
const KERO_DELAY_MS:        u32 =   500;
const TARGET_TIME_MS:       u32 = 5_000;
const PURGE_TIME_MS:        u32 = 4_000;

// ---------------------------------------------------------------------------
// FSM tick period
// ---------------------------------------------------------------------------

const TICK_MS: u64 = 10;

// ---------------------------------------------------------------------------
// Compile-time demo command injection (remove once FDCAN is wired up).
// Set to Command::None for normal power-on-safe behaviour.
// ---------------------------------------------------------------------------

const DEMO_CMD: Command = Command::None;

// ---------------------------------------------------------------------------
// IPS4140HQ output / status pins
//
// In embassy-stm32 0.6.0, Output<'d>/Input<'d> carry no type parameter.
// Type erasure is automatic — no .degrade() needed.
// ---------------------------------------------------------------------------

struct ValvePins<'d> {
    // IN pins (active-high → valve channel energised)
    g3:  Output<'d>,
    g5:  Output<'d>,
    a2:  Output<'d>,
    l1:  Output<'d>,
    k1:  Output<'d>,
    l2:  Output<'d>,
    k2:  Output<'d>,
    l3:  Output<'d>,
    k3:  Output<'d>,
    l5:  Output<'d>,
    k5:  Output<'d>,
    ign: Output<'d>,
    // STAT pins (active-low IPS4140HQ fault indicator)
    g3_stat:  Input<'d>,
    g5_stat:  Input<'d>,
    a2_stat:  Input<'d>,
    l1_stat:  Input<'d>,
    k1_stat:  Input<'d>,
    l2_stat:  Input<'d>,
    k2_stat:  Input<'d>,
    l3_stat:  Input<'d>,
    k3_stat:  Input<'d>,
    l5_stat:  Input<'d>,
    k5_stat:  Input<'d>,
    ign_stat: Input<'d>,
}

impl ValvePins<'_> {
    fn apply(&mut self, out: &valve_fsm::ValveOutputs) {
        set_pin(&mut self.g3,  out.g3);
        set_pin(&mut self.g5,  out.g5);
        set_pin(&mut self.a2,  out.a2);
        set_pin(&mut self.l1,  out.l1);
        set_pin(&mut self.k1,  out.k1);
        set_pin(&mut self.l2,  out.l2);
        set_pin(&mut self.k2,  out.k2);
        set_pin(&mut self.l3,  out.l3);
        set_pin(&mut self.k3,  out.k3);
        set_pin(&mut self.l5,  out.l5);
        set_pin(&mut self.k5,  out.k5);
        set_pin(&mut self.ign, out.ign);
    }

    fn any_fault(&self) -> bool {
        self.g3_stat.is_low()  || self.g5_stat.is_low()
        || self.a2_stat.is_low()  || self.l1_stat.is_low()
        || self.k1_stat.is_low()  || self.l2_stat.is_low()
        || self.k2_stat.is_low()  || self.l3_stat.is_low()
        || self.k3_stat.is_low()  || self.l5_stat.is_low()
        || self.k5_stat.is_low()  || self.ign_stat.is_low()
    }

    fn log_faults(&self) {
        if self.g3_stat.is_low()  { warn!("VD STAT: G3");  }
        if self.g5_stat.is_low()  { warn!("VD STAT: G5");  }
        if self.a2_stat.is_low()  { warn!("VD STAT: A2");  }
        if self.l1_stat.is_low()  { warn!("VD STAT: L1");  }
        if self.k1_stat.is_low()  { warn!("VD STAT: K1");  }
        if self.l2_stat.is_low()  { warn!("VD STAT: L2");  }
        if self.k2_stat.is_low()  { warn!("VD STAT: K2");  }
        if self.l3_stat.is_low()  { warn!("VD STAT: L3");  }
        if self.k3_stat.is_low()  { warn!("VD STAT: K3");  }
        if self.l5_stat.is_low()  { warn!("VD STAT: L5");  }
        if self.k5_stat.is_low()  { warn!("VD STAT: K5");  }
        if self.ign_stat.is_low() { warn!("VD STAT: IGN"); }
    }
}

#[inline]
fn set_pin(pin: &mut Output, high: bool) {
    if high { pin.set_high() } else { pin.set_low() }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // -----------------------------------------------------------------------
    // LEDs
    // -----------------------------------------------------------------------

    let mut led_status = Output::new(p.PB13, Level::Low, Speed::Low);
    let mut led_fault  = Output::new(p.PB14, Level::Low, Speed::Low);
    let _led_power     = Output::new(p.PD11, Level::High, Speed::Low); // always on

    // -----------------------------------------------------------------------
    // SPI1 - ADS131A04 monitoring ADC (blocking, no DMA)
    // -----------------------------------------------------------------------

    let mut spi_cfg = spi::Config::default();
    spi_cfg.mode      = spi::MODE_1; // ADS131A04 CPOL=0, CPHA=1
    spi_cfg.frequency = Hertz(5_000_000);
    let spi_bus = RefCell::new(
        spi::Spi::new_blocking(p.SPI1, p.PB3, p.PB5, p.PB4, spi_cfg)
    );

    // TODO: ADC_nCS - using PC12 as placeholder; verify for VD board.
    let adc_cs    = Output::new(p.PC12, Level::High, Speed::High);
    let adc_drdy  = Input::new(p.PA4, Pull::Up);
    let mut adc_rst = Output::new(p.PA6, Level::Low, Speed::Medium);

    Timer::after_millis(1).await;
    adc_rst.set_high();
    Timer::after_millis(10).await;

    let adc_cfg = AdcConfig {
        osr: Osr::Osr1024,
        channels: [ChannelConfig { gain: Gain::G1 }; 4],
    };

    let mut adc = Ads131a04::new(RefCellDevice::new_no_delay(&spi_bus, adc_cs).unwrap());
    adc.reset().unwrap();
    adc.configure(adc_cfg).unwrap();

    // -----------------------------------------------------------------------
    // IPS4140HQ valve channel pins
    //
    // TODO: replace every p.PX# below with the correct GPIO from the final
    //       valve-driver.ioc / schematic. Current assignments are placeholders
    //       chosen from unassigned pins on the stm32h563ri package.
    //
    //   Chip 1 (channels 1-1..1-4): IN = G3/G5/A2/L1     STAT = G3/G5/A2/L1
    //   Chip 2 (channels 2-1..2-4): IN = K1/L2/K2/L3     STAT = K1/L2/K2/L3
    //   Chip 3 (channels 3-1..3-4): IN = K3/L5/K5/IGN    STAT = K3/L5/K5/IGN
    // -----------------------------------------------------------------------

    let mut valve_pins = ValvePins {
        // IN pins - TODO replace with actual schematic assignments
        g3:  Output::new(p.PC0,  Level::Low, Speed::High),
        g5:  Output::new(p.PC2,  Level::Low, Speed::High),
        a2:  Output::new(p.PC3,  Level::Low, Speed::High),
        l1:  Output::new(p.PC6,  Level::Low, Speed::High),
        k1:  Output::new(p.PC7,  Level::Low, Speed::High),
        l2:  Output::new(p.PC8,  Level::Low, Speed::High),
        k2:  Output::new(p.PC11, Level::Low, Speed::High),
        l3:  Output::new(p.PC13, Level::Low, Speed::High),
        k3:  Output::new(p.PC14, Level::Low, Speed::High),
        l5:  Output::new(p.PC15, Level::Low, Speed::High),
        k5:  Output::new(p.PB0,  Level::Low, Speed::High),
        ign: Output::new(p.PB1,  Level::Low, Speed::High),
        // STAT pins - TODO replace with actual schematic assignments
        g3_stat:  Input::new(p.PA7,  Pull::Up),
        g5_stat:  Input::new(p.PA8,  Pull::Up),
        a2_stat:  Input::new(p.PA9,  Pull::Up),
        l1_stat:  Input::new(p.PA10, Pull::Up),
        k1_stat:  Input::new(p.PB2,  Pull::Up),
        l2_stat:  Input::new(p.PB6,  Pull::Up),
        k2_stat:  Input::new(p.PB7,  Pull::Up),
        l3_stat:  Input::new(p.PB8,  Pull::Up),
        k3_stat:  Input::new(p.PB10, Pull::Up),
        l5_stat:  Input::new(p.PB11, Pull::Up),
        k5_stat:  Input::new(p.PB12, Pull::Up),
        ign_stat: Input::new(p.PD2,  Pull::Up),
    };

    // -----------------------------------------------------------------------
    // FSM init
    // -----------------------------------------------------------------------

    let mut fsm = ValveFsm::new(FsmConfig {
        ignition_timeout_ms: IGNITION_TIMEOUT_MS,
        kero_delay_ms:       KERO_DELAY_MS,
        target_time_ms:      TARGET_TIME_MS,
        purge_time_ms:       PURGE_TIME_MS,
    });

    let t0 = Instant::now();
    let mut fault_log_ctr: u32 = 0;

    info!("VD firmware ready");
    led_status.set_high();

    // -----------------------------------------------------------------------
    // Main loop - 10 ms tick
    // -----------------------------------------------------------------------

    loop {
        let tick_start = Instant::now();

        // --- 1. Command source (TODO: replace with FDCAN read once implemented) ---

        // TODO: read FDCAN1 frame here and decode into `cmd`.
        // Placeholder: inject DEMO_CMD once at t=0, then None.
        let cmd = if t0.elapsed().as_millis() == 0 { DEMO_CMD } else { Command::None };

        // --- 2. Safety inputs (TODO: wire to real GPIOs) ---

        // TODO: buss_status  = p.PX#.is_high()  (optocoupler, active-high)
        // TODO: key_present  = p.PX#.is_high()  (key switch, active-high)
        // TODO: break_wire   = p.PX#.is_high()  (igniter continuity, active-high)
        let buss_status = true;
        let key_present = true;
        let break_wire  = false;

        // --- 3. Tick FSM ---

        let now_ms = t0.elapsed().as_millis() as u32;
        let outputs = fsm.update(FsmInput {
            now_ms,
            buss_status,
            key_present,
            break_wire_open: break_wire,
            command: cmd,
        });

        info!("VD t={=u32} g3={=bool} l5={=bool} k5={=bool} ign={=bool}",
              now_ms, outputs.g3, outputs.l5, outputs.k5, outputs.ign);

        // --- 4. Drive IPS4140HQ outputs ---

        valve_pins.apply(&outputs);

        // --- 5. Fault telemetry (every ~1 s = 100 ticks) ---

        fault_log_ctr = fault_log_ctr.wrapping_add(1);
        if fault_log_ctr.is_multiple_of(100) {
            valve_pins.log_faults();
        }

        if valve_pins.any_fault() {
            led_fault.set_high();
        } else {
            led_fault.set_low();
        }

        // --- 6. ADS131A04 monitoring read (if DRDY) ---

        if adc_drdy.is_low() {
            match adc.read_all() {
                Ok(s) => debug!("ADC mon: [{=i32} {=i32} {=i32} {=i32}]",
                                s.ch[0], s.ch[1], s.ch[2], s.ch[3]),
                Err(_) => error!("ADC SPI error"),
            }
        }

        // --- 7. Pace to TICK_MS ---

        let elapsed = tick_start.elapsed();
        let tick_dur = Duration::from_millis(TICK_MS);
        if elapsed < tick_dur {
            Timer::after(tick_dur - elapsed).await;
        }
    }
}
