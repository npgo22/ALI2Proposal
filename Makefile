# ALI2Proposal - top-level build and check targets
#
# Requires: cargo (stable + nightly), kibot, git-cliff (cargo install git-cliff)

CARGO = cd crates && cargo
KIBOT = kibot
# Shared KiBot config; boards are always run from their own directory so that
# output paths (Schematic/, JLCPCB/, etc.) land inside the board folder.
KIBOT_CFG = ../kibot.yaml

# Absolute path to the mermaid loader so rustdoc can find it regardless of cwd.
MERMAID_HTML = $(abspath crates/mermaid-init.html)

# ---------------------------------------------------------------------------
# Rust / firmware
# ---------------------------------------------------------------------------

.PHONY: check test build doc fuzz clippy clean

check:
	$(CARGO) check --all --target thumbv8m.main-none-eabihf

test:
	cd crates && cargo test --target x86_64-unknown-linux-gnu \
	    -p ads131a04 -p ads124s08 -p max31856 -p valve-fsm

build:
	$(CARGO) build --all --target thumbv8m.main-none-eabihf

doc:
	RUSTDOCFLAGS="--html-in-header $(MERMAID_HTML)" \
	    $(CARGO) doc --no-deps --open

fuzz:
	cd crates/valve-fsm && cargo +nightly fuzz run fuzz_fsm

clippy:
	$(CARGO) clippy --all --target thumbv8m.main-none-eabihf -- -D warnings

clean:
	$(CARGO) clean

# ---------------------------------------------------------------------------
# Hardware - KiBot outputs (uses shared kibot.yaml at repo root)
# ---------------------------------------------------------------------------

.PHONY: kibot-all kibot-valve-driver kibot-thermocouple \
        kibot-load-cell kibot-pressure kibot-gps

kibot-all: kibot-valve-driver kibot-thermocouple kibot-load-cell kibot-pressure kibot-gps

kibot-valve-driver:
	cd ground-station-valve-driver-1A && $(KIBOT) -c $(KIBOT_CFG) \
	    -e valve-driver.kicad_sch -b valve-driver.kicad_pcb

kibot-thermocouple:
	cd ground-station-thermocouples-2A && $(KIBOT) -c $(KIBOT_CFG) \
	    -e thermocouple.kicad_sch -b thermocouple.kicad_pcb

kibot-load-cell:
	cd ground-station-loadcells-1A && $(KIBOT) -c $(KIBOT_CFG) \
	    -e load-cell.kicad_sch -b load-cell.kicad_pcb

kibot-pressure:
	cd ground-station-pressure-transducers-1B && $(KIBOT) -c $(KIBOT_CFG) \
	    -e pressure.kicad_sch -b pressure.kicad_pcb

kibot-gps:
	cd flight-computer-gps-1A && $(KIBOT) -c $(KIBOT_CFG) \
	    -e flight-computer-gps-1A.kicad_sch -b flight-computer-gps-1A.kicad_pcb

# Subtree boards keep their own configs (external repos).
.PHONY: kibot-chickensticks kibot-thermoboard-1A

kibot-chickensticks:
	cd chickenstick-locator-v1 && $(KIBOT) -c chickensticks.kibot.yaml \
	    -e chickensticks.kicad_sch -b chickensticks.kicad_pcb

kibot-thermoboard-1A:
	cd ground-station-thermocouples-1A && $(KIBOT) -c ThermoBoard.kibot.yaml \
	    -e ThermoBoard.kicad_sch -b ThermoBoard.kicad_pcb

# ---------------------------------------------------------------------------
# Subtree pull - update boards imported from external repos
# ---------------------------------------------------------------------------

.PHONY: pull-chickensticks pull-thermoboard

pull-chickensticks:
	git subtree pull --prefix=chickenstick-locator-v1 chickensticks-src main --squash

pull-thermoboard:
	git subtree pull --prefix=ground-station-thermocouples-1A thermoboard-src main --squash

# ---------------------------------------------------------------------------
# Changelog
# ---------------------------------------------------------------------------

.PHONY: changelog

changelog:
	git cliff -o CHANGELOG.md
	@echo "CHANGELOG.md updated"
