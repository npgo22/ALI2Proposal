#![no_main]

use libfuzzer_sys::fuzz_target;
use valve_fsm::{Channel, Command, Config, Input, State, ValveFsm, ValveOutputs};

// ---------------------------------------------------------------------------
// Input decoding helpers
// ---------------------------------------------------------------------------

fn byte_to_channel(b: u8) -> Channel {
    match b % 12 {
        0 => Channel::G3,
        1 => Channel::G5,
        2 => Channel::A2,
        3 => Channel::L1,
        4 => Channel::K1,
        5 => Channel::L2,
        6 => Channel::K2,
        7 => Channel::L3,
        8 => Channel::K3,
        9 => Channel::L5,
        10 => Channel::K5,
        _ => Channel::Ign,
    }
}

fn byte_to_command(cmd_byte: u8, ch_byte: u8) -> Command {
    match cmd_byte % 13 {
        0 => Command::None,
        1 => Command::N2Load,
        2 => Command::LoxLoad,
        3 => Command::KeroLoad,
        4 => Command::Pressurize,
        5 => Command::Fire,
        6 => Command::Abort,
        7 => Command::Depressurize,
        8 => Command::Full,
        9 => Command::Origin,
        10 => Command::Stop,
        11 => Command::Toggle(byte_to_channel(ch_byte)),
        _ => Command::None,
    }
}

// ---------------------------------------------------------------------------
// Fuzz target
// ---------------------------------------------------------------------------

// Each 5-byte frame encodes one FSM tick:
//   [0]  flags: bit0=buss_status, bit1=key_present, bit2=break_wire_open
//   [1]  command selector
//   [2]  channel selector (used when command is Toggle)
//   [3..4] delta-time in ms (u16 LE, added to running clock)
const FRAME: usize = 5;

fuzz_target!(|data: &[u8]| {
    if data.len() < FRAME {
        return;
    }

    let mut fsm = ValveFsm::new(Config {
        ignition_timeout_ms: 3_000,
        kero_delay_ms: 200,
        target_time_ms: 1_000,
        purge_time_ms: 500,
    });

    let mut now_ms: u32 = 0;

    for frame in data.chunks_exact(FRAME) {
        let flags = frame[0];
        let buss_status = (flags & 0x01) != 0;
        let key_present = (flags & 0x02) != 0;
        let break_wire_open = (flags & 0x04) != 0;
        let command = byte_to_command(frame[1], frame[2]);
        let dt = u16::from_le_bytes([frame[3], frame[4]]) as u32;

        now_ms = now_ms.wrapping_add(dt);

        let inp = Input { now_ms, buss_status, key_present, break_wire_open, command };
        let out = fsm.update(inp);
        let state = fsm.state();

        // ------------------------------------------------------------------
        // Invariant 1: BUSS_STATUS=0 must always land in Safe with zero outputs.
        // ------------------------------------------------------------------
        if !buss_status {
            assert_eq!(
                state,
                State::Safe,
                "BUSS_STATUS=0 must produce Safe (got {state:?})"
            );
            assert_eq!(
                out,
                ValveOutputs::default(),
                "BUSS_STATUS=0 must produce zero outputs"
            );
            // After a buss-low tick the key check has not run; skip remaining invariants.
            continue;
        }

        // ------------------------------------------------------------------
        // Invariant 2: Safe and KeyLock always produce all-zero outputs.
        // ------------------------------------------------------------------
        if state == State::Safe || state == State::KeyLock {
            assert_eq!(
                out,
                ValveOutputs::default(),
                "{state:?} must produce zero outputs"
            );
        }

        // ------------------------------------------------------------------
        // Invariants 3–7 apply to all states except Manual.
        // Manual is excluded because the operator can set arbitrary outputs.
        // ------------------------------------------------------------------
        if state != State::Manual {
            // Invariant 3: IGN only in Ignition.
            if out.ign {
                assert_eq!(
                    state,
                    State::Ignition,
                    "IGN asserted outside Ignition (state={state:?})"
                );
            }

            // Invariant 4: L5 only in FireLox or FireBoth.
            if out.l5 {
                assert!(
                    state == State::FireLox || state == State::FireBoth,
                    "L5 open in unexpected state {state:?}"
                );
            }

            // Invariant 5: K5 only in FireBoth.
            if out.k5 {
                assert_eq!(
                    state,
                    State::FireBoth,
                    "K5 open outside FireBoth (state={state:?})"
                );
            }

            // Invariant 6: G3 is 0 iff state is Safe or KeyLock.
            match state {
                State::Safe | State::KeyLock => {
                    assert!(!out.g3, "G3 must be de-energised in {state:?}");
                }
                _ => {
                    assert!(out.g3, "G3 must be energised in {state:?}");
                }
            }

            // Invariant 7: Purge outputs are the specific vent-path combination.
            if state == State::Purge {
                assert!(out.g3,  "Purge: G3 must be on");
                assert!(out.l3,  "Purge: L3 must be open (vent path)");
                assert!(out.k3,  "Purge: K3 must be open (vent path)");
                assert!(!out.a2, "Purge: A2 must be closed");
                assert!(!out.l5, "Purge: L5 must be closed");
                assert!(!out.k5, "Purge: K5 must be closed");
                assert!(!out.ign,"Purge: IGN must be off");
            }
        }
    }
});
