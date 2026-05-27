//! Driver for the ADS131A04 4-channel, 24-bit, simultaneous-sampling delta-sigma ADC.
//!
//! Datasheet: <https://www.ti.com/lit/ds/symlink/ads131a04.pdf> (Rev. E, SBAS590)
//!
//! # SPI protocol
//!
//! The ADS131A04 uses 24-bit words over SPI Mode 1 (CPOL=0, CPHA=1). Each SPI frame
//! consists of multiple 24-bit (3-byte) words back-to-back under a single CS assertion.
//!
//! A data-read frame contains 6 words:
//! - Word 0 (TX): command (typically `NULL = 0x000000`)
//! - Word 0 (RX): response status word
//! - Words 1–4 (RX): 24-bit signed channel data for CH1–CH4 (2's complement)
//!
//! Total frame: 6 × 3 = 18 bytes. Send 18 bytes while receiving 18 bytes.
//!
//! # Quick start
//!
//! ```no_run
//! # use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction};
//! # let spi = SpiMock::new(&[]);
//! use ads131a04::{Ads131a04, Config, Gain};
//!
//! let mut adc = Ads131a04::new(spi);
//! adc.reset().unwrap();
//! adc.configure(Config::default()).unwrap();
//! let samples = adc.read_all().unwrap();
//! // samples.ch[0..4] are i32 values, full-scale ±(VREF / gain)
//! ```

#![no_std]
#![deny(unsafe_code)]

use embedded_hal::spi::SpiDevice;

// ---------------------------------------------------------------------------
// SPI mode
// ---------------------------------------------------------------------------

/// SPI mode for the ADS131A04 (CPOL=0, CPHA=1 = Mode 1).
pub use embedded_hal::spi::MODE_1 as MODE;

// ---------------------------------------------------------------------------
// Register addresses (§9.6, Table 19)
// ---------------------------------------------------------------------------

mod reg {
    // Read-only status / ID registers
    pub const ID_MSB: u8 = 0x00;
    pub const ID_LSB: u8 = 0x01;
    pub const STAT_1: u8 = 0x02;
    pub const STAT_P: u8 = 0x03;
    pub const STAT_N: u8 = 0x04;
    pub const STAT_S: u8 = 0x05;
    pub const ERROR_CNT: u8 = 0x06;
    pub const STAT_M2: u8 = 0x07;

    // Read/write configuration registers
    pub const A_SYS_CFG: u8 = 0x0B;
    pub const D_SYS_CFG: u8 = 0x0A;
    pub const CLK1: u8 = 0x0C;
    pub const CLK2: u8 = 0x0D;
    pub const ADC_ENA: u8 = 0x0E;

    // Per-channel configuration (ADCx)
    pub const ADC1: u8 = 0x10;
    pub const ADC2: u8 = 0x11;
    pub const ADC3: u8 = 0x12;
    pub const ADC4: u8 = 0x13;
}

// ---------------------------------------------------------------------------
// SPI command words (24-bit, §9.5.3)
// ---------------------------------------------------------------------------

#[allow(dead_code)]
mod cmd {
    /// No-operation / read data response.
    pub const NULL: [u8; 3]    = [0x00, 0x00, 0x00];
    /// Software reset. Resets all registers to their default values.
    pub const RESET: [u8; 3]   = [0x00, 0x11, 0x00];
    /// Enter standby mode.
    pub const STANDBY: [u8; 3] = [0x00, 0x22, 0x00];
    /// Wake up from standby.
    pub const WAKEUP: [u8; 3]  = [0x00, 0x33, 0x00];
    /// Lock registers (prevents accidental writes).
    pub const LOCK: [u8; 3]    = [0x05, 0x55, 0x00];
    /// Unlock registers.
    pub const UNLOCK: [u8; 3]  = [0x06, 0x55, 0x00];

    /// Build a RREG command word: read 1 register at `addr`.
    pub fn rreg(addr: u8) -> [u8; 3] {
        [0xA0, addr, 0x00]
    }

    /// Build a WREG command word: write 1 register at `addr` with `data`.
    /// The data byte is sent in the *next* word's first byte per the protocol.
    pub fn wreg(addr: u8) -> [u8; 3] {
        [0x60, addr, 0x00]
    }
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// ADC channel PGA gain setting (ADCx register bits [2:0], §9.6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Gain {
    #[default]
    G1   = 0b000,
    G2   = 0b001,
    G4   = 0b010,
    G8   = 0b011,
    G16  = 0b100,
    G32  = 0b101,
    G64  = 0b110,
    G128 = 0b111,
}

/// Output data rate selection (CLK2 register bits [3:0], §9.6.1).
///
/// Actual sample rate = f_CLK / (oversample ratio). The values below assume
/// the internal 8.192 MHz oscillator. See Table 13 for exact rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum DataRate {
    /// 32 kSPS
    Sps32k  = 0b0000,
    /// 16 kSPS
    Sps16k  = 0b0001,
    /// 8 kSPS
    Sps8k   = 0b0010,
    /// 4 kSPS
    Sps4k   = 0b0011,
    /// 2 kSPS
    Sps2k   = 0b0100,
    /// 1 kSPS
    #[default]
    Sps1k   = 0b0101,
    /// 500 SPS
    Sps500  = 0b0110,
    /// 250 SPS
    Sps250  = 0b0111,
    /// 125 SPS
    Sps125  = 0b1000,
}

/// Per-channel configuration.
#[derive(Debug, Clone, Copy)]
pub struct ChannelConfig {
    pub gain: Gain,
    pub enabled: bool,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self { gain: Gain::G1, enabled: true }
    }
}

/// Device-wide configuration.
#[derive(Debug, Clone, Copy, Default)]
pub struct Config {
    pub rate: DataRate,
    pub channels: [ChannelConfig; 4],
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

/// One snapshot of all four ADC channels.
///
/// Each value is a signed 24-bit integer (range −8_388_608 to +8_388_607)
/// stored as i32. Full-scale corresponds to ±(V_REF / gain).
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
    /// The device returned an unexpected response status word.
    BadStatus(u32),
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
/// Assumes 24-bit word length (WLENGTH = 0b00 in D_SYS_CFG), no CRC.
/// If you need 32-bit words or CRC, configure D_SYS_CFG manually via
/// [`write_reg`](Self::write_reg) and adjust frame buffering accordingly.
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

    /// Send a software RESET and then UNLOCK registers.
    ///
    /// Call this once after power-on. Waits for the device to complete reset
    /// by issuing one additional NULL frame.
    pub fn reset(&mut self) -> Result<(), Error<SPI::Error>> {
        // RESET frame: send command, read response (discard).
        self.command_frame(&cmd::RESET)?;
        // One NULL frame to clock out the reset confirmation response.
        self.command_frame(&cmd::NULL)?;
        // Unlock so registers can be written.
        self.command_frame(&cmd::UNLOCK)?;
        Ok(())
    }

    /// Configure the device: data rate and per-channel gain / enable.
    pub fn configure(&mut self, cfg: Config) -> Result<(), Error<SPI::Error>> {
        // CLK2: set data rate (bits [3:0]).
        self.write_reg(reg::CLK2, cfg.rate as u8)?;

        // ADC_ENA: enable bits for CH1–CH4 (bits [3:0]).
        let ena: u8 = cfg.channels.iter().enumerate().fold(0u8, |acc, (i, ch)| {
            acc | if ch.enabled { 1 << i } else { 0 }
        });
        self.write_reg(reg::ADC_ENA, ena)?;

        // Per-channel gain.
        let adc_regs = [reg::ADC1, reg::ADC2, reg::ADC3, reg::ADC4];
        for (i, &adc_reg) in adc_regs.iter().enumerate() {
            self.write_reg(adc_reg, cfg.channels[i].gain as u8)?;
        }

        Ok(())
    }

    /// Read one snapshot from all four channels.
    ///
    /// Waits for DRDY externally: the caller must ensure conversion is ready
    /// before calling (e.g., poll DRDY pin or wait the conversion period).
    pub fn read_all(&mut self) -> Result<Sample, Error<SPI::Error>> {
        // Frame layout (6 × 3 bytes = 18 bytes):
        //   TX: [NULL command (3)] [zeros (15)]
        //   RX: [status word (3)] [CH1 (3)] [CH2 (3)] [CH3 (3)] [CH4 (3)]
        let mut frame = [0u8; 18];
        // NULL command in the first 3 bytes.
        frame[0..3].copy_from_slice(&cmd::NULL);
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

    /// Read one register. Returns the register value.
    pub fn read_reg(&mut self, addr: u8) -> Result<u8, Error<SPI::Error>> {
        // RREG frame: [RREG command (3)] → response is [status (3)] in same frame.
        // The actual register data appears in the *next* frame's status word.
        let mut tx = [0u8; 6];
        tx[0..3].copy_from_slice(&cmd::rreg(addr));
        self.spi.transfer_in_place(&mut tx).map_err(Error::Spi)?;
        // Clock out the response frame.
        let mut rx = [0u8; 3];
        self.spi.transfer_in_place(&mut rx).map_err(Error::Spi)?;
        // Register data is in bytes [1] of the response word (bits [15:8]).
        Ok(rx[1])
    }

    /// Write one register.
    pub fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), Error<SPI::Error>> {
        // WREG frame: [WREG command (3)] followed immediately by the data word.
        let mut frame = [0u8; 6];
        frame[0..3].copy_from_slice(&cmd::wreg(addr));
        frame[3] = value;
        self.spi.transfer_in_place(&mut frame).map_err(Error::Spi)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    /// Send a 3-byte command and discard the 3-byte response.
    fn command_frame(&mut self, cmd: &[u8; 3]) -> Result<(), Error<SPI::Error>> {
        let mut buf = *cmd;
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        Ok(())
    }
}

/// Interpret 3 bytes as a big-endian unsigned 24-bit integer.
#[inline]
fn u24_from_bytes(b: &[u8]) -> u32 {
    ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | (b[2] as u32)
}

/// Sign-extend a 24-bit value stored in the lower 24 bits of a u32 to i32.
#[inline]
fn sign_extend_24(v: u32) -> i32 {
    if v & 0x00_80_00_00 != 0 {
        (v | 0xFF_00_00_00) as i32
    } else {
        v as i32
    }
}

// ---------------------------------------------------------------------------
// Re-exported register addresses
// ---------------------------------------------------------------------------

/// Register address constants for raw access.
pub mod regs {
    pub use super::reg::*;
}
