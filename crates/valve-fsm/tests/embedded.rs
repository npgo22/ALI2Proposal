//! Embedded target test harness for valve-fsm.
//!
//! Run with: `cargo test -p valve-fsm --test embedded --target thumbv8m.main-none-eabihf`
//! (requires a connected STM32H563 and probe-rs).

#![no_std]
#![no_main]

use defmt_rtt as _;
use panic_probe as _;
use valve_fsm::{Channel, Command, Config, HotPhase, Input, State, ValveFsm, ValveOutputs};

// ---------------------------------------------------------------------------
// Helpers - must live outside the #[defmt_test::tests] mod; defmt-test 0.3
// rejects unannotated functions inside the module.
// ---------------------------------------------------------------------------

fn short_cfg() -> Config {
    Config {
        ignition_timeout_ms: 3_000,
        kero_delay_ms: 100,
        target_time_ms: 500,
        purge_time_ms: 200,
    }
}

fn tick(now_ms: u32) -> Input {
    Input {
        now_ms,
        buss_status: true,
        key_present: true,
        break_wire_open: false,
        command: Command::NONE,
    }
}

fn cmd(now_ms: u32, c: Command) -> Input {
    Input {
        now_ms,
        buss_status: true,
        key_present: true,
        break_wire_open: false,
        command: c,
    }
}

// ---------------------------------------------------------------------------

#[defmt_test::tests]
mod tests {
    use super::*;

    #[test]
    fn initial_state_is_safe() {
        let fsm = ValveFsm::new(Config::default());
        defmt::assert!(fsm.state() == State::SAFE);
    }

    #[test]
    fn safe_outputs_all_zero() {
        let fsm = ValveFsm::new(Config::default());
        defmt::assert!(fsm.outputs() == ValveOutputs::default());
    }

    #[test]
    fn happy_path_pressurize_to_armed() {
        let mut fsm = ValveFsm::new(short_cfg());
        let out = fsm.update(cmd(0, Command::PRESSURIZE));
        defmt::assert!(fsm.state() == State::ARMED);
        defmt::assert!(out.g3 && out.a2 && out.l1 && out.k1 && out.l2 && out.k2);
        defmt::assert!(!out.l5 && !out.k5 && !out.ign);
    }

    #[test]
    fn fire_enters_hot_igniting() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(cmd(10, Command::FIRE));
        defmt::assert!(fsm.state() == State::HOT);
        defmt::assert!(fsm.hot_phase() == Some(HotPhase::IGNITING));
        defmt::assert!(out.ign && !out.l5 && !out.k5);
    }

    #[test]
    fn abort_from_armed_goes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(cmd(10, Command::ABORT));
        defmt::assert!(fsm.state() == State::SAFE);
        defmt::assert!(out == ValveOutputs::default());
    }

    #[test]
    fn buss_low_forces_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(Input {
            now_ms: 1,
            buss_status: false,
            key_present: true,
            break_wire_open: false,
            command: Command::NONE,
        });
        defmt::assert!(fsm.state() == State::SAFE);
        defmt::assert!(out == ValveOutputs::default());
    }

    #[test]
    fn key_absent_forces_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(Input {
            now_ms: 1,
            buss_status: true,
            key_present: false,
            break_wire_open: false,
            command: Command::NONE,
        });
        defmt::assert!(fsm.state() == State::SAFE);
        defmt::assert!(out == ValveOutputs::default());
    }

    #[test]
    fn ignition_timeout_returns_to_armed() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        fsm.update(cmd(100, Command::FIRE));
        let out = fsm.update(tick(3_101));
        defmt::assert!(fsm.state() == State::ARMED);
        defmt::assert!(!out.ign);
    }

    #[test]
    fn manual_toggle_and_origin() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::FULL));
        defmt::assert!(fsm.state() == State::MANUAL);
        fsm.update(cmd(10, Command::TOGGLE(Channel::G3)));
        defmt::assert!(fsm.outputs().g3);
        fsm.update(cmd(20, Command::ORIGIN));
        defmt::assert!(fsm.state() == State::SAFE);
    }
}
