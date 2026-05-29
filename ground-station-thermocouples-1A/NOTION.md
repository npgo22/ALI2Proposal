# TC DAQ Upgrade

Created by: Daniel Fan
Created time: October 6, 2025 12:17 AM
Editors: Nolan Poe
Last edited time: November 9, 2025 3:17 PM
Team: Electrical

# Initial Design Brainstorming

## Requirements

- 4x K-type thermocouple interface
    - Must have per channel cold junction compensation
    - Miniature K-type connectors
    
    - Measurement range -200c to +1500c
    - Cold junction compensation up to 60c ambient
- 20 Hz minimum sample rate(per channel)
    - Channel synchronization: within 1 sample period
- Ethernet data interface
    - Supports sending UDP packets of raw data
- Powered by either 12 V or 5 V DC
    - Must protect rail from device failure, fusing or otherwise
        - Critical rails
- Operating temp. ambient: 5 C to 60 C
- Must be enclosable in a splash-resistant case

## Nice to haves

- Components that not hard to write drivers for/already existing drivers in rust if we want to switch
- TC fault detection
    - Open circuit + out of range
- Separate board temp. sensor for diagnostics

## Initial Design Ideas

- MAX31856
    - pretty set on this, not many better alternatives
- MCU Options
    - STM32F4
        - Original F-series have built in ethernet MAC(G-series do not)
        - Simpler minimum design
        - Older
        - Supported with ethernet driver in stm32rs
    - STM32H563/73
        - Lowest modern STM32 that has ethernet MAC
        - More complex design and bringup
        - Newer
        - stm32-rs support not done for it tho so if we ever wanna use rust its cringe
        - STM32H563RIT6 (64pin) or STM32H563VIT6 (100pin) are standard parts we have
    - STM32G4(31)
        - No ethernet mac
            - Would use external ethernet MAC/TCP-IP stack thing like Wiznet W5500 type
        - Easy to use, cause its more modern
        - not sure about rust support for it
- Add one or two TMP275 maybe for fun and for diagnostics
- Add a can transceiver just in case for future use
    - CAN-FD if the chosen MCU supports it
- K-type miniature PCB mount: Omega PCC-SMP-K

## Manufacturing Constraints

- PCB size maximum 100x100mm
- 2 layer, 4 layer possible
- BOM cost <~$100, negotiable

# In Design Notes

## Initial Schematic Review

Review date: 2025-10-07

Reviewer: Daniel Fan

### Sheet: Microcontroller

- $V_{CAP1,2}$ should be tied together
- Why resistors on debug lines
- Add polyfuse between VBUS and the USB VBUS to protect host
- Plus technically we should OR to prevent USB backpower
    - But this is for dev, so adding a jumper to disconnect the USB VBUS is lowkey fine
- Nice to add reverse polarity protection, but lowkey a 1n4148 would probably not survive used like this, its fine to not have, or if keeping use pmos
- F100 should go before pi filter, should go at input
    - Fusing for USB source should be separate, consider previous
- What is the rational for $f_c = 2.25( MHz$, on the main pi filter is that not sorta high and won't do much for switching ripple? (actually I am just wondering not like a criticism, like if there's a legit rationale that's fine)
    - Same question about the 3.3VA filter
- Add some bulk capacitance before/after regs per rail

### Sheet: CAN

- Connect the STB pin to MCU, we do use it
- Split termination and filtering is lowkey unnecessary but very nice
    - However termination needs to be able to be disabled via jumper or otherwise in case this is not end node on our dev setup
- Remove the 5V on the CAN header, we don't want to encourage people to power across bus in case they are not familiar with stuff, and many of our other connectors that contain CAN signals also contain higher voltages

### General

- Add 3 IO controlled status LEDs for general use
- Add power LED for the 5v rail as well
- 

# Design Documentation

## **Pinout:**

| Pin | Purpose | Notes |
| --- | --- | --- |
| PA10 | NFAULT1 | When LOW, the MAX 31856 has faulted (Cable, thermocouple, or temperature failure). Generally speaking, if the output changes too quickly, this will trip. |
| PC10 | NDRDY1 | Goes low when a new conversion result is available in the Linearized Thermocouple Temperature register. Reset when cold junction temperature is read. |
| PA15 | SPI_CS1 | Active low. |
| PC11 | NFAULT2 |  |
| PC10 | NDRDY2 |  |
| PC12 | SPI_CS2 |  |
| PC13 | NFAULT3 |  |
| PC15 | NDRDY3 |  |
| PC14 | SPI_CS3 |  |
| PC0 | NFAULT4 |  |
| PC3 | NDRDY4 |  |
| PC2 | SPI_CS4 |  |
| PB3 | SPI_SCK |  |
| PB4 | SPI_MISO |  |
| PB5 | SPI_MOSI |  |
| PC7 | LED1 | User-programmable LED. On when high. |
| PC8 | LED2 | User-programmable LED. On when high. |
| PC9 | LED3 | User-programmable LED. On when high. |
| PA5 | ETH_TX_EN | Active low. |
| PC1 | ETH_MDC | RMII |
| PA7 | ETH_CRS_DV | RMII |
| PC4 | ETH_RXD0 | RMII |
| PC5 | ETH_RXD1 | RMII |
| PB12 | ETH_TXD0 | RMII |
| PB15 | ETH_TXD1 | RMII |
| PA8 | FDCAN_STDBY | STDBY pin on standard CAN transceiver. |
| PB8 | FDCAN_RX | FD-CAN |
| PB7 | FDCAN_TX | FD-CAN |

## **BOM**

| MPN/Spec | Footprint | Quantity | Notes |
| --- | --- | --- | --- |
| 22u (10V) | 0805 | 8 |  |
| 100n +/- 1% (50V) | 0402 | 24 |  |
| 10p (c0g) (7V) | 0402 | 4 | ordered |
| 2.2 +/- 20% (7V) | 0402 | 2 |  |
| 1u (10V) | 0402 | 3 |  |
| 470p (7V) | 0402 | 1 |  |
| 220n +/- 1% (DS 50V) | 0402 | 1 | ordered |
| 10n +/- 1% (50V) | 0402 | 8 |  |
| LED | 0402 | 9 | have |
| MM3Z10VT1G | SOD-323 | 1 | ordered |
| LUTE 0805L030/16XR | 0805 | 1 | ordered |
| LUTE 0805L050/16XR | 0805 | 1 | ordered |
| Ferrite bead | 0603 | 1 | ordered |
| 2.54mm 1x5 header |  | 1 | have |
| Phoenix Contact 1725656 |  | 1 | ordered |
| TYPE-C-31-M-12 |  | 1 | have |
| Hanrun HR911105A |  | 1 | ordered |
| PCC-SMP-K-5 |  | 4 | ordered |
| 2.54mm 1x3 header |  | 1 | have |
| 2.54mm 1x2 headers |  | 3 | have |
| Si2371EDS |  | 1 | ordered |
| 10k | 0402 | 18 |  |
| 5.1k | 0402 | 2 |  |
| 1.5k | 0402 | 1 |  |
| 33R | 0402 | 1 | ordered |
| 47R +/- 1% | 0402 | 4 |  |
| 12k1 +/- 1% <100ppm | 0402 | 1 | Bias resistor, ordered |
| 120R | 0402 | 1 | ordered |
| SKRPANE010 |  | 1 |  |
| [STM32H563RIT6](https://estore.st.com/en/stm32h563rit6-cpn.html) |  | 1 | ordered |
| AP2112K-3.3 |  | 1 | have |
| USBLC6-2SC6 |  | 1 | ordered |
| LAN8742A |  | 1 | ordered |
| MAX31856 |  | 4 | ordered |
| TJA1042T-3 |  | 1 | have |
| SX3B16.000F1010F30 | 3225-4P | 1 | MCU HSE, ordered |
| JWT CF4025M00010 | 3225-4P | 1 | PHY HSE, ordered |
|  |  |  |  |

## **Major Components and Theory of Operation**

*STM32H563RIT6* - The microcontroller.
*MAX31856* - The 4 thermocouple amplifiers responsible for exposing an SPI interface to get readings from.
*LAN8742A* - The fast Ethernet 10/100 PHY.

The general idea is to read the data from the thermocouples through the MAX31856, then potentially apply some light filtering, then stream that data to COSMOS at a rate of roughly 20 Hz. Fault and data ready pins are exposed directly, so there is no need to use SPI for monitoring those states. Fault should probably be connected to interrupts as there is no point in monitoring them after a fault. Readings should only be taken when the data ready pin is active.

The ethernet interface uses RMII. Both the CAN bus and ethernet PHYs can be either placed on standby or reset with their respective pins given above.

Note: To improve readings, it would probably be a good idea to sample each sensor as quickly as possible (SPI is a very fast interface, after all, and 20 Hz is really slow for it), then use an FIR filter to improve readings. The STM32H5 has dedicated hardware accelerators just for it called the FMAC.

## **Parameters and Usage Guide**

The USB input has a 500mA RTC re-settable fuse to protect host devices from OV/OC events. Likewise, the board itself has a 300mA re-settable fuse just to protect the sensitive on-board electronics, too. These are highlighted on the board with a rectangle on the silkscreen in case they were to become damaged. There is reverse-polarity protection on the power input.

There are two jumpers near the CAN interface. When bridged, the 120 ohm terminating resistor becomes active. This should only be active if it is at an end node.

To provide USB power, the USB jumper must be connected, otherwise it should be disconnected.  This is to protect host USB devices if, for some reason, a faulty external power supply were connected. That is to say that the header should not be connected when external power is supplied.

There is a debug header with the standard pinout used for the DAPLINK programmers preferred by the team. Use this as needed. Do note there is no SWO breakout.