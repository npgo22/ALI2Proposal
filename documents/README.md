# Extra Documentation
Each of the projects will have project-specific notes, but we wanted a place to store the datasheets we referenced, so we put them here and store them via git lfs. Additionally, we will document why we use specific chips here, too.

## STM32G431
The G431 is just a nice cheap microcontroller which is somewhat modern. It's the favorite of several members in the club and people adjacent to the club, which is why we chose it to power our actual flight hardware. It also supports CAN-FD, which is critical for our use case.

## STM32H563
The H5 is the absolute cheapest microcontroller offered by STM (at the time of writing) that supports Ethernet and CAN-FD. This is the only reason it was picked. That being said, it comes with several other niceties that we take full advantage of:
- 3 PLLs is extraordinarily nice to have and enables a great deal of flexibility when it comes to clock configuration compared to the G4
- The native ethernet MAC allows for future use of PTP if needed, such that we can get timestamped measurements without needing an RTC down to sub-millisecond jitter.

The main tradeoff compared to the G4 is I/O complexity, and poor STM32Cube support (which we luckily aren't using now). 

### Additional Notes
The getting started AN mentions preferring a 4.7uF cap for both VCAP pins, however, we didn't notice any problems with 2x 2.2uF caps. 