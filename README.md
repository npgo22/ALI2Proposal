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
#### On ALI
`ground-station-thermocouples-1A` - Currently hot glued. Frozen, see its `ARCHIVED` file.

#### Removed from the tree
Every board that was never fabbed has been deleted. None of them were good
enough to keep iterating on and they were all carrying duplicated copies of the
footprint library. They are still in git; pull one back with:

```sh
git checkout 4d6d08a -- <board-dir>
```

Deleted: `chickenstick-locator-1A`, `flight-computer-gps-1A`,
`injector-accelerometer-1A`, `ground-station-valve-driver-1A`,
`ground-station-pressure-transducers-1A`, `ground-station-pressure-transducers-1B`,
`ground-station-loadcells-1A`, `ground-station-thermocouples-1B`,
`ground-station-thermocouples-2A`

#### Still wanted
`ground-station-thermocouples-2A`, `ground-station-pressure-transducers-1B`,
`ground-station-loadcells-1A`, `ground-station-valve-driver-1A`,
`ground-station-io-frontend-1A`, `flight-level-sensor-1A`, `flight-BMS-1A`,
`flight-accelerometer-1A` - to be redone on top of `library/`.

## Repository layout

```
library/                                   Shared KiCad footprints and symbols (APRLPrints subtree)
ground-station-thermocouples-1A/           Legacy TC board (the hot glued one), frozen
doc/                                       Component choice rationale
kibot.yaml                                 Shared KiBot config, used by every board
```

## Quick start

```sh
# Regenerate the courtyard-free footprint mirrors after editing the library
python3 library/strip.py

# KiBot outputs for a board (run from the board directory)
cd <board-dir> && kibot -c ../kibot.yaml -e <board>.kicad_sch -b <board>.kicad_pcb

# Generate CHANGELOG.md (requires: cargo install git-cliff)
git cliff -o CHANGELOG.md
```

## CI

| Workflow | Runs on | What it does |
|---|---|---|
| `hardware` | any `.kicad_*` change | Finds every board on disk and runs KiBot (ERC, DRC, gerbers, BOM, iBOM, boardview). Skips directories holding an `ARCHIVED` file, so a new board is picked up with no workflow edit. |
| `library` | `library/**` | Regenerates the `-noct` mirrors with `strip.py` and commits them on push / fails a PR if they are stale. Also checks that every referenced 3D model exists and that library names follow `APRL_<class>.pretty`. |

## Next
1. Board template: an `fp-lib-table`/`sym-lib-table`/`.kicad_dru` pair pointing at
   `library/`, so a new board starts JLC-compliant instead of copying the last one.
2. Redo `ground-station-thermocouples-2A` on that template - it was the closest to done.
3. Then PT-1B, LC-1A, VD-1A, in that order.
4. Firmware: `crates/` was deleted as AI slop. Needs a hand-written driver set, not a port.
5. `doc/README.md`'s Design Documents table links to files that now live in
   [ALI2ProposalDocs](https://github.com/npgo22/ALI2ProposalDocs). Fix or drop it.
6. Renovate PR #1 is still open.

## What's not in this repo
- Firmware (removed, see above)
- Datasheets and design documents (moved to ALI2ProposalDocs)
- Every unmanufactured board (removed, see Board Statuses)
- Prototypes (pending ordering)
- ALI ADC hardware (pending import)

## AI Usage
You may use AI to research. Do *NOT* place AI generated anything in this repo. We evaluated it (as seen previously in this repo) and wasted hours troubleshooting things nobody fully understood because a person did not create it. It still needs about 5-10 years to bake before it can do actual electrical engineering. 

That being said, feel free to use it to automate really crappy, redundant tasks, such as making register maps in firmware and making pin maps to rapidly create symbols in KiCad 10+.