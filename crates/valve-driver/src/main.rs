//! Valve-driver firmware — STM32H563RIVx  (valve-driver-1A)
//!
//! Runs the valve-driver Moore FSM, drives 12 channels via three IPS4140HQ
//! quad smart high-side switches. Channel fault status is forwarded to
//! telemetry; the FSM does not consume it.
//!
//! Pin map (valve-driver-1A/valve-driver.ioc):
//!
//! FDCAN1 (CAN command bus):
//!   FDCAN1_TX = PB9   FDCAN1_RX = PE0   FDCAN_STDBY = PA10 (drive LOW = active)
//!
//! IPS4140HQ channels — DRV notation = chip-channel (1-indexed):
//!   DRV    Valve  IN pin            STAT pin  Notes
//!   ─────────────────────────────────────────────────────────────────
//!   DRV 1-1  G3   PC14 (OSC32_IN)  PB10      OSC32 not fitted; used as GPIO
//!   DRV 1-2  G5   PC13             PB2
//!   DRV 1-3  A2   PB8              PB1
//!   DRV 1-4  L1   PB7              PB0
//!   DRV 2-1  K1   PC12             PA3
//!   DRV 2-2  L2   PC11             PC3
//!   DRV 2-3  K2   PC10             PC2       IOC marks STAT as Output; treated as Input
//!   DRV 2-4  L3   PA15 (JTDI)      PC0       PA15 = GPIO when SWD idle
//!   DRV 3-1  K3   PB6              PB14
//!   DRV 3-2  L5   PB5 (SPI1_MOSI)  PA6
//!   DRV 3-3  K5   PB4 (NJTRST)     PA5
//!   DRV 3-4  IGN  PB3 (JTDO)       PA4       Igniter — confirm before enabling
//!
//! Indicators & control:
//!   USER_LED_1 = PD11   USER_LED_2 = PD12   USER_LED_3 = PC6
//!   BUSS_STAT  = PB13   (active-high bus power present)
//!
//! CAN command protocol (ClassicFrame ID 0x100 DLC ≥ 1):
//!   data\[0\]: 1=Pressurize 2=Fire 3=Abort 4=Depressurize 5=Full 6=Origin
//!             7..18=Toggle(G3..Ign)

#![no_std]
#![no_main]

use embassy_executor::Spawner;
use embassy_stm32::gpio::{Input, Level, Output, Pull, Speed};
use embassy_time::{Duration, Instant, Timer};
use valve_fsm::{Command, Config as FsmConfig, Input as FsmInput, ValveFsm};
use defmt::*;
use {defmt_rtt as _, panic_probe as _};

// ---------------------------------------------------------------------------
// FSM timing (ms)
// ---------------------------------------------------------------------------

const IGNITION_TIMEOUT_MS: u32 = 3_000;
const KERO_DELAY_MS:        u32 =   500;
const TARGET_TIME_MS:       u32 = 5_000;
const PURGE_TIME_MS:        u32 = 4_000;

const TICK_MS: u64 = 10;

// Compile-time demo command; set to Command::NONE for safe power-on behaviour.
const DEMO_CMD: Command = Command::NONE;

// ---------------------------------------------------------------------------
// IPS4140HQ pin bundle
// ---------------------------------------------------------------------------

struct ValvePins<'d> {
    // IN pins (active-high → channel energised)
    g3:  Output<'d>,  // DRV 1-1  PC14
    g5:  Output<'d>,  // DRV 1-2  PC13
    a2:  Output<'d>,  // DRV 1-3  PB8
    l1:  Output<'d>,  // DRV 1-4  PB7
    k1:  Output<'d>,  // DRV 2-1  PC12
    l2:  Output<'d>,  // DRV 2-2  PC11
    k2:  Output<'d>,  // DRV 2-3  PC10
    l3:  Output<'d>,  // DRV 2-4  PA15
    k3:  Output<'d>,  // DRV 3-1  PB6
    l5:  Output<'d>,  // DRV 3-2  PB5
    k5:  Output<'d>,  // DRV 3-3  PB4
    ign: Output<'d>,  // DRV 3-4  PB3
    // STAT pins (active-low IPS4140HQ fault indicator)
    g3_stat:  Input<'d>,  // DRV 1-1 STAT  PB10
    g5_stat:  Input<'d>,  // DRV 1-2 STAT  PB2
    a2_stat:  Input<'d>,  // DRV 1-3 STAT  PB1
    l1_stat:  Input<'d>,  // DRV 1-4 STAT  PB0
    k1_stat:  Input<'d>,  // DRV 2-1 STAT  PA3
    l2_stat:  Input<'d>,  // DRV 2-2 STAT  PC3
    k2_stat:  Input<'d>,  // DRV 2-3 STAT  PC2
    l3_stat:  Input<'d>,  // DRV 2-4 STAT  PC0
    k3_stat:  Input<'d>,  // DRV 3-1 STAT  PB14
    l5_stat:  Input<'d>,  // DRV 3-2 STAT  PA6
    k5_stat:  Input<'d>,  // DRV 3-3 STAT  PA5
    ign_stat: Input<'d>,  // DRV 3-4 STAT  PA4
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
        if self.g3_stat.is_low()  { warn!("VD STAT: G3  (DRV 1-1)"); }
        if self.g5_stat.is_low()  { warn!("VD STAT: G5  (DRV 1-2)"); }
        if self.a2_stat.is_low()  { warn!("VD STAT: A2  (DRV 1-3)"); }
        if self.l1_stat.is_low()  { warn!("VD STAT: L1  (DRV 1-4)"); }
        if self.k1_stat.is_low()  { warn!("VD STAT: K1  (DRV 2-1)"); }
        if self.l2_stat.is_low()  { warn!("VD STAT: L2  (DRV 2-2)"); }
        if self.k2_stat.is_low()  { warn!("VD STAT: K2  (DRV 2-3)"); }
        if self.l3_stat.is_low()  { warn!("VD STAT: L3  (DRV 2-4)"); }
        if self.k3_stat.is_low()  { warn!("VD STAT: K3  (DRV 3-1)"); }
        if self.l5_stat.is_low()  { warn!("VD STAT: L5  (DRV 3-2)"); }
        if self.k5_stat.is_low()  { warn!("VD STAT: K5  (DRV 3-3)"); }
        if self.ign_stat.is_low() { warn!("VD STAT: IGN (DRV 3-4)"); }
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
    // Indicators
    // -----------------------------------------------------------------------

    let mut led_status = Output::new(p.PD11, Level::Low, Speed::Low); // USER_LED_1
    let mut led_fault  = Output::new(p.PD12, Level::Low, Speed::Low); // USER_LED_2
    let _led3          = Output::new(p.PC6,  Level::Low, Speed::Low); // USER_LED_3
    let buss_stat      = Input::new(p.PB13, Pull::None);              // active-high

    // -----------------------------------------------------------------------
    // FDCAN transceiver: drive STDBY low → normal (active) mode.
    // TODO: wire FDCAN1 once embassy-stm32 H5 FDCAN support is stable.
    //   FDCAN1_TX = PB9,  FDCAN1_RX = PE0
    // -----------------------------------------------------------------------

    let _fdcan_stdby = Output::new(p.PA10, Level::Low, Speed::Low);

    // -----------------------------------------------------------------------
    // IPS4140HQ valve channel pins (valve-driver-1A/valve-driver.ioc)
    // -----------------------------------------------------------------------

    let mut valve_pins = ValvePins {
        // IN pins (active-high → switch ON)
        g3:  Output::new(p.PC14, Level::Low, Speed::High), // DRV 1-1  (OSC32_IN pad — OSC32 not fitted)
        g5:  Output::new(p.PC13, Level::Low, Speed::High), // DRV 1-2
        a2:  Output::new(p.PB8,  Level::Low, Speed::High), // DRV 1-3
        l1:  Output::new(p.PB7,  Level::Low, Speed::High), // DRV 1-4
        k1:  Output::new(p.PC12, Level::Low, Speed::High), // DRV 2-1
        l2:  Output::new(p.PC11, Level::Low, Speed::High), // DRV 2-2
        k2:  Output::new(p.PC10, Level::Low, Speed::High), // DRV 2-3
        l3:  Output::new(p.PA15, Level::Low, Speed::High), // DRV 2-4  (JTDI — GPIO when SWD idle)
        k3:  Output::new(p.PB6,  Level::Low, Speed::High), // DRV 3-1
        l5:  Output::new(p.PB5,  Level::Low, Speed::High), // DRV 3-2  (SPI1_MOSI pad)
        k5:  Output::new(p.PB4,  Level::Low, Speed::High), // DRV 3-3  (NJTRST pad)
        ign: Output::new(p.PB3,  Level::Low, Speed::High), // DRV 3-4  (JTDO pad)
        // STAT pins (active-low; Pull::Up so disconnected pin reads non-fault)
        g3_stat:  Input::new(p.PB10, Pull::Up), // DRV 1-1 STAT
        g5_stat:  Input::new(p.PB2,  Pull::Up), // DRV 1-2 STAT
        a2_stat:  Input::new(p.PB1,  Pull::Up), // DRV 1-3 STAT
        l1_stat:  Input::new(p.PB0,  Pull::Up), // DRV 1-4 STAT
        k1_stat:  Input::new(p.PA3,  Pull::Up), // DRV 2-1 STAT
        l2_stat:  Input::new(p.PC3,  Pull::Up), // DRV 2-2 STAT
        k2_stat:  Input::new(p.PC2,  Pull::Up), // DRV 2-3 STAT  (IOC dir = Output; read as Input)
        l3_stat:  Input::new(p.PC0,  Pull::Up), // DRV 2-4 STAT
        k3_stat:  Input::new(p.PB14, Pull::Up), // DRV 3-1 STAT
        l5_stat:  Input::new(p.PA6,  Pull::Up), // DRV 3-2 STAT
        k5_stat:  Input::new(p.PA5,  Pull::Up), // DRV 3-3 STAT
        ign_stat: Input::new(p.PA4,  Pull::Up), // DRV 3-4 STAT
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
    // Main loop — 10 ms tick
    // -----------------------------------------------------------------------

    loop {
        let tick_start = Instant::now();

        // --- 1. Command source (TODO: replace with FDCAN1 read once implemented) ---
        // FDCAN1: TX = PB9, RX = PE0
        let cmd = if t0.elapsed().as_millis() == 0 { DEMO_CMD } else { Command::NONE };

        // --- 2. Safety inputs ---
        let bus_ok      = buss_stat.is_high();
        let key_present = true;  // TODO: wire key-switch GPIO
        let break_wire  = false; // TODO: wire igniter continuity GPIO

        // --- 3. Tick FSM ---
        let now_ms = t0.elapsed().as_millis() as u32;
        let outputs = fsm.update(FsmInput {
            now_ms,
            buss_status:     bus_ok,
            key_present,
            break_wire_open: break_wire,
            command:         cmd,
        });

        debug!("VD t={=u32} g3={=bool} l5={=bool} k5={=bool} ign={=bool}",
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

        // --- 6. Pace to TICK_MS ---
        let elapsed  = tick_start.elapsed();
        let tick_dur = Duration::from_millis(TICK_MS);
        if elapsed < tick_dur {
            Timer::after(tick_dur - elapsed).await;
        }
    }
}
