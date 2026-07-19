# ALI2Proposal

APRL ALI-2 instrumentation and control monorepo

## Design
The exigence of this endeavour is twofold:
1. To test the analog frontend designs of our proposed boards for DPF
2. To replace the confusing and elaborate ALI electronics with something that is far better documented and easier to use

The ALI itself can continue to be used for years to come and this reworking of the electronics will not impact it at all. In fact, while some of the electronics designs on the ALI are used for this one, this is going to be its own separate electrical box altogether. The ALI has the following additional limitations, too:
1. Limited I/O
2. Bonded grounds between +24/12/5V power supplies
3. Unknown board-level design decisions/trade-offs made in off-the-shelf components leading to strange artifacts in various measurements
4. Is generally really difficult to understand
5. Mixes bodge-wired custom electronics, off-the-shelf parts, and protoboards
6. Generally has fairly poor mounting
7. Makes use of fairly terrible connectors which are partially damaged and/or have shields which are not properly tied to case GND
8. Is completely full, thus making it impossible to add more electronics
9. Has no methods of cooling, sans the empty hold in the side of the box which completely negate the weather rating of the box itself
10. Uses heterogenous embedded computing ecosystems, requiring cross-domain knowledge of embassy, STM32Cube, and Arduino while doing every single one of them somewhat wrong in one way or another
11. Lacks feedback in many places (error logging namely)
12. Is generally just really hard to work with


Therefore, we propose this repository. Each of the modules serve a specific task, and are hooked to a common ethernet-based network which is far more performant than the original layout while simultaneously being easier to understand and expand. If you want more I/O, you can just simply add another board within a few minutes. Likewise, by opting for cutouts in the enclosure over dedicated port holes, it is also far easier to revise significant parts of the design. 

#### Power
This system is +5V and +24V only, with +3.3V regulated on each board.

### CANBUS vs Ethernet
On the ground station, we are planning to use Ethernet instead of CANBUS. While this means our session protocol will not be tested in a real-world hotfire scenario, it does mean we can fully exploit each of the features offered by ethernet:
- Higher bandwidth (upwards of ~50x) means we don't have to throttle anything including error logging
- The potential for PTP could eventually mean timestamped samples directly from data acquisition (DAQ) boards
- Natural isolation means we don't need any special tricks to get the MAX31856 working with our grounded thermocouples
- Is just generally far more pleasant to work with
- Does not limit future design decisions should we decide to reuse anything

Each of the modules will have a CAN transceiver anyway available for testing.

### Board Statuses
#### Built
<!-- oh no -->

#### Pending (Awaiting Review, etc.)
`chickenstick-locator-1A`
`flight-computer-gps-1A`
`injector-accelerometer-1A`
`ground-station-valve-driver-1A`
`ground-station-pressure-transducers-1B`
`ground-station-loadcells-1A`
`ground-station-io-frontend-1A`
`flight-level-sensor-1A`
`ground-station-thermocouples-2A`

#### Under Development
`flight-BMS-1A`
`flight-accelerometer-1A`

#### On ALI
`ground-station-thermocouples-1A` - Currently hot glued

#### Will Not Be Manufactured
`ground-station-thermocouples-1B` - Not cost effective/superseded by `ground-station-thermocouples-2A`
`ground-station-pressure-transducers-1A` - 4 PT design for testing was unsuitable. Superseded by `ground-station-pressure-transducers-1B`

## Repository layout

```
crates/                                     Rust workspace (no_std drivers + firmware stubs)
  valve-fsm/                                  Moore FSM for the valve driver
  valve-driver/                               VD firmware binary
  thermocouple/                               TC firmware binary
  load-cell/                                  LC firmware binary
  pressure/                                   PT firmware binary
  max31856/                                   MAX31856 SPI driver library
  ads131a04/                                  ADS131A04 SPI driver library
  ads124s08/                                  ADS124S08 SPI driver library

ground-station-valve-driver-1A/             IPS4140HQ valve driver board
ground-station-thermocouples-1A/            Legacy TC board (the hot glued one)
ground-station-thermocouples-2A/            TC board
ground-station-loadcells-1A/               Load cell DAQ
ground-station-pressure-transducers-1B/    Pressure transducer DAQ
flight-computer-gps-1A/                    FC GPS add-on board
chickenstick-locator-1A/                   Early LoRa locator prototype
injector-accelerometer-1A/                 Accelerometer / vibration board (incomplete)

documents/                                 Datasheets and application notes
```

## Quick start

```sh
# Rust checks and tests
make check
make test

# KiBot gerber/BOM output for one board
make kibot-valve-driver

# Run all KiBot jobs
make kibot-all

# Generate rustdocs with mermaid diagram rendering
make doc

# Fuzz test the valve FSM
make fuzz

# Generate CHANGELOG.md (requires: cargo install git-cliff)
make changelog
```

## Firmware / driver crates

All crates are `#![no_std]` and use `embedded-hal` 1.0 (`SpiDevice` trait).
Binary crates target the STM32H563RIV6 (Cortex-M33, 250 MHz) and are stubs
pending HAL bringup.

| Crate | Type | Purpose |
|---|---|---|
| `valve-fsm` | library | Moore FSM - valve sequencing and safety interlocks |
| `max31856` | library | MAX31856 thermocouple-to-digital converter driver |
| `ads131a04` | library | ADS131A04 4-ch simultaneous ADC driver |
| `ads124s08` | library | ADS124S08 12-ch precision ADC driver |
| `valve-driver` | binary | Valve driver firmware |
| `thermocouple` | binary | Thermocouple DAQ firmware |
| `load-cell` | binary | Load cell DAQ firmware |
| `pressure` | binary | Pressure transducer DAQ firmware |

## Changelog

Generated with [git-cliff](https://git-cliff.org/) from conventional commits.

```sh
cargo install git-cliff
make changelog
```

## TODO
- Update .ioc files for several projects
- Import other boards
- Clean up per-project layouts
- Standardize KiCad layouts
- Import APRLPrints to repo
- Generally clean things up
- CAD models for the actual enclosure
- Calculations (especially regarding caps)
- Documentation for standard components
- Documentation in general for each part
- Fixing the Moore FSM (is way too complex atm) for the valve drivers
- Import prototype sources

## What's not in this repo
- Old code (incl thermocouple 1A's CubeMX and Embassy variants)
- Prototypes (pending ordering)
- ALI ADC hardware (pending import)

## AI Usage
You may use AI to research. Do *NOT* place AI generated anything in this repo. We evaluated it (as seen previously in this repo) and wasted hours troubleshooting things nobody fully understood because a person did not create it. It still needs about 5-10 years to bake before it can do actual electrical engineering. 

That being said, feel free to use it to automate really crappy, redundant tasks, such as making register maps in firmware and making pin maps to rapidly create symbols in KiCad 10+.