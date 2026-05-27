# ALI2Proposal — top-level build and check targets
#
# Requires: cargo, kibot, git-cliff (cargo install git-cliff)

CARGO = cd crates && cargo
KIBOT = kibot

# ---------------------------------------------------------------------------
# Rust / firmware
# ---------------------------------------------------------------------------

.PHONY: check test build doc fuzz clean

check:
	$(CARGO) check --all

test:
	$(CARGO) test --all

build:
	$(CARGO) build --all

doc:
	$(CARGO) doc --no-deps --open

fuzz:
	cd crates/valve-fsm && cargo fuzz run fuzz_fsm

clippy:
	$(CARGO) clippy --all -- -D warnings

clean:
	$(CARGO) clean

# ---------------------------------------------------------------------------
# Hardware — KiBot outputs
# ---------------------------------------------------------------------------

.PHONY: kibot-all kibot-valve-driver kibot-thermocouple \
        kibot-load-cell kibot-pressure kibot-gps

kibot-all: kibot-valve-driver kibot-thermocouple kibot-load-cell kibot-pressure kibot-gps

kibot-valve-driver:
	$(KIBOT) -c valve-driver-v1/valve-driver.kibot.yaml \
	          -e valve-driver-v1/valve-driver.kicad_sch \
	          -b valve-driver-v1/valve-driver.kicad_pcb

kibot-thermocouple:
	$(KIBOT) -c ground-station-thermocouples-v2/thermocouple.kibot.yaml \
	          -e ground-station-thermocouples-v2/thermocouple.kicad_sch \
	          -b ground-station-thermocouples-v2/thermocouple.kicad_pcb

kibot-load-cell:
	$(KIBOT) -c ground-station-loadcells-v1/load-cell.kibot.yaml \
	          -e ground-station-loadcells-v1/load-cell.kicad_sch \
	          -b ground-station-loadcells-v1/load-cell.kicad_pcb

kibot-pressure:
	$(KIBOT) -c ground-station-pressure-transducers-v1/pressure.kibot.yaml \
	          -e ground-station-pressure-transducers-v1/pressure.kicad_sch \
	          -b ground-station-pressure-transducers-v1/pressure.kicad_pcb

kibot-gps:
	$(KIBOT) -c flight-computer-gps-v1/flight-computer-gps-v1.kibot.yaml \
	          -e flight-computer-gps-v1/flight-computer-gps-v1.kicad_sch \
	          -b flight-computer-gps-v1/flight-computer-gps-v1.kicad_pcb

# ---------------------------------------------------------------------------
# Subtree pull — update boards imported from external repos
# ---------------------------------------------------------------------------

.PHONY: pull-chickensticks pull-thermoboard

pull-chickensticks:
	git subtree pull --prefix=chickenstick-locator-v1 chickensticks-src main --squash

pull-thermoboard:
	git subtree pull --prefix=ground-station-thermocouples-v1 thermoboard-src main --squash

# ---------------------------------------------------------------------------
# Changelog
# ---------------------------------------------------------------------------

.PHONY: changelog

changelog:
	git cliff -o CHANGELOG.md
	@echo "CHANGELOG.md updated"
