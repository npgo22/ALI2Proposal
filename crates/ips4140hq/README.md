# ips4140hq

Driver for the STMicroelectronics [IPS4140HQ] quad intelligent high-side switch.

[IPS4140HQ]: https://www.st.com/resource/en/datasheet/ips4140hq.pdf

## Interface

The IPS4140HQ is controlled entirely through GPIO:

| Pin | Direction | Description |
|-----|-----------|-------------|
| `IN[0:3]`   | MCU output | `HIGH` = switch ON, `LOW` = switch OFF |
| `STAT[0:3]` | MCU input  | Active-low open-drain fault output; `LOW` = fault |

A fault condition (overcurrent, overtemperature, open-load, or under-voltage) pulls STAT
low. The fault is self-clearing once the condition resolves.

## Quick start

```rust,ignore
use ips4140hq::{Channel, Ips4140hq};

// Construct from four (IN, STAT) pin pairs ordered Ch0..Ch3.
let mut sw = Ips4140hq::new([(in0, st0), (in1, st1), (in2, st2), (in3, st3)]);
sw.set(Channel::Ch0, true).unwrap();          // turn channel 0 on
let fault = sw.fault(Channel::Ch0).unwrap();  // true if fault present
```

## Board topology - valve-driver-1A

Three IPS4140HQ chips give 12 independently-controlled high-side output channels.

`DRV X-Y` labels a net: **X** = chip number, **Y** = channel number (both 1-indexed,
matching the silkscreen on the valve-driver-1A board). Each DRV label maps to a
[`valve_fsm`] channel designator and a pair of STM32H563RIVx GPIO pins:

| DRV | Chip | [`Channel`] | Valve FSM | Description             | IN pin | STAT pin |
|-----|------|-------------|-----------|-------------------------|--------|----------|
| DRV 1-1 | 1 | `Ch0` | `G3`  | Ground Actuation master | PC14   | PB10     |
| DRV 1-2 | 1 | `Ch1` | `G5`  | Ground N2 Fill          | PC13   | PB2      |
| DRV 1-3 | 1 | `Ch2` | `A2`  | N2 Distribution         | PB8    | PB1      |
| DRV 1-4 | 1 | `Ch3` | `L1`  | LOX Reg Dome            | PB7    | PB0      |
| DRV 2-1 | 2 | `Ch0` | `K1`  | Kero Reg Dome           | PC12   | PA3      |
| DRV 2-2 | 2 | `Ch1` | `L2`  | LOX Isolation           | PC11   | PC3      |
| DRV 2-3 | 2 | `Ch2` | `K2`  | Kero Isolation          | PC10   | PC2      |
| DRV 2-4 | 2 | `Ch3` | `L3`  | LOX Pressurant / Purge  | PA15   | PC0      |
| DRV 3-1 | 3 | `Ch0` | `K3`  | Kero Pressurant / Purge | PB6    | PB14     |
| DRV 3-2 | 3 | `Ch1` | `L5`  | LOX Main Feed           | PB5    | PA6      |
| DRV 3-3 | 3 | `Ch2` | `K5`  | Kero Main Feed          | PB4    | PA5      |
| DRV 3-4 | 3 | `Ch3` | `IGN` | Igniter relay           | PB3    | PA4      |

Pin numbers are for the STM32H563RIVx (68-pin VFQFPN).

### Firmware instantiation

In `valve-driver/src/main.rs` the three chips are addressed as named fields on
`ValvePins`, indexed by valve designator. The `DRV X-Y` → `Ch(Y-1)` translation is:

```text
chip1 = Ips4140hq::new([(g3_in, g3_stat), (g5_in, g5_stat), (a2_in, a2_stat), (l1_in, l1_stat)])
chip2 = Ips4140hq::new([(k1_in, k1_stat), (l2_in, l2_stat), (k2_in, k2_stat), (l3_in, l3_stat)])
chip3 = Ips4140hq::new([(k3_in, k3_stat), (l5_in, l5_stat), (k5_in, k5_stat), (ign_in, ign_stat)])
```

[`valve_fsm`]: https://docs.rs/valve-fsm
[`Channel`]: crate::Channel
