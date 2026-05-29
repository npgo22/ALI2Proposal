//! Driver for the STMicroelectronics IPS4140HQ quad intelligent high-side switch.
//!
//! Datasheet: <https://www.st.com/resource/en/datasheet/ips4140hq.pdf>
//!
//! # Interface
//!
//! The IPS4140HQ is controlled entirely through GPIO:
//!
//! | Pin | Direction | Description |
//! |-----|-----------|-------------|
//! | IN[0:3]   | MCU output | HIGH = switch ON, LOW = switch OFF |
//! | STAT[0:3] | MCU input  | Active-low open-drain fault output. LOW = fault |
//!
//! A fault condition (overcurrent, overtemperature, open-load, or under-voltage)
//! pulls STAT low. The fault is self-clearing once the condition is resolved.
//!
//! # Device topology (APRL valve-driver board)
//!
//! Three IPS4140HQ chips are used in parallel, giving 12 independently-controlled
//! high-side channels. One [`Ips4140hq`] instance represents a single chip (4 channels).
//! The valve-driver firmware holds three instances — one per chip.
//!
//! # Quick start
//!
//! ```no_run
//! # use embedded_hal_mock::eh1::digital::{Mock as PinMock, State, Transaction};
//! # let in0  = PinMock::new(&[Transaction::set(State::High)]);
//! # let in1  = PinMock::new(&[]);
//! # let in2  = PinMock::new(&[]);
//! # let in3  = PinMock::new(&[]);
//! # let st0  = PinMock::new(&[Transaction::get(State::High)]);
//! # let st1  = PinMock::new(&[]);
//! # let st2  = PinMock::new(&[]);
//! # let st3  = PinMock::new(&[]);
//! use ips4140hq::{Channel, Ips4140hq};
//!
//! let mut sw = Ips4140hq::new([(in0, st0), (in1, st1), (in2, st2), (in3, st3)]);
//! sw.set(Channel::Ch0, true).unwrap();          // turn channel 0 on
//! let fault = sw.fault(Channel::Ch0).unwrap();  // true if fault present
//! ```

#![no_std]
#![deny(unsafe_code)]

use embedded_hal::digital::{InputPin, OutputPin};

// ---------------------------------------------------------------------------
// Channel index
// ---------------------------------------------------------------------------

/// One of the four channels on a single IPS4140HQ chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Ch0 = 0,
    Ch1 = 1,
    Ch2 = 2,
    Ch3 = 3,
}

impl Channel {
    /// All channels in index order.
    pub const ALL: [Channel; 4] = [Channel::Ch0, Channel::Ch1, Channel::Ch2, Channel::Ch3];
}

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Driver error.
///
/// Two separate error variants let the caller distinguish between a failure on
/// the IN (output) side versus the STAT (input) side without merging the two
/// HAL error types into one.
#[derive(Debug)]
pub enum Error<EIN, ESTAT> {
    /// GPIO error writing an IN pin.
    Input(EIN),
    /// GPIO error reading a STAT pin.
    Status(ESTAT),
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

/// IPS4140HQ quad intelligent high-side switch.
///
/// Generic over the pin types so it works with any `embedded-hal 1.0`
/// implementation. In practice, on the STM32H5 both `IN` and `STAT` are
/// type-erased `AnyPin` wrappers from embassy-stm32.
///
/// `IN` pins are the 4 switch enable inputs (MCU outputs).
/// `STAT` pins are the 4 fault indicator outputs (MCU inputs, pulled high externally;
/// the chip drives them low on fault).
pub struct Ips4140hq<IN, STAT> {
    ch: [(IN, STAT); 4],
}

impl<IN, STAT> Ips4140hq<IN, STAT>
where
    IN: OutputPin,
    STAT: InputPin,
{
    /// Create a driver instance from four (IN, STAT) pin pairs.
    ///
    /// Pins are ordered Ch0…Ch3. No I/O is performed during construction.
    pub fn new(ch: [(IN, STAT); 4]) -> Self {
        Self { ch }
    }

    /// Consume the driver, returning the underlying pin pairs.
    pub fn release(self) -> [(IN, STAT); 4] {
        self.ch
    }

    // -----------------------------------------------------------------------
    // Switch control
    // -----------------------------------------------------------------------

    /// Enable or disable a single channel.
    ///
    /// `on = true` drives IN high (switch ON); `on = false` drives IN low (switch OFF).
    pub fn set(&mut self, channel: Channel, on: bool) -> Result<(), IN::Error> {
        let pin = &mut self.ch[channel as usize].0;
        if on { pin.set_high() } else { pin.set_low() }
    }

    /// Apply a state to all four channels in index order (Ch0 first).
    ///
    /// Returns on the first pin error.
    pub fn set_all(&mut self, states: [bool; 4]) -> Result<(), IN::Error> {
        for (i, &on) in states.iter().enumerate() {
            let pin = &mut self.ch[i].0;
            if on { pin.set_high()? } else { pin.set_low()? }
        }
        Ok(())
    }

    /// Turn all four channels off.
    pub fn disable_all(&mut self) -> Result<(), IN::Error> {
        self.set_all([false; 4])
    }

    // -----------------------------------------------------------------------
    // Fault status
    // -----------------------------------------------------------------------

    /// Return `true` if a fault is present on `channel`.
    ///
    /// The STAT pin is active-low open-drain: `LOW` = fault (overcurrent,
    /// overtemperature, open-load, or under-voltage lockout).
    pub fn fault(&mut self, channel: Channel) -> Result<bool, STAT::Error> {
        self.ch[channel as usize].1.is_low()
    }

    /// Sample all four STAT pins and return a bitmask `[Ch0..Ch3]`.
    ///
    /// `true` at index *i* means a fault is present on channel *i*.
    pub fn faults(&mut self) -> Result<[bool; 4], STAT::Error> {
        let mut out = [false; 4];
        for (i, ch) in self.ch.iter_mut().enumerate() {
            out[i] = ch.1.is_low()?;
        }
        Ok(out)
    }

    /// Return `true` if any channel reports a fault.
    pub fn any_fault(&mut self) -> Result<bool, STAT::Error> {
        Ok(self.faults()?.iter().any(|&f| f))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal_mock::eh1::digital::{Mock as PinMock, State, Transaction as T};

    fn make_pins(in_txs: [&[T]; 4], st_txs: [&[T]; 4]) -> [(PinMock, PinMock); 4] {
        [
            (PinMock::new(in_txs[0]), PinMock::new(st_txs[0])),
            (PinMock::new(in_txs[1]), PinMock::new(st_txs[1])),
            (PinMock::new(in_txs[2]), PinMock::new(st_txs[2])),
            (PinMock::new(in_txs[3]), PinMock::new(st_txs[3])),
        ]
    }

    #[test]
    fn set_channel_on() {
        let pins = make_pins(
            [&[T::set(State::High)], &[], &[], &[]],
            [&[]; 4],
        );
        let mut sw = Ips4140hq::new(pins);
        sw.set(Channel::Ch0, true).unwrap();
        sw.release().into_iter().for_each(|(mut i, mut s)| { i.done(); s.done(); });
    }

    #[test]
    fn fault_detected_when_stat_low() {
        let pins = make_pins(
            [&[]; 4],
            [&[T::get(State::Low)], &[], &[], &[]],
        );
        let mut sw = Ips4140hq::new(pins);
        assert!(sw.fault(Channel::Ch0).unwrap());
        sw.release().into_iter().for_each(|(mut i, mut s)| { i.done(); s.done(); });
    }

    #[test]
    fn no_fault_when_stat_high() {
        let pins = make_pins(
            [&[]; 4],
            [&[T::get(State::High)], &[], &[], &[]],
        );
        let mut sw = Ips4140hq::new(pins);
        assert!(!sw.fault(Channel::Ch0).unwrap());
        sw.release().into_iter().for_each(|(mut i, mut s)| { i.done(); s.done(); });
    }

    #[test]
    fn set_all_drives_each_pin() {
        let pins = make_pins(
            [
                &[T::set(State::High)],
                &[T::set(State::Low)],
                &[T::set(State::High)],
                &[T::set(State::Low)],
            ],
            [&[]; 4],
        );
        let mut sw = Ips4140hq::new(pins);
        sw.set_all([true, false, true, false]).unwrap();
        sw.release().into_iter().for_each(|(mut i, mut s)| { i.done(); s.done(); });
    }

    #[test]
    fn any_fault_true_when_one_stat_low() {
        let pins = make_pins(
            [&[]; 4],
            [
                &[T::get(State::High)],
                &[T::get(State::Low)],
                &[T::get(State::High)],
                &[T::get(State::High)],
            ],
        );
        let mut sw = Ips4140hq::new(pins);
        assert!(sw.any_fault().unwrap());
        sw.release().into_iter().for_each(|(mut i, mut s)| { i.done(); s.done(); });
    }
}
