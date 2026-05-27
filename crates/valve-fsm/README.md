# valve-fsm

A `#![no_std]` **Moore finite state machine** for the APRL June 2026 hotfire valve driver.

The FSM is deliberately ignorant of IPS4140HQ per-channel fault feedback - that data is forwarded to
telemetry at the firmware layer and does not drive any state transition. The FSM is driven only by
commands, timing, `BUSS_STATUS`, key-switch state, and the igniter break-wire.

---

## Channels


| Designator | Fitting Map Name | Description |
|---|---|---|
| `G3` | Ground Actuation | Ground actuation master - N2 supply to all solenoid pilots. Must be energised before any pneumatic valve can move. |
| `G5` | Ground N2 Fill |  External N2 loading into vehicle pressurant bottle |
| `A2` | N2 Distribution |  Vehicle N2 distribution valve (releases pressurant to the rest of the system) |
| `L1` | LOX Reg Dome |  LOX reg dome - sets regulated LOX-side pressurant pressure |
| `K1` | Kero Reg Dome |  Kero reg dome - sets regulated Kero-side pressurant pressure |
| `L2` | LOX Iso |  LOX isolation - routes regulated N2 from L1 dome to LOX tank (L4) |
| `K2` | Kero Iso |  Kero isolation - routes regulated N2 from K1 dome to Kero tank (K4) |
| `L3` | LOX Pressurant |  LOX tank loading **and** Purge vent path (external ground LOX supply → L4) |
| `K3` | Kero Pressurant |  Kero tank loading **and** Purge vent path (external ground Kero supply → K4) |
| `L5` | LOX Feed |  LOX main feed to engine D1 (single pneumatically actuated valve; ignore the manual valve on this line) |
| `K5` | Kero Feed |  Kero main feed to engine D1 |
| `IGN` | xxx |  Igniter relay (external relay; energised for one FSM state only) |

---

## State Diagram

```mermaid
flowchart TB
    classDef safe fill:#546e7a,stroke:#37474f,color:#eceff1
    classDef gnd fill:#1565c0,stroke:#0d47a1,color:#fff
    classDef armed fill:#e65100,stroke:#bf360c,color:#fff
    classDef firing fill:#b71c1c,stroke:#7f0000,color:#fff
    classDef purge fill:#2e7d32,stroke:#1b5e20,color:#fff
    classDef manual fill:#6a1b9a,stroke:#4a148c,color:#fff
    classDef lock fill:#212121,stroke:#111,color:#ef5350

    INIT(( )) --> Safe

    Safe["Safe\nAll: OFF"]:::safe

    subgraph GND ["Ground Operations"]
        direction LR
        N2Load["N2Load\nG3 G5"]:::gnd
        LoxLoad["LoxLoad\nG3 L3"]:::gnd
        KeroLoad["KeroLoad\nG3 K3"]:::gnd
        LoxLoad -->|KeroLoad cmd| KeroLoad
    end

    subgraph SEQ ["Fire Sequence"]
        direction TB
        Armed["Armed\nG3 A2 L1 K1 L2 K2"]:::armed
        Ignition["Ignition\n+ IGN"]:::firing
        FireLox["FireLox\n+ L5"]:::firing
        FireBoth["FireBoth\n+ K5"]:::firing
        Armed -->|FIRE| Ignition
        Ignition -->|"bw_open, t <= 3s"| FireLox
        Ignition -->|"t > 3s timeout"| Armed
        FireLox -->|"t >= kero_delay"| FireBoth
    end

    Purge["Purge\nG3 L3 K3"]:::purge
    Manual[/"Manual\nop-ctrl"/]:::manual
    KeyLock(["KeyLock\nAll: OFF"]):::lock

    %% Ground ops entry / exit
    Safe -->|N2_LOAD| N2Load
    Safe -->|LOX_LOAD| LoxLoad
    Safe -->|KERO_LOAD| KeroLoad
    N2Load -->|STOP / ABORT| Safe
    LoxLoad -->|STOP / ABORT| Safe
    KeroLoad -->|STOP / ABORT| Safe

    %% Main sequence entry
    Safe -->|PRESSURIZE| Armed

    %% ABORT: freeze all outputs - do not vent (area may be unsafe to approach)
    Armed -->|ABORT| Safe
    Ignition -->|ABORT| Safe
    FireLox -->|ABORT| Safe
    FireBoth -->|ABORT| Safe

    %% DEPRESSURIZE: controlled vent when area is confirmed clear
    Safe -->|DEPRESSURIZE| Purge
    Armed -->|DEPRESSURIZE| Purge
    FireBoth -->|"t >= target_time"| Purge
    Purge -->|"t >= purge_time"| Safe

    %% Manual override
    Safe -->|FULL| Manual
    Armed -->|FULL| Manual
    Ignition -->|FULL| Manual
    FireLox -->|FULL| Manual
    FireBoth -->|FULL| Manual
    Manual -->|ORIGIN| Safe
    Manual -->|"PRESSURIZE + iso open, mains closed"| Armed

    %% KeyLock - global from all states (BUSS_STATUS=0 handled in firmware, not shown)
    Safe -->|key_removed| KeyLock
    N2Load -->|key_removed| KeyLock
    LoxLoad -->|key_removed| KeyLock
    KeroLoad -->|key_removed| KeyLock
    Armed -->|key_removed| KeyLock
    Ignition -->|key_removed| KeyLock
    FireLox -->|key_removed| KeyLock
    FireBoth -->|key_removed| KeyLock
    Purge -->|key_removed| KeyLock
    Manual -->|key_removed| KeyLock
    KeyLock -->|key_inserted| Safe
```

> **Global transitions (not drawn above for clarity)**
>
> - `BUSS_STATUS = 0` from **any** state → **Safe** immediately (G3 = 0 → all NC valves spring to closed).
> - `key_removed` from **any** non-`KeyLock` state → **KeyLock**.
>
> Both checks run before all other transition logic in every FSM tick.
>
> **ABORT vs DEPRESSURIZE**
>
> - `ABORT` from Armed, Ignition, FireLox, or FireBoth → **Safe** (all outputs zero, no venting).
>   The area around the vehicle may be unsafe to approach immediately after an abort;
>   locking the system into Safe lets the operator assess before deciding to vent.
> - `DEPRESSURIZE` → **Purge** (L3 + K3 open to vent tanks through ground lines, timed).
>   Used for a controlled, intentional depressurisation once the area is confirmed clear.

---

## Output Table

`1` = energised / valve open, `0` = de-energised / valve closed (normally-closed spring return).

| State | G3 | G5 | A2 | L1 | K1 | L2 | K2 | L3 | K3 | L5 | K5 | IGN |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| Safe | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| N2Load | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| LoxLoad | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 |
| KeroLoad | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| Armed | 1 | 0 | 1 | 1 | 1 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |
| Ignition | 1 | 0 | 1 | 1 | 1 | 1 | 1 | 0 | 0 | 0 | 0 | 1 |
| FireLox | 1 | 0 | 1 | 1 | 1 | 1 | 1 | 0 | 0 | 1 | 0 | 0 |
| FireBoth | 1 | 0 | 1 | 1 | 1 | 1 | 1 | 0 | 0 | 1 | 1 | 0 |
| Purge | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 1 | 0 | 0 | 0 |
| Manual | - | - | - | - | - | - | - | - | - | - | - | - |
| KeyLock | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |

---

## Purge Sequence
<!-- This is most certainly incorrect. I doubt we would ever purge LOX through lines dedicated to
N2, for example. -->
There is no dedicated purge valve. Purge is implemented as the following valve combination:

```text
G3=1  A2=0  L1=0  K1=0  L2=0  K2=0   <- close all pressurant supply and isolation
L3=1  K3=1                             <- open loading valves to vent tanks through ground lines
L5=0  K5=0                             <- main feed valves remain closed
```

Tank over-pressure is routed back through the ground LOX/Kero loading lines to the ground facility
where it is vented safely. This state is entered after a normal end-of-fire, an ABORT command from
any fire state, or a `CMD_DEPRESSURIZE` from Safe/Armed.

---

## Design Notes

### Merged States - `Pressurize` and `Armed`

The initial design contained separate `Pressurize` and `Armed` states with **identical Moore output
vectors** (G3=1, A2=1, L1=1, K1=1, L2=1, K2=1, all others 0). In a Moore FSM, two states with
identical outputs and overlapping transition rules serve no structural purpose and are merged into a
single `Armed` state. The pressurant circuit opens on entry to `Armed`; `CMD_FIRE` is accepted
immediately. If a confirmed-pressure interlock is required (e.g. "wait for tank pressure nominal"),
enforce it at the command-sender (ground software), not inside this FSM.

### IPS4140HQ Feedback

The IPS4140HQ is a smart high-side valve driver IC with per-channel fault reporting (overcurrent,
overtemperature, open-load detect). **The FSM does not consume these signals.** Fault data from the
IC is forwarded to telemetry/logging at the firmware layer but does not trigger any FSM transition.
This keeps the FSM deterministic, fully testable without hardware, and safe against spurious
fault-pin glitches.

### BUSS_STATUS

An optocoupler monitors bus switch status. The output pin is sampled each tick as a `bool`:

- **HIGH** (optocoupler conducting) = bus healthy, normal operation.
- **LOW** (optocoupler off) = bus power lost -> FSM transitions to `Safe` immediately from any state.

Since all propellant valves are normally-closed, de-energising G3 (which goes to 0 in `Safe`) is
sufficient to spring-close every valve without any further active command.

### Manual State

`Manual` is a pseudo-Moore state. Outputs are controlled by `Toggle(Channel)` commands rather
than being a pure function of the state label. The FSM stores a `manual_outputs` shadow register
seeded from the outputs of the departing state when `Manual` is entered. This is the only violation
of strict Moore semantics and is clearly marked in the source. The invariants enforced in unit and
fuzz tests intentionally exclude `Manual` from Moore-purity checks.

---

## Usage

```rust
use valve_fsm::{Channel, Command, Config, Input, State, ValveFsm};

let mut fsm = ValveFsm::new(Config {
    ignition_timeout_ms: 3_000,
    kero_delay_ms:         500,
    target_time_ms:      5_000,
    purge_time_ms:       4_000,
});

// Each firmware tick - caller provides the monotonic timestamp:
let outputs = fsm.update(Input {
    now_ms:          1_234,
    buss_status:     true,
    key_present:     true,
    break_wire_open: false,
    command:         Command::Pressurize,
});

// Map outputs to GPIO / IPS4140HQ enable lines:
// outputs.g3, outputs.l5, outputs.ign, ...
assert_eq!(fsm.state(), State::Armed);
```

---

## Fuzz Testing

```sh
cargo install cargo-fuzz
cd firmware/valve-fsm
cargo fuzz run fuzz_fsm
```

The fuzz target drives the FSM with arbitrary input sequences and asserts the following invariants
after every tick:

1. `Safe` and `KeyLock` always produce all-zero outputs.
2. `IGN` is only ever 1 when `state == Ignition` (non-Manual states).
3. `L5` is only ever 1 in `FireLox` or `FireBoth` (non-Manual states).
4. `K5` is only ever 1 in `FireBoth` (non-Manual states).
5. `G3` is 0 if and only if `state ∈ {Safe, KeyLock}` (non-Manual states).
6. When `buss_status = false`, `state == Safe` and all outputs are zero.
7. When `state == Purge`, `l3 == true`, `k3 == true`, `l5 == false`, `k5 == false`.
