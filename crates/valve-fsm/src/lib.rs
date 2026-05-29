#![doc = include_str!("../README.md")]
#![no_std]

#[cfg(test)]
extern crate std;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Physical output channels on the VD board.
// ALLCAPS to match the legacy controldaq convention.
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    G3,
    G5,
    A2,
    L1,
    K1,
    L2,
    K2,
    L3,
    K3,
    L5,
    K5,
    IGN,
}

/// Commands from the control interface.
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    NONE,
    /// Open pressurant circuit → ARMED.
    PRESSURIZE,
    /// Begin fire sequence → HOT.
    FIRE,
    /// Emergency stop → SAFE (freeze all outputs, no auto-vent).
    ABORT,
    /// Controlled depressurisation from ARMED → SAFE.
    DEPRESSURIZE,
    /// Enter MANUAL override.
    FULL,
    /// Exit MANUAL → SAFE.
    ORIGIN,
    /// MANUAL only: toggle one channel.
    TOGGLE(Channel),
}

/// Inputs sampled on each FSM tick.
#[derive(Debug, Clone, Copy)]
pub struct Input {
    /// Monotonic millisecond counter (wrapping is handled correctly).
    pub now_ms: u32,
    /// Bus power from optocoupler (`false` → force SAFE immediately).
    pub buss_status: bool,
    /// Safety key present (`false` → force SAFE, block all transitions).
    pub key_present: bool,
    /// Igniter break-wire open (`true` = ignition confirmed).
    pub break_wire_open: bool,
    pub command: Command,
}

/// Timing thresholds (milliseconds).
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Maximum time in IGNITING before returning to ARMED. Default: 3 000 ms.
    pub ignition_timeout_ms: u32,
    /// Delay from LOX main open to Kero main open. Default: 500 ms.
    pub kero_delay_ms: u32,
    /// FIRE_BOTH duration before automatic shutdown. Default: 5 000 ms.
    pub target_time_ms: u32,
    /// PURGING duration before returning to SAFE. Default: 4 000 ms.
    pub purge_time_ms: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ignition_timeout_ms: 3_000,
            kero_delay_ms: 500,
            target_time_ms: 5_000,
            purge_time_ms: 4_000,
        }
    }
}

/// Top-level FSM states.
///
/// SAFE covers both nominal idle and the key-absent interlock - there is no
/// separate key-lock state.
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// All outputs de-energised. Power-on default.
    /// Entered on bus loss, key removal, ABORT, or normal depressurisation.
    SAFE,
    /// Pressurant circuit open; system pressurised and ready to fire.
    ARMED,
    /// Fire sequence in progress (see [`HotPhase`]).
    HOT,
    /// Direct operator control.
    MANUAL,
}

/// Sub-phase within [`State::HOT`].
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotPhase {
    /// Igniter energised; waiting for break-wire to open (≤ `ignition_timeout_ms`).
    IGNITING,
    /// LOX main open; waiting `kero_delay_ms` before opening Kero main.
    FIRE_LOX,
    /// Both main valves open; full-thrust biprop combustion.
    FIRE_BOTH,
    /// Mains closed, vent lines open; waiting `purge_time_ms` then → SAFE.
    PURGING,
}

/// Twelve physical outputs driven by the VD board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ValveOutputs {
    /// Actuation master - must be `true` for any pneumatic valve to move.
    pub g3: bool,
    pub g5: bool,
    pub a2: bool,
    pub l1: bool,
    pub k1: bool,
    pub l2: bool,
    pub k2: bool,
    /// LOX tank vent / loading line.
    pub l3: bool,
    /// Kero tank vent / loading line.
    pub k3: bool,
    pub l5: bool,
    pub k5: bool,
    pub ign: bool,
}

// ---------------------------------------------------------------------------
// FSM
// ---------------------------------------------------------------------------

/// Valve-driver FSM.
pub struct ValveFsm {
    state: State,
    state_entry_ms: u32,
    config: Config,
    /// Output shadow for MANUAL mode (seeded from departing state on entry).
    manual_outputs: ValveOutputs,
    /// Only meaningful when `state == HOT`.
    hot_phase: HotPhase,
    hot_phase_entry_ms: u32,
}

impl ValveFsm {
    pub fn new(config: Config) -> Self {
        Self {
            state: State::SAFE,
            state_entry_ms: 0,
            config,
            manual_outputs: ValveOutputs::default(),
            hot_phase: HotPhase::IGNITING,
            hot_phase_entry_ms: 0,
        }
    }

    /// Current top-level state.
    pub fn state(&self) -> State {
        self.state
    }

    /// Current HOT sub-phase. Returns `None` when not in HOT.
    pub fn hot_phase(&self) -> Option<HotPhase> {
        if self.state == State::HOT {
            Some(self.hot_phase)
        } else {
            None
        }
    }

    /// Current output vector (does not advance the FSM).
    pub fn outputs(&self) -> ValveOutputs {
        self.compute_outputs()
    }

    /// Advance the FSM one tick; returns the new output vector.
    ///
    /// `input.now_ms` must be monotonically non-decreasing (wrapping handled).
    pub fn update(&mut self, input: Input) -> ValveOutputs {
        // Bus loss or key absent → SAFE; block all further transitions.
        if !input.buss_status || !input.key_present {
            self.enter_state(State::SAFE, input.now_ms);
            return ValveOutputs::default();
        }

        let time_in_phase = input.now_ms.wrapping_sub(self.hot_phase_entry_ms);

        match self.state {
            State::SAFE => match input.command {
                Command::PRESSURIZE => self.enter_state(State::ARMED, input.now_ms),
                Command::FULL => self.enter_manual(input.now_ms),
                _ => {}
            },

            State::ARMED => match input.command {
                Command::FIRE => {
                    self.enter_state(State::HOT, input.now_ms);
                    self.hot_phase = HotPhase::IGNITING;
                    self.hot_phase_entry_ms = input.now_ms;
                }
                Command::ABORT | Command::DEPRESSURIZE => {
                    self.enter_state(State::SAFE, input.now_ms);
                }
                Command::FULL => self.enter_manual(input.now_ms),
                _ => {}
            },

            State::HOT => {
                if input.command == Command::ABORT {
                    self.enter_state(State::SAFE, input.now_ms);
                } else {
                    self.tick_hot(&input, time_in_phase);
                }
            }

            State::MANUAL => match input.command {
                Command::ORIGIN => self.enter_state(State::SAFE, input.now_ms),
                Command::PRESSURIZE => {
                    let o = &self.manual_outputs;
                    if o.l2 && o.k2 && !o.l5 && !o.k5 {
                        self.enter_state(State::ARMED, input.now_ms);
                    }
                }
                Command::TOGGLE(ch) => self.toggle(ch),
                _ => {}
            },
        }

        self.compute_outputs()
    }

    // -----------------------------------------------------------------------
    // Private
    // -----------------------------------------------------------------------

    fn tick_hot(&mut self, input: &Input, time_in_phase: u32) {
        match self.hot_phase {
            HotPhase::IGNITING => {
                if time_in_phase > self.config.ignition_timeout_ms {
                    // No ignition confirmed within the window → back to ARMED.
                    self.enter_state(State::ARMED, input.now_ms);
                } else if input.break_wire_open {
                    self.enter_phase(HotPhase::FIRE_LOX, input.now_ms);
                }
            }
            HotPhase::FIRE_LOX => {
                if time_in_phase >= self.config.kero_delay_ms {
                    self.enter_phase(HotPhase::FIRE_BOTH, input.now_ms);
                }
            }
            HotPhase::FIRE_BOTH => {
                if time_in_phase >= self.config.target_time_ms {
                    self.enter_phase(HotPhase::PURGING, input.now_ms);
                }
            }
            HotPhase::PURGING => {
                if time_in_phase >= self.config.purge_time_ms {
                    self.enter_state(State::SAFE, input.now_ms);
                }
            }
        }
    }

    fn enter_state(&mut self, s: State, now_ms: u32) {
        self.state = s;
        self.state_entry_ms = now_ms;
    }

    fn enter_phase(&mut self, phase: HotPhase, now_ms: u32) {
        self.hot_phase = phase;
        self.hot_phase_entry_ms = now_ms;
    }

    fn enter_manual(&mut self, now_ms: u32) {
        self.manual_outputs = self.compute_outputs();
        self.state = State::MANUAL;
        self.state_entry_ms = now_ms;
    }

    fn pressurant_outputs() -> ValveOutputs {
        ValveOutputs {
            g3: true,
            a2: true,
            l1: true,
            k1: true,
            l2: true,
            k2: true,
            ..ValveOutputs::default()
        }
    }

    fn compute_outputs(&self) -> ValveOutputs {
        match self.state {
            State::SAFE => ValveOutputs::default(),

            State::ARMED => Self::pressurant_outputs(),

            State::HOT => match self.hot_phase {
                HotPhase::IGNITING => ValveOutputs {
                    ign: true,
                    ..Self::pressurant_outputs()
                },
                HotPhase::FIRE_LOX => ValveOutputs {
                    l5: true,
                    ..Self::pressurant_outputs()
                },
                HotPhase::FIRE_BOTH => ValveOutputs {
                    l5: true,
                    k5: true,
                    ..Self::pressurant_outputs()
                },
                HotPhase::PURGING => ValveOutputs {
                    g3: true,
                    l3: true,
                    k3: true,
                    ..ValveOutputs::default()
                },
            },

            State::MANUAL => self.manual_outputs,
        }
    }

    fn toggle(&mut self, ch: Channel) {
        let o = &mut self.manual_outputs;
        match ch {
            Channel::G3 => o.g3 = !o.g3,
            Channel::G5 => o.g5 = !o.g5,
            Channel::A2 => o.a2 = !o.a2,
            Channel::L1 => o.l1 = !o.l1,
            Channel::K1 => o.k1 = !o.k1,
            Channel::L2 => o.l2 = !o.l2,
            Channel::K2 => o.k2 = !o.k2,
            Channel::L3 => o.l3 = !o.l3,
            Channel::K3 => o.k3 = !o.k3,
            Channel::L5 => o.l5 = !o.l5,
            Channel::K5 => o.k5 = !o.k5,
            Channel::IGN => o.ign = !o.ign,
        }
    }
}

// ---------------------------------------------------------------------------
// Test helpers (not compiled into the embedded binary)
// ---------------------------------------------------------------------------

#[cfg(test)]
impl ValveFsm {
    pub(crate) fn force_state(&mut self, s: State, entry_ms: u32) {
        self.state = s;
        self.state_entry_ms = entry_ms;
        if s == State::HOT {
            self.hot_phase = HotPhase::IGNITING;
            self.hot_phase_entry_ms = entry_ms;
        }
    }

    pub(crate) fn force_hot_phase(&mut self, phase: HotPhase, phase_entry_ms: u32) {
        self.state = State::HOT;
        self.hot_phase = phase;
        self.hot_phase_entry_ms = phase_entry_ms;
    }
}

// ---------------------------------------------------------------------------
// Host unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------

    fn input(now_ms: u32, buss: bool, key: bool, bw: bool, cmd: Command) -> Input {
        Input {
            now_ms,
            buss_status: buss,
            key_present: key,
            break_wire_open: bw,
            command: cmd,
        }
    }

    /// Nominal tick: bus healthy, key present, break wire intact, no command.
    fn tick(now_ms: u32) -> Input {
        input(now_ms, true, true, false, Command::NONE)
    }

    fn cmd(now_ms: u32, c: Command) -> Input {
        input(now_ms, true, true, false, c)
    }

    fn default_fsm() -> ValveFsm {
        ValveFsm::new(Config::default())
    }

    fn short_cfg() -> Config {
        Config {
            ignition_timeout_ms: 3_000,
            kero_delay_ms: 100,
            target_time_ms: 500,
            purge_time_ms: 200,
        }
    }

    /// Advance FSM to HOT::FIRE_BOTH via the public API.
    fn reach_fire_both(fsm: &mut ValveFsm) {
        fsm.update(cmd(0, Command::PRESSURIZE));
        fsm.update(cmd(10, Command::FIRE));
        fsm.update(input(50, true, true, true, Command::NONE)); // break wire → FIRE_LOX
        fsm.update(tick(200)); // kero_delay=100 ms → FIRE_BOTH
    }

    // ------------------------------------------------------------------
    // Power-on state
    // ------------------------------------------------------------------

    #[test]
    fn initial_state_is_safe() {
        assert_eq!(default_fsm().state(), State::SAFE);
    }

    #[test]
    fn safe_outputs_all_zero() {
        assert_eq!(default_fsm().outputs(), ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Output invariants
    // ------------------------------------------------------------------

    #[test]
    fn ign_only_in_hot_igniting() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(cmd(10, Command::FIRE)); // → HOT::IGNITING
        assert!(out.ign);

        let mut fsm2 = default_fsm();
        assert!(!fsm2.outputs().ign);
        fsm2.update(cmd(0, Command::PRESSURIZE));
        assert!(!fsm2.outputs().ign); // ARMED
    }

    #[test]
    fn l5_only_in_fire_phases() {
        let mut fsm = ValveFsm::new(short_cfg());
        assert!(!fsm.outputs().l5); // SAFE
        fsm.update(cmd(0, Command::PRESSURIZE));
        assert!(!fsm.outputs().l5); // ARMED
        fsm.update(cmd(10, Command::FIRE));
        assert!(!fsm.outputs().l5); // IGNITING

        fsm.update(input(50, true, true, true, Command::NONE));
        assert!(fsm.outputs().l5); // FIRE_LOX

        fsm.update(tick(200));
        assert!(fsm.outputs().l5); // FIRE_BOTH
    }

    #[test]
    fn k5_only_in_fire_both() {
        let mut fsm = ValveFsm::new(short_cfg());
        reach_fire_both(&mut fsm);
        assert!(fsm.outputs().k5 && fsm.outputs().l5);

        let out = fsm.update(cmd(300, Command::ABORT));
        assert!(!out.k5);
    }

    #[test]
    fn purge_outputs_correct_valve_combination() {
        let mut fsm = ValveFsm::new(short_cfg());
        reach_fire_both(&mut fsm);
        // target_time=500 ms; FIRE_BOTH entered at t=200; t=701 → 501 ms elapsed
        let out = fsm.update(tick(701));
        assert_eq!(fsm.hot_phase(), Some(HotPhase::PURGING));
        assert!(out.g3 && out.l3 && out.k3);
        assert!(!out.a2 && !out.l5 && !out.k5 && !out.ign);
    }

    // ------------------------------------------------------------------
    // Happy path: full fire sequence
    // ------------------------------------------------------------------

    #[test]
    fn happy_path_full_fire_sequence() {
        let mut fsm = ValveFsm::new(short_cfg());

        // SAFE → ARMED
        let out = fsm.update(cmd(0, Command::PRESSURIZE));
        assert_eq!(fsm.state(), State::ARMED);
        assert!(out.g3 && out.a2 && out.l1 && out.k1 && out.l2 && out.k2);
        assert!(!out.l5 && !out.k5 && !out.ign);

        // ARMED → HOT::IGNITING
        let out = fsm.update(cmd(10, Command::FIRE));
        assert_eq!(fsm.state(), State::HOT);
        assert_eq!(fsm.hot_phase(), Some(HotPhase::IGNITING));
        assert!(out.ign && !out.l5 && !out.k5);

        // IGNITING → FIRE_LOX (break wire at t=50)
        let out = fsm.update(input(50, true, true, true, Command::NONE));
        assert_eq!(fsm.hot_phase(), Some(HotPhase::FIRE_LOX));
        assert!(out.l5 && !out.k5 && !out.ign);

        // FIRE_LOX → FIRE_BOTH (kero_delay=100 ms; 150 ms elapsed)
        let out = fsm.update(tick(200));
        assert_eq!(fsm.hot_phase(), Some(HotPhase::FIRE_BOTH));
        assert!(out.l5 && out.k5);

        // FIRE_BOTH → PURGING (target_time=500 ms; 501 ms elapsed since t=200)
        let out = fsm.update(tick(701));
        assert_eq!(fsm.hot_phase(), Some(HotPhase::PURGING));
        assert!(!out.l5 && !out.k5 && !out.a2);
        assert!(out.l3 && out.k3);

        // PURGING → SAFE (purge_time=200 ms; 201 ms elapsed since t=701)
        let out = fsm.update(tick(902));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Bus loss and key interlock - both collapse to SAFE
    // ------------------------------------------------------------------

    #[test]
    fn buss_low_forces_safe_from_every_state() {
        for &s in &[State::SAFE, State::ARMED, State::MANUAL] {
            let mut fsm = ValveFsm::new(short_cfg());
            fsm.force_state(s, 0);
            let out = fsm.update(input(1, false, true, false, Command::NONE));
            assert_eq!(
                out,
                ValveOutputs::default(),
                "BUSS low from {s:?}: wrong outputs"
            );
            assert_eq!(
                fsm.state(),
                State::SAFE,
                "BUSS low from {s:?}: expected SAFE"
            );
        }
        for &phase in &[
            HotPhase::IGNITING,
            HotPhase::FIRE_LOX,
            HotPhase::FIRE_BOTH,
            HotPhase::PURGING,
        ] {
            let mut fsm = ValveFsm::new(short_cfg());
            fsm.force_hot_phase(phase, 0);
            let out = fsm.update(input(1, false, true, false, Command::NONE));
            assert_eq!(
                out,
                ValveOutputs::default(),
                "BUSS low from HOT::{phase:?}: wrong outputs"
            );
            assert_eq!(
                fsm.state(),
                State::SAFE,
                "BUSS low from HOT::{phase:?}: expected SAFE"
            );
        }
    }

    #[test]
    fn buss_low_overrides_key_removal() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.force_state(State::ARMED, 0);
        let out = fsm.update(input(1, false, false, false, Command::NONE));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn key_absent_forces_safe_from_armed() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(input(1, true, false, false, Command::NONE));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn safe_ignores_pressurize_when_key_absent() {
        let mut fsm = default_fsm();
        // PRESSURIZE with key absent must be a no-op
        let out = fsm.update(input(0, true, false, false, Command::PRESSURIZE));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn safe_accepts_pressurize_when_key_present() {
        let mut fsm = default_fsm();
        let out = fsm.update(cmd(0, Command::PRESSURIZE));
        assert_eq!(fsm.state(), State::ARMED);
        assert!(out.g3);
    }

    // ------------------------------------------------------------------
    // Abort paths
    // ------------------------------------------------------------------

    #[test]
    fn abort_from_armed_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(cmd(10, Command::ABORT));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn abort_from_hot_igniting_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        fsm.update(cmd(10, Command::FIRE));
        let out = fsm.update(cmd(20, Command::ABORT));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn abort_from_hot_fire_lox_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::PRESSURIZE));
        fsm.update(cmd(10, Command::FIRE));
        fsm.update(input(20, true, true, true, Command::NONE)); // → FIRE_LOX
        let out = fsm.update(cmd(30, Command::ABORT));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn abort_from_hot_fire_both_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        reach_fire_both(&mut fsm);
        let out = fsm.update(cmd(300, Command::ABORT));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Ignition timeout
    // ------------------------------------------------------------------

    #[test]
    fn ignition_timeout_returns_to_armed() {
        let mut fsm = ValveFsm::new(short_cfg()); // timeout = 3 000 ms
        fsm.update(cmd(0, Command::PRESSURIZE));
        fsm.update(cmd(100, Command::FIRE)); // enter HOT::IGNITING at t=100
        let out = fsm.update(tick(3_101)); // 3 001 ms elapsed → timeout
        assert_eq!(fsm.state(), State::ARMED);
        assert!(!out.ign);
    }

    // ------------------------------------------------------------------
    // Depressurize from ARMED
    // ------------------------------------------------------------------

    #[test]
    fn depressurize_from_armed_goes_to_safe() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::PRESSURIZE));
        let out = fsm.update(cmd(100, Command::DEPRESSURIZE));
        assert_eq!(fsm.state(), State::SAFE);
        assert_eq!(out, ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Manual mode
    // ------------------------------------------------------------------

    #[test]
    fn manual_enters_from_safe_and_exits_via_origin() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::FULL));
        assert_eq!(fsm.state(), State::MANUAL);
        fsm.update(cmd(10, Command::ORIGIN));
        assert_eq!(fsm.state(), State::SAFE);
    }

    #[test]
    fn manual_toggle_changes_output() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::FULL));
        assert!(!fsm.outputs().g3);
        fsm.update(cmd(10, Command::TOGGLE(Channel::G3)));
        assert!(fsm.outputs().g3);
        fsm.update(cmd(20, Command::TOGGLE(Channel::G3)));
        assert!(!fsm.outputs().g3);
    }

    #[test]
    fn manual_to_armed_requires_iso_open_mains_closed() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::FULL));
        fsm.update(cmd(10, Command::TOGGLE(Channel::L2)));
        fsm.update(cmd(20, Command::TOGGLE(Channel::K2)));
        assert!(!fsm.outputs().l5 && !fsm.outputs().k5);
        fsm.update(cmd(30, Command::PRESSURIZE));
        assert_eq!(fsm.state(), State::ARMED);
    }

    #[test]
    fn manual_to_armed_blocked_if_mains_open() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::FULL));
        fsm.update(cmd(10, Command::TOGGLE(Channel::L2)));
        fsm.update(cmd(20, Command::TOGGLE(Channel::K2)));
        fsm.update(cmd(25, Command::TOGGLE(Channel::L5))); // open L5 main
        fsm.update(cmd(30, Command::PRESSURIZE));
        assert_eq!(
            fsm.state(),
            State::MANUAL,
            "PRESSURIZE must be blocked when L5 is open"
        );
    }
}
