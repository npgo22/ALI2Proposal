# Extra Documentation
Each of the projects will have project-specific notes, but we wanted a place to store the datasheets we referenced, so we put them here and store them via git lfs. Additionally, we will document why we use specific chips here, too.

## Design Documents

| Document | Description |
|----------|-------------|
| [stm32cube-and-embassy-v2.md](stm32cube-and-embassy-v2.md) | Updated toolchain comparison: STM32Cube vs Embassy vs RTIC 2 + Embassy. Corrects the v1 performance claims (the cited benchmark pre-dates RTIC 2), adds RTIC 2's resource model and PTP advantages, and documents PTP limitations on STM32H5 with pure Embassy. |
| [stm32cube-and-embassy-v1.md](stm32cube-and-embassy-v1.md) | Original comparison doc — kept for reference. |
| [rtic-embassy-architecture.md](rtic-embassy-architecture.md) | Architecture plan for migrating from pure Embassy to RTIC 2 + Embassy. Covers priority structure, resource model, PTP timestamp capture pattern, migration phases, and open questions. Status: **design / not yet implemented**. |
| [networking-ptp-and-batching.md](networking-ptp-and-batching.md) | How to run a PTP grandmaster alongside OpenC3 (`ptp4l` + `phc2sys`); packet batching strategy for high-rate ADC data to avoid OpenC3 decommutation bottlenecks. |

## STM32G431
The G431 is just a nice cheap microcontroller which is somewhat modern. It's the favorite of several members in the club and people adjacent to the club, which is why we chose it to power our actual flight hardware. It also supports CAN-FD, which is critical for our use case.

## STM32H563
The H5 is the absolute cheapest microcontroller offered by STM (at the time of writing) that supports Ethernet and CAN-FD. This is the only reason it was picked. That being said, it comes with several other niceties that we take full advantage of:
- 3 PLLs is extraordinarily nice to have and enables a great deal of flexibility when it comes to clock configuration compared to the G4
- The native ethernet MAC allows for futrue use of PTP if needed, such that we can get timestamped measurements without needing an RTC down to sub-millisecond jitter
- Increased compute resources for on-chip testing of drivers, ensuring the logical functionality of our drivers for when it comes time to push them to the G4

The main tradeoff compared to the G4 is I/O complexity, and poor STM32Cube support (which we luckily aren't using now). 

### Additional Notes
The getting started AN mentions preferring a 4.7uF cap for both VCAP pins, however, we didn't notice any problems with 2x 2.2uF caps. 

## TCAN1462V
We have a lot of these already, and for the most part, this CAN-FD transceiver appears to be the same as a TCAN1472-Q1 but based on the older withdrawn CiA specification for SiC (signal-improvement-capable) instead opting for compliance with the newer IEC one. It supports +3.3V I/O for interfacing with our electronics, has a standby for when we don't use this on the ground station, and still uses normal +5V for communication.

## LAN8742A
The main reason for going with this one is because it was originally used on the STM32H563 Nucleo board, from which we were originally trying to base the thermocouple-v1 board on. This later proved to be a terrible idea for various reasons, however, the chip still stuck as it is completely suitable for our purposes.

## MAX31856
The reason we went with this over a more complex chip with more outputs (AD offers a few) is cost. The reason why we didn't go with raw amps was because of integration times, and because rolling our own would cost more in the long-run anyway. That being said, this chip has several limitations:
- Due to being unisolated, we have to add galvanic isolation to a whole module to prevent ground looping
- The sample rate is quite limited at ~10 Hz, which we should theoretically be able to push further especially with grounded thermocouples

## ADS124S08
This is the ADC used on the load cells. It uses a delta-sigma 24-bit muxed design which supports up to 6 differenial inputs. We chose it because while it lacks AC excitation (where the polarity of a differential measurement is switched between each sample as to cancel out parasitics) the higher available PGA gain enables for much finer resolution. It also supports ratiometric measurements on the 5V reference rail which is critical for our use case. 

## ADS131A04
This is the ADC used on the pressure transducers. It is a simultaneously sampling ~20 ENOB ADC which works great for our use case. It is fairly overkill and does not feature an internal PGA, although we only need unity gain for our PTs.

## IPS4140HQ
This is the chip used in the valve drivers. It supports around half an amp continuously per channel (which cannot be placed in parallel unfortunately) and has active clamping. We used it primarily for its smaller footprint compared to a full h-bridge + driver arrangement, although we are conceding some granularity when it comes to setting up protection as a result, and severely limiting our potential current output which does not matter as we spec our own solenoids anyway.