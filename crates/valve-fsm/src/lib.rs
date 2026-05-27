#![no_std]
#![doc = include_str!("../README.md")]

// Test harness on host requires std's panic handler.
#[cfg(test)]
extern crate std;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// Every physical channel on the VD board.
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
    Ign,
}

/// Commands accepted by the FSM from the control interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    None,
    N2Load,
    LoxLoad,
    KeroLoad,
    /// Enter the Armed/pressurant-open state.
    Pressurize,
    /// Begin ignition sequence (Armed → Ignition).
    Fire,
    /// Emergency stop - freezes all outputs to zero (Safe) from any fire or Armed state.
    /// Does NOT vent: approaching a pressurised system immediately after an abort may be unsafe.
    /// Use `Depressurize` for a controlled vent once the area is confirmed clear.
    Abort,
    /// Controlled vent - transitions to Purge from Safe/Armed.
    Depressurize,
    /// Enter Manual override mode.
    Full,
    /// Exit Manual back to Safe (resets all outputs).
    Origin,
    /// End a fill operation and return to Safe.
    Stop,
    /// Manual mode only: toggle one channel. Ignored in all other states.
    Toggle(Channel),
}

/// Inputs sampled on every FSM tick.
///
/// **The FSM does not read IPS4140HQ status pins.** Per-channel fault feedback
/// from the driver IC is forwarded to telemetry only and does not influence
/// any state transition. Include only signals that actually belong in the FSM.
#[derive(Debug, Clone, Copy)]
pub struct Input {
    /// Monotonic millisecond timestamp provided by the caller.
    /// No timer dependency in this crate - the caller owns the clock.
    pub now_ms: u32,
    /// Bus power health from optocoupler (LOW = false = bus lost → force Safe).
    pub buss_status: bool,
    /// Safety key switch present (false = key removed → KeyLock).
    pub key_present: bool,
    /// Igniter break-wire (true = wire open = ignition confirmed).
    pub break_wire_open: bool,
    /// Command from the control interface for this tick.
    pub command: Command,
}

/// Timing thresholds (milliseconds). All configurable at construction time.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Maximum time waiting for break-wire to open after igniter fires. Default: 3 000 ms.
    pub ignition_timeout_ms: u32,
    /// Delay from LOX-main-open before Kero-main-open. Default: application-specific.
    pub kero_delay_ms: u32,
    /// FireBoth duration before automatic shutdown. Default: application-specific.
    pub target_time_ms: u32,
    /// Purge/vent duration before returning to Safe. Default: application-specific.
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

/// FSM states.
///
/// ## Merged states
///
/// The initial design had separate `Pressurize` and `Armed` states whose Moore output vectors were
/// **identical**: `{G3, A2, L1, K1, L2, K2}` all energised, everything else off. Two Moore states
/// with identical outputs and overlapping transition guards have no structural reason to exist
/// separately. They are merged into `Armed`. The pressurant circuit opens on entry; `CMD_FIRE` is
/// accepted immediately. Pressure-nominal interlocks belong in the command sender, not the FSM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// All outputs de-energised. NC valves spring to closed. Power-on default.
    Safe,
    /// Loading vehicle N₂ pressurant bottle from ground supply (G3=1, G5=1).
    N2Load,
    /// Loading LOX propellant into L4 from external ground source (G3=1, L3=1).
    LoxLoad,
    /// Loading Kero propellant into K4 from external ground source (G3=1, K3=1).
    KeroLoad,
    /// Pressurant circuit open; system pressurising / ready to fire.
    /// (Merged from separate Pressurize + Armed - see module docs for rationale.)
    Armed,
    /// Igniter relay energised. Waiting for break-wire to confirm ignition (≤ timeout).
    Ignition,
    /// LOX main (L5) open, LOX flowing. Waiting for `kero_delay` before Kero opens.
    FireLox,
    /// Both main valves (L5, K5) open. Full-thrust biprop fire.
    FireBoth,
    /// Post-fire / abort vent: pressurant closed, L3+K3 open to depressurise tanks
    /// back through the ground loading lines. Timed exit to Safe.
    Purge,
    /// Direct operator control. Outputs are operator-driven via `Toggle` commands.
    /// This is the only state that violates strict Moore semantics; see module docs.
    Manual,
    /// Key removed: all outputs de-energised (G3=0 → NC valves spring to closed).
    /// Exits to Safe only on key reinsertion.
    /// `BUSS_STATUS=0` bypasses this state and goes directly to Safe.
    KeyLock,
}

/// The twelve physical outputs driven by the VD board.
///
/// In a Moore FSM these are a **pure function of `State`**, with the sole exception
/// of `Manual` where they are tracked in [`ValveFsm::manual_outputs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ValveOutputs {
    /// Ground actuation master - must be true for any pneumatic valve to move.
    pub g3: bool,
    pub g5: bool,
    pub a2: bool,
    pub l1: bool,
    pub k1: bool,
    pub l2: bool,
    pub k2: bool,
    /// Also used as the Purge vent path (open to depressurise tanks through loading lines).
    pub l3: bool,
    /// Also used as the Purge vent path.
    pub k3: bool,
    pub l5: bool,
    pub k5: bool,
    pub ign: bool,
}

// ---------------------------------------------------------------------------
// FSM
// ---------------------------------------------------------------------------

/// Valve driver Moore FSM.
pub struct ValveFsm {
    state: State,
    /// Absolute timestamp (ms) of when the current state was entered.
    state_entry_ms: u32,
    config: Config,
    /// Outputs for the Manual pseudo-Moore state. Seeded from the departing
    /// state's outputs when Manual is entered; updated by Toggle commands.
    manual_outputs: ValveOutputs,
}

impl ValveFsm {
    pub fn new(config: Config) -> Self {
        Self {
            state: State::Safe,
            state_entry_ms: 0,
            config,
            manual_outputs: ValveOutputs::default(),
        }
    }

    /// Current FSM state.
    pub fn state(&self) -> State {
        self.state
    }

    /// Current output vector (shorthand for `outputs_for_state(self.state())`).
    pub fn outputs(&self) -> ValveOutputs {
        self.outputs_for_state(self.state)
    }

    /// Moore output function for a given state.
    ///
    /// For [`State::Manual`] this returns the current `manual_outputs` shadow register,
    /// which is only meaningful when the FSM is actually in that state.
    /// All other states are a pure function of the state label.
    pub fn outputs_for_state(&self, s: State) -> ValveOutputs {
        // Pressurant circuit base: G3+A2+L1+K1+L2+K2 all on.
        let pressurant = ValveOutputs {
            g3: true,
            a2: true,
            l1: true,
            k1: true,
            l2: true,
            k2: true,
            ..ValveOutputs::default()
        };

        match s {
            State::Safe | State::KeyLock => ValveOutputs::default(),

            State::N2Load => ValveOutputs { g3: true, g5: true, ..ValveOutputs::default() },
            State::LoxLoad => ValveOutputs { g3: true, l3: true, ..ValveOutputs::default() },
            State::KeroLoad => ValveOutputs { g3: true, k3: true, ..ValveOutputs::default() },

            State::Armed => pressurant,
            State::Ignition => ValveOutputs { ign: true, ..pressurant },
            State::FireLox => ValveOutputs { l5: true, ..pressurant },
            State::FireBoth => ValveOutputs { l5: true, k5: true, ..pressurant },

            // Purge: close pressurant supply, open loading lines to vent tanks through ground.
            State::Purge => ValveOutputs { g3: true, l3: true, k3: true, ..ValveOutputs::default() },

            // Pseudo-Moore: outputs depend on operator Toggle history, not on state alone.
            State::Manual => self.manual_outputs,
        }
    }

    /// Advance the FSM by one tick and return the new output vector.
    ///
    /// `input.now_ms` must be a monotonically non-decreasing millisecond counter.
    /// Wrapping arithmetic is used so that a 32-bit overflow after ~49 days is handled correctly.
    pub fn update(&mut self, input: Input) -> ValveOutputs {
        // BUSS_STATUS takes absolute priority over every other input, including the key switch.
        // Bus power lost → Safe immediately (G3=0, NC valves spring to closed).
        if !input.buss_status {
            self.transition_to(State::Safe, input.now_ms);
            return ValveOutputs::default();
        }

        let time_in_state = input.now_ms.wrapping_sub(self.state_entry_ms);

        match self.next_state(&input, time_in_state) {
            Some(next) => {
                if next == State::Manual {
                    // Seed manual outputs from the leaving state so the operator starts
                    // from the current physical configuration.
                    self.manual_outputs = self.outputs_for_state(self.state);
                }
                self.transition_to(next, input.now_ms);
            }
            None => {
                // No state transition - apply Toggle commands while in Manual.
                if self.state == State::Manual {
                    if let Command::Toggle(ch) = input.command {
                        self.toggle(ch);
                    }
                }
            }
        }

        self.outputs_for_state(self.state)
    }

    // -----------------------------------------------------------------------
    // Private helpers
    // -----------------------------------------------------------------------

    fn transition_to(&mut self, s: State, now_ms: u32) {
        self.state = s;
        self.state_entry_ms = now_ms;
    }

    /// Compute the next state given the current inputs and time spent in the current state.
    /// Returns `None` to remain in the current state.
    fn next_state(&self, input: &Input, time_in_state: u32) -> Option<State> {
        // Key removed → KeyLock from any state except KeyLock itself.
        if !input.key_present && self.state != State::KeyLock {
            return Some(State::KeyLock);
        }

        match self.state {
            State::Safe => match input.command {
                Command::N2Load => Some(State::N2Load),
                Command::LoxLoad => Some(State::LoxLoad),
                Command::KeroLoad => Some(State::KeroLoad),
                Command::Pressurize => Some(State::Armed),
                Command::Depressurize => Some(State::Purge),
                Command::Full => Some(State::Manual),
                _ => None,
            },

            State::N2Load => match input.command {
                Command::Stop | Command::Abort => Some(State::Safe),
                _ => None,
            },

            State::LoxLoad => match input.command {
                Command::Stop | Command::Abort => Some(State::Safe),
                Command::KeroLoad => Some(State::KeroLoad),
                _ => None,
            },

            State::KeroLoad => match input.command {
                Command::Stop | Command::Abort => Some(State::Safe),
                _ => None,
            },

            State::Armed => match input.command {
                Command::Fire => Some(State::Ignition),
                // ABORT: freeze immediately (Safe). The area may be unsafe to approach.
                // DEPRESSURIZE: controlled vent when the area is confirmed clear.
                Command::Abort => Some(State::Safe),
                Command::Depressurize => Some(State::Purge),
                Command::Full => Some(State::Manual),
                _ => None,
            },

            State::Ignition => {
                match input.command {
                    // ABORT from any fire state → Safe (freeze, no venting).
                    Command::Abort => return Some(State::Safe),
                    Command::Full => return Some(State::Manual),
                    _ => {}
                }
                // Timeout takes priority: if we exceed the window, back to Armed
                // regardless of break-wire state (late ignition is ambiguous).
                if time_in_state > self.config.ignition_timeout_ms {
                    Some(State::Armed)
                } else if input.break_wire_open {
                    Some(State::FireLox)
                } else {
                    None
                }
            }

            State::FireLox => {
                match input.command {
                    Command::Abort => return Some(State::Safe),
                    Command::Full => return Some(State::Manual),
                    _ => {}
                }
                if time_in_state >= self.config.kero_delay_ms {
                    Some(State::FireBoth)
                } else {
                    None
                }
            }

            State::FireBoth => {
                match input.command {
                    Command::Abort => return Some(State::Safe),
                    Command::Full => return Some(State::Manual),
                    _ => {}
                }
                if time_in_state >= self.config.target_time_ms {
                    Some(State::Purge)
                } else {
                    None
                }
            }

            // Purge runs to completion on timer only; no command interrupts it.
            State::Purge => {
                if time_in_state >= self.config.purge_time_ms {
                    Some(State::Safe)
                } else {
                    None
                }
            }

            State::Manual => match input.command {
                Command::Origin => Some(State::Safe),
                Command::Pressurize => {
                    let o = &self.manual_outputs;
                    // Allow transition to Armed only when the system is in a safe
                    // pressurant-ready configuration: iso valves open, main valves closed.
                    if o.l2 && o.k2 && !o.l5 && !o.k5 {
                        Some(State::Armed)
                    } else {
                        None
                    }
                }
                // Toggle handled in update() when next_state returns None.
                _ => None,
            },

            State::KeyLock => {
                if input.key_present {
                    Some(State::Safe)
                } else {
                    None
                }
            }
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
            Channel::Ign => o.ign = !o.ign,
        }
    }
}

// ---------------------------------------------------------------------------
// Test-only helpers (not compiled into the embedded binary)
// ---------------------------------------------------------------------------

#[cfg(test)]
impl ValveFsm {
    /// Directly force state and entry timestamp. Test use only.
    fn force_state(&mut self, s: State, entry_ms: u32) {
        self.state = s;
        self.state_entry_ms = entry_ms;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // ------------------------------------------------------------------
    // Helpers
    // ------------------------------------------------------------------

    fn input(now_ms: u32, buss: bool, key: bool, bw: bool, cmd: Command) -> Input {
        Input { now_ms, buss_status: buss, key_present: key, break_wire_open: bw, command: cmd }
    }

    /// Nominal tick: bus healthy, key present, break wire intact, no command.
    fn tick(now_ms: u32) -> Input {
        input(now_ms, true, true, false, Command::None)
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

    /// Drive the FSM to FireBoth using the public API.
    fn reach_fire_both(fsm: &mut ValveFsm) {
        fsm.update(cmd(0, Command::Pressurize));        // → Armed
        fsm.update(cmd(10, Command::Fire));             // → Ignition
        // break wire opens at t=50 (< 3 000 ms timeout)
        fsm.update(input(50, true, true, true, Command::None)); // → FireLox
        // kero_delay = 100 ms; tick at t=200 (150 ms in FireLox)
        fsm.update(tick(200));                          // → FireBoth
    }

    // ------------------------------------------------------------------
    // Initial state
    // ------------------------------------------------------------------

    #[test]
    fn initial_state_is_safe() {
        let fsm = default_fsm();
        assert_eq!(fsm.state(), State::Safe);
    }

    // ------------------------------------------------------------------
    // Moore output correctness
    // ------------------------------------------------------------------

    #[test]
    fn safe_outputs_all_zero() {
        let fsm = default_fsm();
        assert_eq!(fsm.outputs_for_state(State::Safe), ValveOutputs::default());
    }

    #[test]
    fn keylock_outputs_all_zero() {
        let fsm = default_fsm();
        assert_eq!(fsm.outputs_for_state(State::KeyLock), ValveOutputs::default());
    }

    #[test]
    fn ign_asserted_only_in_ignition_state() {
        let fsm = default_fsm();
        let moore_states = [
            State::Safe, State::N2Load, State::LoxLoad, State::KeroLoad,
            State::Armed, State::FireLox, State::FireBoth, State::Purge, State::KeyLock,
        ];
        for &s in &moore_states {
            assert!(!fsm.outputs_for_state(s).ign, "IGN must be 0 in {s:?}");
        }
        assert!(fsm.outputs_for_state(State::Ignition).ign, "IGN must be 1 in Ignition");
    }

    #[test]
    fn l5_only_in_fire_states() {
        let fsm = default_fsm();
        let non_fire = [
            State::Safe, State::N2Load, State::LoxLoad, State::KeroLoad,
            State::Armed, State::Ignition, State::Purge, State::KeyLock,
        ];
        for &s in &non_fire {
            assert!(!fsm.outputs_for_state(s).l5, "L5 must be 0 in {s:?}");
        }
        assert!(fsm.outputs_for_state(State::FireLox).l5);
        assert!(fsm.outputs_for_state(State::FireBoth).l5);
    }

    #[test]
    fn k5_only_in_fire_both() {
        let fsm = default_fsm();
        let non_fire_both = [
            State::Safe, State::N2Load, State::LoxLoad, State::KeroLoad,
            State::Armed, State::Ignition, State::FireLox, State::Purge, State::KeyLock,
        ];
        for &s in &non_fire_both {
            assert!(!fsm.outputs_for_state(s).k5, "K5 must be 0 in {s:?}");
        }
        assert!(fsm.outputs_for_state(State::FireBoth).k5);
    }

    #[test]
    fn purge_outputs_correct_valve_combination() {
        let fsm = default_fsm();
        let o = fsm.outputs_for_state(State::Purge);
        assert!(o.g3,  "G3 must be on during Purge (actuation needed)");
        assert!(o.l3,  "L3 must open during Purge (vent path)");
        assert!(o.k3,  "K3 must open during Purge (vent path)");
        assert!(!o.a2, "A2 must be closed during Purge");
        assert!(!o.l5, "L5 must be closed during Purge");
        assert!(!o.k5, "K5 must be closed during Purge");
        assert!(!o.ign,"IGN must be off during Purge");
    }

    #[test]
    fn moore_outputs_are_deterministic() {
        let fsm1 = default_fsm();
        let fsm2 = default_fsm();
        let moore_states = [
            State::Safe, State::N2Load, State::LoxLoad, State::KeroLoad,
            State::Armed, State::Ignition, State::FireLox, State::FireBoth,
            State::Purge, State::KeyLock,
        ];
        for &s in &moore_states {
            assert_eq!(
                fsm1.outputs_for_state(s),
                fsm2.outputs_for_state(s),
                "Moore outputs must be identical for two FSMs in {s:?}"
            );
        }
    }

    // ------------------------------------------------------------------
    // Global transition: BUSS_STATUS
    // ------------------------------------------------------------------

    #[test]
    fn buss_low_forces_safe_from_every_state() {
        let all_states = [
            State::Safe, State::N2Load, State::LoxLoad, State::KeroLoad,
            State::Armed, State::Ignition, State::FireLox, State::FireBoth,
            State::Purge, State::Manual, State::KeyLock,
        ];
        for &s in &all_states {
            let mut fsm = ValveFsm::new(short_cfg());
            fsm.force_state(s, 0);
            let out = fsm.update(input(1, false, true, false, Command::None));
            assert_eq!(out, ValveOutputs::default(), "BUSS low from {s:?}: wrong outputs");
            assert_eq!(fsm.state(), State::Safe, "BUSS low from {s:?}: expected Safe");
        }
    }

    #[test]
    fn buss_low_overrides_key_removal() {
        // Both BUSS low and key removed simultaneously → Safe (not KeyLock).
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.force_state(State::Armed, 0);
        let out = fsm.update(input(1, false, false, false, Command::None));
        assert_eq!(fsm.state(), State::Safe);
        assert_eq!(out, ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Global transition: key removal → KeyLock
    // ------------------------------------------------------------------

    #[test]
    fn key_removed_forces_keylock() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::Pressurize)); // → Armed
        let out = fsm.update(input(1, true, false, false, Command::None));
        assert_eq!(fsm.state(), State::KeyLock);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn keylock_exits_to_safe_on_key_reinsert() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.force_state(State::KeyLock, 0);
        let out = fsm.update(cmd(1, Command::None));
        assert_eq!(fsm.state(), State::Safe);
        assert_eq!(out, ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Normal fire sequence (happy path)
    // ------------------------------------------------------------------

    #[test]
    fn happy_path_full_fire_sequence() {
        let mut fsm = ValveFsm::new(short_cfg());

        // Safe → Armed
        let out = fsm.update(cmd(0, Command::Pressurize));
        assert_eq!(fsm.state(), State::Armed);
        assert!(out.g3 && out.a2 && out.l1 && out.k1 && out.l2 && out.k2);
        assert!(!out.l5 && !out.k5 && !out.ign);

        // Armed → Ignition
        let out = fsm.update(cmd(10, Command::Fire));
        assert_eq!(fsm.state(), State::Ignition);
        assert!(out.ign);
        assert!(!out.l5 && !out.k5);

        // Ignition → FireLox (break wire opens at t=50, within 3 000 ms timeout)
        let out = fsm.update(input(50, true, true, true, Command::None));
        assert_eq!(fsm.state(), State::FireLox);
        assert!(out.l5 && !out.k5 && !out.ign);

        // FireLox → FireBoth (kero_delay = 100 ms; 150 ms has elapsed)
        let out = fsm.update(tick(200));
        assert_eq!(fsm.state(), State::FireBoth);
        assert!(out.l5 && out.k5);

        // FireBoth → Purge (target_time = 500 ms; 501 ms elapsed since entry at t=200)
        let out = fsm.update(tick(701));
        assert_eq!(fsm.state(), State::Purge);
        assert!(!out.l5 && !out.k5 && !out.a2);
        assert!(out.l3 && out.k3);

        // Purge → Safe (purge_time = 200 ms; 201 ms elapsed since entry at t=701)
        let out = fsm.update(tick(902));
        assert_eq!(fsm.state(), State::Safe);
        assert_eq!(out, ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Abort paths
    // ------------------------------------------------------------------

    #[test]
    fn abort_from_ignition_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::Pressurize));
        fsm.update(cmd(10, Command::Fire));
        assert_eq!(fsm.state(), State::Ignition);

        // ABORT must freeze immediately: all outputs off, no auto-vent.
        let out = fsm.update(cmd(20, Command::Abort));
        assert_eq!(fsm.state(), State::Safe);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn abort_from_fire_lox_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::Pressurize));
        fsm.update(cmd(10, Command::Fire));
        fsm.update(input(20, true, true, true, Command::None)); // → FireLox

        let out = fsm.update(cmd(30, Command::Abort));
        assert_eq!(fsm.state(), State::Safe);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn abort_from_fire_both_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        reach_fire_both(&mut fsm);
        assert_eq!(fsm.state(), State::FireBoth);

        let out = fsm.update(cmd(300, Command::Abort));
        assert_eq!(fsm.state(), State::Safe);
        assert_eq!(out, ValveOutputs::default());
    }

    #[test]
    fn abort_from_armed_freezes_to_safe() {
        let mut fsm = ValveFsm::new(short_cfg());
        fsm.update(cmd(0, Command::Pressurize));
        assert_eq!(fsm.state(), State::Armed);

        let out = fsm.update(cmd(10, Command::Abort));
        assert_eq!(fsm.state(), State::Safe);
        assert_eq!(out, ValveOutputs::default());
    }

    // ------------------------------------------------------------------
    // Ignition timeout
    // ------------------------------------------------------------------

    #[test]
    fn ignition_timeout_returns_to_armed() {
        let mut fsm = ValveFsm::new(short_cfg()); // ignition_timeout = 3 000 ms
        fsm.update(cmd(0, Command::Pressurize));
        fsm.update(cmd(100, Command::Fire)); // enter Ignition at t=100
        assert_eq!(fsm.state(), State::Ignition);

        // Tick at t=3 101 → 3 001 ms in state, break wire still intact → timeout
        let out = fsm.update(tick(3_101));
        assert_eq!(fsm.state(), State::Armed, "timeout with intact break wire must return to Armed");
        assert!(!out.ign);
    }

    // ------------------------------------------------------------------
    // Fill sequences
    // ------------------------------------------------------------------

    #[test]
    fn n2_load_cycle() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::N2Load));
        assert_eq!(fsm.state(), State::N2Load);
        let o = fsm.outputs_for_state(State::N2Load);
        assert!(o.g3 && o.g5);
        assert!(!o.a2 && !o.l5 && !o.k5 && !o.ign);

        fsm.update(cmd(100, Command::Stop));
        assert_eq!(fsm.state(), State::Safe);
    }

    #[test]
    fn lox_then_kero_load_cycle() {
        let mut fsm = default_fsm();

        fsm.update(cmd(0, Command::LoxLoad));
        assert_eq!(fsm.state(), State::LoxLoad);
        assert!(fsm.outputs_for_state(State::LoxLoad).l3);
        assert!(!fsm.outputs_for_state(State::LoxLoad).k3);

        fsm.update(cmd(100, Command::KeroLoad));
        assert_eq!(fsm.state(), State::KeroLoad);
        assert!(fsm.outputs_for_state(State::KeroLoad).k3);
        assert!(!fsm.outputs_for_state(State::KeroLoad).l3);

        fsm.update(cmd(200, Command::Stop));
        assert_eq!(fsm.state(), State::Safe);
    }

    #[test]
    fn abort_during_lox_load_returns_to_safe() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::LoxLoad));
        fsm.update(cmd(100, Command::Abort));
        assert_eq!(fsm.state(), State::Safe);
    }

    // ------------------------------------------------------------------
    // Depressurize
    // ------------------------------------------------------------------

    #[test]
    fn depressurize_from_armed_goes_to_purge() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::Pressurize));
        let out = fsm.update(cmd(100, Command::Depressurize));
        assert_eq!(fsm.state(), State::Purge);
        assert!(out.l3 && out.k3 && !out.a2 && !out.l5 && !out.k5);
    }

    #[test]
    fn depressurize_from_safe_goes_to_purge() {
        // Handles the case where tanks remain pressurised after a KeyLock event.
        let mut fsm = default_fsm();
        let out = fsm.update(cmd(0, Command::Depressurize));
        assert_eq!(fsm.state(), State::Purge);
        assert!(out.l3 && out.k3);
    }

    // ------------------------------------------------------------------
    // Manual mode
    // ------------------------------------------------------------------

    #[test]
    fn manual_enters_from_safe_and_exits_via_origin() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::Full));
        assert_eq!(fsm.state(), State::Manual);

        fsm.update(cmd(10, Command::Origin));
        assert_eq!(fsm.state(), State::Safe);
    }

    #[test]
    fn manual_toggle_changes_output() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::Full));

        // G3 starts at the Safe state's output (false), seed from Safe.
        let out_before = fsm.outputs();
        assert!(!out_before.g3);

        fsm.update(cmd(10, Command::Toggle(Channel::G3)));
        assert!(fsm.outputs().g3, "Toggle should have opened G3");

        fsm.update(cmd(20, Command::Toggle(Channel::G3)));
        assert!(!fsm.outputs().g3, "Second toggle should have closed G3");
    }

    #[test]
    fn manual_to_armed_requires_iso_open_mains_closed() {
        let mut fsm = default_fsm();
        // Enter armed first so manual_outputs are seeded with the pressurant config.
        fsm.update(cmd(0, Command::Pressurize)); // → Armed
        fsm.update(cmd(10, Command::Full));       // → Manual (seeded with Armed outputs)

        // Armed outputs have L2=1, K2=1, L5=0, K5=0 → should allow Pressurize → Armed.
        fsm.update(cmd(20, Command::Pressurize));
        assert_eq!(fsm.state(), State::Armed);
    }

    #[test]
    fn manual_to_armed_blocked_if_mains_open() {
        let mut fsm = default_fsm();
        fsm.update(cmd(0, Command::Full)); // enter Manual seeded from Safe (all 0)

        // Toggle L5 open - Pressurize should be blocked.
        fsm.update(cmd(10, Command::Toggle(Channel::L5)));
        assert!(fsm.outputs().l5);

        fsm.update(cmd(20, Command::Pressurize));
        assert_eq!(fsm.state(), State::Manual, "Pressurize must be blocked when L5 is open");
    }
}
