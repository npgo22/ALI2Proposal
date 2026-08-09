# Commonly used footprints
*NOTE: This project was originally for use in APRL*

This repo contains a set of common libraries to use with KiCAD for clubs such as APRL (Aggie Propulsion & Rocketry Lab). It contains common footprints **ONLY**. It is up to the designer to map the footprint numbers to their schematic symbols. Be sure to check datasheets!

*Vendored into ALI2Proposal as a git subtree from https://github.com/npgo22/APRLPrints.
Split into per-class libraries here, so it no longer merges cleanly with upstream.*

## Layout
```
APRL_Passive.pretty     R, C, L, ferrite, polymer cap, polyfuse
APRL_Diode.pretty       LEDs and SOD-323
APRL_Crystal.pretty     4-pad crystals
APRL_Package.pretty     bare IC packages (QFN)
APRL_Misc.pretty        button, connector outline, loose pads, logo
APRL_*-noct.pretty      generated, no courtyards - see below
APRL_Symbols.kicad_sym  schematic symbols
3dmodels/               .step models referenced by the footprints
```

## Usage
Boards live one directory up from here, so add the libraries to a board's
`fp-lib-table` with:
```
${KIPRJMOD}/../library/APRL_Passive.pretty
```
That is also the prefix the footprints use for their 3D models
(`${KIPRJMOD}/../library/3dmodels/...`), so a board anywhere else in the tree
gets no 3D render until those paths are adjusted.

## Obtaining 3D Models
To get 3D models, you can use: 
```bash
JLC2KiCadLib -dir external --no_symbol C<Part number>
```
Just be sure to not include anything other than .step files in this repo. We wouldn't want people to accidentally use LCSC/JLCPCB's/Ultralibrarian's actual footprints, as they are terrible.

## Requirements:
Everything **MUST** be in accordance with JLCPCB standards. Most importantly, this means keeping a silkscreen distance of 0.2mm away from the pads. This is why this library exists: this constraint is completely violated with stock KiCAD footprints. The actual requirement is 0.15mm, but we have observed far worse on some of our PCBs. For reference, KiCAD uses 0.1mm on their 0402 for their alignment markers, which are outright removed in the symbols used in this repo.

Polarized components should be identified with a set of lines. For multi-pin packages, an arrow indicator does fine. If it works, a few lines might also do. Whatever looks best is the convention here, and is left to the discretion of the engineer.

Courtyards should be defined. The ones for Worthington are defined as their outliers / 2, such that you can place components right up against each other to be compliant. This is becuase versions without courtyards are automatically generated, and its easier to remove data than to add it.


## Footprint list:

| Name    | L.P. Creator  | Description                                                   |
|---------|----------|---------------------------------------------------------------|
| 3225-4P(-L) | Akoustis | A common footprint for 4 pad crystal oscillators. Very compact. |
| ARPL_Logo | Daniel & Co. | The APRL logo. Slightly cleaned up and aligned as to not trigger DRC. |
| {R,C,L,LED}_0402 |Worthington | "The perfect 0402" + 0.2mm courtyard |
| {R,C,L,LED}_0603 |Worthington | "The perfect 0603" + 0.2mm courtyard |
| {R,C,L}_0805 |Worthington | "The perfect 0805"  + 0.2mm courtyard |
| SOD323 | Nolan | An SOD-323 footprint which uses larger pads. |
| SKRPANE010 | Nolan | Tim's favorite button |
| LSMGA160808T601RG | Nolan | Tim's favorite ferrite |
| Fuse_0805_2012Metric | Nolan | Littelfuse 0805L Polyfuse |
| Yageo_Polymer_MS | Nolan | Yageo MS series polymer cap |
| QFN-{20,32}_EP | Nolan | Bare QFN packages with exposed pad |
| S02-25200300-Outline | Nolan | Connector body outline |
| Loose_Pads | Nolan | Bare pads for bodges and test points |

## Courtyard stripping
`strip.py` regenerates every `APRL_<class>-noct.pretty` from its
`APRL_<class>.pretty` source. Run it after touching any footprint:
```bash
python3 strip.py
```
The `library` GitHub action runs it and fails if the committed mirrors differ,
so never hand-edit a `-noct` directory - it will be overwritten.

NOTE: If reference designators are stripped from the footprint, KiCAD will simply re-add them. As such, that functionality is currently commented out of the script.

## Other notes:
For the sake of our designs, and as a matter of opinion, reference designators should likely be removed. Because we use iBom and other tooling, we have far more convenient ways of searching up silkscreens. Wasting time to place designators (which will ultimately lead to worse design decisions as a result of changing via placement) is just not worth it.

Worthington does not have a defined spacing to use for courtyards on their recommended 0805 components.
