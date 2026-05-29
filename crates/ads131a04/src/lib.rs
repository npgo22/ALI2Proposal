//! Driver for the ADS131A04 4-channel, 24-bit, simultaneous-sampling delta-sigma ADC.
//!
//! Datasheet: <https://www.ti.com/lit/ds/symlink/ads131a04.pdf> (Rev. E, SBAS590E)
//!
//! # SPI protocol
//!
//! CPOL=0, CPHA=1 (Mode 1). Commands are 16-bit words packed into the two MSBs of each
//! 24-bit device word (M1 pin tied to GND → 24-bit word length). The LSByte is zero padding.
//!
//! Every SPI transaction is one complete data frame under a single CS assertion. The frame
//! width depends on the FIXED bit in D_SYS_CFG. This driver sets FIXED=1 (6-word fixed frame):
//!
//! ```text
//! TX: [command (3 B)] [zero (3 B)] [zero (3 B)] [zero (3 B)] [zero (3 B)] [zero (3 B)]
//! RX: [status  (3 B)] [CH1   (3 B)] [CH2  (3 B)] [CH3  (3 B)] [CH4  (3 B)] [CRC  (3 B)]
//! ```
//!
//! CRC is disabled by default; the last word is ignored.
//!
//! # Startup sequence
//!
//! After power-on the device is in a locked state (READY response = 0xFFdd). Call
//! [`reset`](Ads131a04::reset), which issues RESET → NULL → UNLOCK before any register writes.
//!
//! # Quick start
//!
//! ```no_run
//! # use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction};
//! # let spi = SpiMock::new(&[]);
//! use ads131a04::{Ads131a04, Config, Gain, Osr};
//!
//! let mut adc = Ads131a04::new(spi);
//! adc.reset().unwrap();
//! adc.configure(Config::default()).unwrap();
//! let samples = adc.read_all().unwrap();
//! // samples.ch[0..4] are i32 values, full-scale ±(V_REF / gain)
//! ```

#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]

use embedded_hal::spi::SpiDevice;

// ---------------------------------------------------------------------------
// SPI mode
// ---------------------------------------------------------------------------

/// SPI mode for the ADS131A04 (CPOL=0, CPHA=1 = Mode 1).
pub use embedded_hal::spi::MODE_1 as MODE;

// ---------------------------------------------------------------------------
// Register addresses (§9.6, Table 15)
// ---------------------------------------------------------------------------

mod reg {
    // Read-only status / ID registers
    pub const ID_MSB:    u8 = 0x00;
    pub const ID_LSB:    u8 = 0x01;
    pub const STAT_1:    u8 = 0x02;
    pub const STAT_P:    u8 = 0x03;
    pub const STAT_N:    u8 = 0x04;
    pub const STAT_S:    u8 = 0x05;
    pub const ERROR_CNT: u8 = 0x06;
    pub const STAT_M2:   u8 = 0x07;

    // Read/write configuration registers
    pub const A_SYS_CFG: u8 = 0x0B;
    pub const D_SYS_CFG: u8 = 0x0C;
    pub const CLK1:      u8 = 0x0D;
    pub const CLK2:      u8 = 0x0E;
    pub const ADC_ENA:   u8 = 0x0F;

    // Per-channel gain configuration (ADCx, §9.6.2, Table 33)
    pub const ADC1: u8 = 0x11;
    pub const ADC2: u8 = 0x12;
    pub const ADC3: u8 = 0x13; // ADS131A04 only
    pub const ADC4: u8 = 0x14; // ADS131A04 only
}

// ---------------------------------------------------------------------------
// SPI command constants (§9.5.3, Table 13)
//
// Commands are 16-bit words in the two MSBs of a 24-bit device word.
// System commands: NULL=0x0000, RESET=0x0011, etc. (already byte-aligned).
// RREG: 001aaaaa_00000000 → byte0 = 0x20|(addr), byte1 = 0x00
// WREG: 010aaaaa_dddddddd → byte0 = 0x40|(addr), byte1 = data
// ---------------------------------------------------------------------------

#[allow(dead_code)]
mod cmd {
    pub const NULL:    [u8; 3] = [0x00, 0x00, 0x00];
    pub const RESET:   [u8; 3] = [0x00, 0x11, 0x00];
    pub const STANDBY: [u8; 3] = [0x00, 0x22, 0x00];
    pub const WAKEUP:  [u8; 3] = [0x00, 0x33, 0x00];
    pub const LOCK:    [u8; 3] = [0x05, 0x55, 0x00];
    pub const UNLOCK:  [u8; 3] = [0x06, 0x55, 0x00];

    /// RREG command word for a single register at `addr`.
    pub fn rreg(addr: u8) -> [u8; 3] {
        [0x20 | (addr & 0x1F), 0x00, 0x00]
    }

    /// WREG command word: address and data packed into a single 24-bit word.
    pub fn wreg(addr: u8, data: u8) -> [u8; 3] {
        [0x40 | (addr & 0x1F), data, 0x00]
    }
}

// ---------------------------------------------------------------------------
// Configuration types
// ---------------------------------------------------------------------------

/// Digital gain applied per ADC channel (ADCx register bits [2:0], Table 33).
///
/// Values 0b101–0b111 are reserved; maximum is G16.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Gain {
    #[default]
    G1  = 0b000,
    G2  = 0b001,
    G4  = 0b010,
    G8  = 0b011,
    G16 = 0b100,
}

/// Oversampling ratio (CLK2 register OSR[3:0] field, Table 29 / Table 30).
///
/// Actual data rate = f_MOD / OSR. f_MOD is determined by the external clock and
/// the CLK1/CLK2 divider settings; the driver preserves the reset-default dividers
/// (CLK1: fICLK = fCLKIN/8; CLK2 ICLK_DIV = fICLK/8). With a 32.768 MHz input
/// clock that yields f_MOD = 0.512 MHz; divide by the OSR for the final data rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Osr {
    Osr4096 = 0b0000,
    Osr2048 = 0b0001,
    Osr1024 = 0b0010,
    Osr800  = 0b0011,
    Osr768  = 0b0100,
    Osr512  = 0b0101,
    /// Reset default (f_DATA = f_MOD / 400).
    #[default]
    Osr400  = 0b0110,
    Osr384  = 0b0111,
    Osr256  = 0b1000,
    Osr200  = 0b1001,
    Osr192  = 0b1010,
    Osr128  = 0b1011,
    Osr96   = 0b1100,
    Osr64   = 0b1101,
    Osr48   = 0b1110,
    Osr32   = 0b1111,
}

/// Per-channel configuration.
#[derive(Debug, Clone, Copy)]
pub struct ChannelConfig {
    pub gain: Gain,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self { gain: Gain::G1 }
    }
}

/// Device-wide configuration passed to [`Ads131a04::configure`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Config {
    pub osr: Osr,
    pub channels: [ChannelConfig; 4],
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

/// One snapshot of all four ADC channels.
///
/// Each value is a signed 24-bit integer (range −8_388_608 to +8_388_607)
/// in i32. Full-scale corresponds to ±(V_REF / gain).
#[derive(Debug, Clone, Copy, Default)]
pub struct Sample {
    pub ch: [i32; 4],
}

// ---------------------------------------------------------------------------
// Error
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum Error<E> {
    /// SPI bus error.
    Spi(E),
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Error::Spi(e)
    }
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

/// ADS131A04 driver.
///
/// Assumes M1 pin = GND (24-bit word length) and M2 pin = GND (Hamming disabled).
/// Fixed-frame mode is enabled during [`configure`](Self::configure) so that
/// [`read_all`](Self::read_all) always exchanges exactly 18 bytes (6 × 3-byte words).
pub struct Ads131a04<SPI> {
    spi: SPI,
}

impl<SPI: SpiDevice> Ads131a04<SPI> {
    /// Create a driver instance. No SPI transaction is issued.
    pub fn new(spi: SPI) -> Self {
        Self { spi }
    }

    /// Consume the driver and return the inner SPI device.
    pub fn release(self) -> SPI {
        self.spi
    }

    // -----------------------------------------------------------------------
    // High-level API
    // -----------------------------------------------------------------------

    /// Issue a software RESET and unlock registers.
    ///
    /// Call once after power-on. After POR the device is locked (READY state).
    /// This sequence: RESET → NULL (wait for reset to complete) → UNLOCK.
    pub fn reset(&mut self) -> Result<(), Error<SPI::Error>> {
        self.word(&cmd::RESET)?;
        self.word(&cmd::NULL)?;
        self.word(&cmd::UNLOCK)?;
        Ok(())
    }

    /// Configure the device: oversampling ratio and per-channel gain.
    ///
    /// Enables fixed-frame mode (D_SYS_CFG FIXED=1) so that `read_all`
    /// always expects a 6-word (18-byte) frame. Enables all four ADC channels.
    pub fn configure(&mut self, cfg: Config) -> Result<(), Error<SPI::Error>> {
        // Enable fixed-frame mode. Default D_SYS_CFG = 0x3C; set FIXED bit (bit 1) → 0x3E.
        // This keeps: WDT_EN=0, CRC_MODE=0, DNDLY=11, HZDLY=11, CRC_EN=0.
        self.write_reg(reg::D_SYS_CFG, 0x3E)?;

        // CLK2: preserve default ICLK_DIV=100 (bits 7:5 = 0x80) and set OSR[3:0].
        self.write_reg(reg::CLK2, 0x80 | (cfg.osr as u8))?;

        // ADC_ENA: only 0x00 (all off) or 0x0F (all on) are valid per Table 31.
        self.write_reg(reg::ADC_ENA, 0x0F)?;

        // Per-channel digital gain.
        let adc_regs = [reg::ADC1, reg::ADC2, reg::ADC3, reg::ADC4];
        for (i, &r) in adc_regs.iter().enumerate() {
            self.write_reg(r, cfg.channels[i].gain as u8)?;
        }

        Ok(())
    }

    /// Read one snapshot from all four channels.
    ///
    /// The caller must ensure DRDY is asserted before calling (poll DRDY pin
    /// or wait the conversion period). Fixed-frame mode must be active (set by
    /// [`configure`](Self::configure)).
    pub fn read_all(&mut self) -> Result<Sample, Error<SPI::Error>> {
        // 6-word fixed frame = 18 bytes.
        // TX: [NULL command] [zeros × 5]
        // RX: [status word ] [CH1][CH2][CH3][CH4][ignored]
        let mut frame = [0u8; 18];
        self.spi.transfer_in_place(&mut frame).map_err(Error::Spi)?;

        let ch1 = sign_extend_24(u24_from_bytes(&frame[3..6]));
        let ch2 = sign_extend_24(u24_from_bytes(&frame[6..9]));
        let ch3 = sign_extend_24(u24_from_bytes(&frame[9..12]));
        let ch4 = sign_extend_24(u24_from_bytes(&frame[12..15]));

        Ok(Sample { ch: [ch1, ch2, ch3, ch4] })
    }

    // -----------------------------------------------------------------------
    // Raw register access
    // -----------------------------------------------------------------------

    /// Read one register.
    ///
    /// Sends an RREG command frame, then clocks out a NULL frame to retrieve
    /// the STATUS/REG response word. Returns the register data byte.
    pub fn read_reg(&mut self, addr: u8) -> Result<u8, Error<SPI::Error>> {
        self.word(&cmd::rreg(addr))?;
        // The register data arrives as the low byte of the status word in the next frame.
        let mut resp = [0u8; 3];
        self.spi.transfer_in_place(&mut resp).map_err(Error::Spi)?;
        Ok(resp[1])
    }

    /// Write one register.
    ///
    /// WREG packs the address and data into a single 24-bit command word.
    pub fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), Error<SPI::Error>> {
        self.word(&cmd::wreg(addr, value))
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    /// Send and receive one 24-bit device word, discarding the response.
    fn word(&mut self, w: &[u8; 3]) -> Result<(), Error<SPI::Error>> {
        let mut buf = *w;
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)
    }
}

#[inline]
fn u24_from_bytes(b: &[u8]) -> u32 {
    ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | (b[2] as u32)
}

#[inline]
fn sign_extend_24(v: u32) -> i32 {
    if v & 0x00_80_00_00 != 0 {
        (v | 0xFF_00_00_00) as i32
    } else {
        v as i32
    }
}

// ---------------------------------------------------------------------------
// Register address re-exports
// ---------------------------------------------------------------------------

/// Register address constants for raw access via [`Ads131a04::read_reg`] / [`Ads131a04::write_reg`].
pub mod regs {
    pub use super::reg::*;
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal_mock::eh1::spi::{Mock, Transaction as T};

    #[test]
    fn reset_issues_reset_null_unlock() {
        let spi = Mock::new(&[
            T::transfer_in_place(vec![0x00, 0x11, 0x00], vec![0xFF, 0xDD, 0x00]),
            T::transfer_in_place(vec![0x00, 0x00, 0x00], vec![0x00, 0x00, 0x00]),
            T::transfer_in_place(vec![0x06, 0x55, 0x00], vec![0x02, 0x55, 0x00]),
        ]);
        let mut adc = Ads131a04::new(spi);
        adc.reset().unwrap();
        adc.release().done();
    }

    #[test]
    fn configure_writes_correct_registers() {
        let cfg = Config { osr: Osr::Osr400, channels: [ChannelConfig { gain: Gain::G1 }; 4] };
        // D_SYS_CFG: wreg(0x0C, 0x3E)
        // CLK2:      wreg(0x0E, 0x80 | 6)
        // ADC_ENA:   wreg(0x0F, 0x0F)
        // ADC1..4:   wreg(0x11..0x14, 0)
        let spi = Mock::new(&[
            T::transfer_in_place(vec![0x4C, 0x3E, 0x00], vec![0x00, 0x00, 0x00]),
            T::transfer_in_place(vec![0x4E, 0x86, 0x00], vec![0x00, 0x00, 0x00]),
            T::transfer_in_place(vec![0x4F, 0x0F, 0x00], vec![0x00, 0x00, 0x00]),
            T::transfer_in_place(vec![0x51, 0x00, 0x00], vec![0x00, 0x00, 0x00]),
            T::transfer_in_place(vec![0x52, 0x00, 0x00], vec![0x00, 0x00, 0x00]),
            T::transfer_in_place(vec![0x53, 0x00, 0x00], vec![0x00, 0x00, 0x00]),
            T::transfer_in_place(vec![0x54, 0x00, 0x00], vec![0x00, 0x00, 0x00]),
        ]);
        let mut adc = Ads131a04::new(spi);
        adc.configure(cfg).unwrap();
        adc.release().done();
    }

    #[test]
    fn read_all_parses_four_channels_correctly() {
        // RX frame: [status(3)] [ch1=0x7FFFFF] [ch2=0x800000] [ch3=0x000001] [ch4=0xFFFFFE] [crc(3)]
        let mut rx = vec![0u8; 18];
        rx[3..6].copy_from_slice(&[0x7F, 0xFF, 0xFF]);  // ch1 = +8388607
        rx[6..9].copy_from_slice(&[0x80, 0x00, 0x00]);  // ch2 = -8388608
        rx[9..12].copy_from_slice(&[0x00, 0x00, 0x01]); // ch3 = +1
        rx[12..15].copy_from_slice(&[0xFF, 0xFF, 0xFE]); // ch4 = -2
        let spi = Mock::new(&[T::transfer_in_place(vec![0u8; 18], rx)]);
        let mut adc = Ads131a04::new(spi);
        let s = adc.read_all().unwrap();
        assert_eq!(s.ch[0],  8_388_607);
        assert_eq!(s.ch[1], -8_388_608);
        assert_eq!(s.ch[2],  1);
        assert_eq!(s.ch[3], -2);
        adc.release().done();
    }

    #[test]
    fn read_all_all_zero_samples() {
        let spi = Mock::new(&[T::transfer_in_place(vec![0u8; 18], vec![0u8; 18])]);
        let mut adc = Ads131a04::new(spi);
        let s = adc.read_all().unwrap();
        assert_eq!(s.ch, [0, 0, 0, 0]);
        adc.release().done();
    }
}
