# Extra Documentation
Each of the projects will have project-specific notes, but we wanted a place to store the datasheets we referenced, so we put them here and store them via git lfs. Additionally, we will document why we use specific chips here, too.

## STM32G431
The G431 is just a nice cheap microcontroller which is somewhat modern. It's the favorite of several members in the club and people adjacent to the club, which is why we chose it to power our actual flight hardware. It also supports CAN-FD, which is critical for our use case.

## STM32H563
The H5 is the absolute cheapest microcontroller offered by STM (at the time of writing) that supports Ethernet and CAN-FD. This is the only reason it was picked. That being said, it comes with several other niceties that we take full advantage of:
- 3 PLLs is extraordinarily nice to have and enables a great deal of flexibility when it comes to clock configuration compared to the G4
- The native ethernet MAC allows for future use of PTP if needed, such that we can get timestamped measurements without needing an RTC down to sub-millisecond jitter

The main tradeoff compared to the G4 is I/O complexity, and poor STM32Cube support (which we luckily aren't using now). 

### Additional Notes
The getting started AN mentions preferring a 4.7uF cap for both VCAP pins, however, we didn't notice any problems with 2x 2.2uF caps. 

## MAX31856
The reason we went with this over a more complex chip with more outputs (AD offers a few) is cost. The reason why we didn't go with raw amps was because of integration times, and because rolling our own would cost more in the long-run anyway. That being said, this chip has several limitations:
- Due to being unisolated, we have to add galvanic isolation to a whole module to prevent ground looping
- The sample rate is quite limited at ~10 Hz, which we should theoretically be able to push further especially with grounded thermocouples

## TCAN1462V
We have a lot of these already, and for the most part, this CAN-FD transceiver appears to be the same as a TCAN1472-Q1 but based on the older withdrawn CiA specification for SiC (signal-improvement-capable)