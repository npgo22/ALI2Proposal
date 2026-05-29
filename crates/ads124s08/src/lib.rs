#![doc = include_str!("../README.md")]
#![no_std]
#![deny(unsafe_code)]

use embedded_hal::spi::SpiDevice;

// ---------------------------------------------------------------------------
// SPI mode
// ---------------------------------------------------------------------------

/// SPI mode for the ADS124S08 (CPOL=0, CPHA=1 = Mode 1).
pub use embedded_hal::spi::MODE_1 as MODE;

// ---------------------------------------------------------------------------
// Commands (§9.5.3)
// ---------------------------------------------------------------------------

#[allow(dead_code)]
mod cmd {
    pub const NOP: u8 = 0x00;
    pub const WAKEUP: u8 = 0x02;
    pub const POWERDOWN: u8 = 0x04;
    pub const RESET: u8 = 0x06;
    pub const START: u8 = 0x08;
    pub const STOP: u8 = 0x0A;
    pub const SYOCAL: u8 = 0x16;
    pub const SYGCAL: u8 = 0x17;
    pub const SFOCAL: u8 = 0x19;
    pub const RDATA: u8 = 0x12;
    /// RREG base: OR with register address. Follow with (n−1) byte.
    pub const RREG_BASE: u8 = 0x20;
    /// WREG base: OR with register address. Follow with (n−1) byte, then data.
    pub const WREG_BASE: u8 = 0x40;
}

// ---------------------------------------------------------------------------
// Register addresses (§9.6, Table 23)
// ---------------------------------------------------------------------------

mod reg {
    pub const ID: u8 = 0x00;
    pub const STATUS: u8 = 0x01;
    pub const INPMUX: u8 = 0x02;
    pub const PGA: u8 = 0x03;
    pub const DATARATE: u8 = 0x04;
    pub const REF: u8 = 0x05;
    pub const IDACMAG: u8 = 0x06;
    pub const IDACMUX: u8 = 0x07;
    pub const VBIAS: u8 = 0x08;
    pub const SYS: u8 = 0x09;
}

// ---------------------------------------------------------------------------
// Input channel selection (INPMUX bits [7:4] and [3:0])
// ---------------------------------------------------------------------------

/// Analog input channel. Used for both positive and negative MUX selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Input {
    Ain0 = 0x0,
    Ain1 = 0x1,
    Ain2 = 0x2,
    Ain3 = 0x3,
    Ain4 = 0x4,
    Ain5 = 0x5,
    Ain6 = 0x6,
    Ain7 = 0x7,
    Ain8 = 0x8,
    Ain9 = 0x9,
    Ain10 = 0xA,
    Ain11 = 0xB,
    /// Common analog input (connected to AGND through on-chip switch).
    Aincom = 0xC,
}

// ---------------------------------------------------------------------------
// PGA gain (PGA register bits \[2:0\])
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Gain {
    #[default]
    G1 = 0b000,
    G2 = 0b001,
    G4 = 0b010,
    G8 = 0b011,
    G16 = 0b100,
    G32 = 0b101,
    G64 = 0b110,
    G128 = 0b111,
}

// ---------------------------------------------------------------------------
// Data rate (DATARATE register bits [3:0])
// ---------------------------------------------------------------------------

/// Output data rate in samples-per-second. Applies to the sinc³ filter mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum DataRate {
    Sps2_5 = 0x0,
    Sps5 = 0x1,
    Sps10 = 0x2,
    Sps16_6 = 0x3,
    #[default]
    Sps20 = 0x4,
    Sps50 = 0x5,
    Sps60 = 0x6,
    Sps100 = 0x7,
    Sps200 = 0x8,
    Sps400 = 0x9,
    Sps800 = 0xA,
    Sps1000 = 0xB,
    Sps2000 = 0xC,
    Sps4000 = 0xD,
}

/// Conversion mode (DATARATE register bit 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ConversionMode {
    /// Continuous conversion. Send START once; DRDY pulses on each result.
    #[default]
    Continuous = 0,
    /// Single-shot. Each START triggers one conversion, then device returns to idle.
    SingleShot = 1,
}

/// Reference source (REF register bits \[3:2\]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Reference {
    /// External reference on REFP0/REFN0 pins.
    #[default]
    External0 = 0b00,
    /// External reference on REFP1/REFN1 pins.
    External1 = 0b01,
    /// Internal 2.5 V reference.
    Internal = 0b10,
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Device configuration. Build with method chaining, pass to [`Ads124s08::configure`].
#[derive(Debug, Clone, Copy)]
pub struct Config {
    mux_p: Input,
    mux_n: Input,
    gain: Gain,
    pga_bypass: bool,
    rate: DataRate,
    conv_mode: ConversionMode,
    reference: Reference,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mux_p: Input::Ain0,
            mux_n: Input::Aincom,
            gain: Gain::G1,
            pga_bypass: false,
            rate: DataRate::Sps20,
            conv_mode: ConversionMode::Continuous,
            reference: Reference::External0,
        }
    }
}

impl Config {
    /// Set the differential input pair.
    pub fn mux(mut self, positive: Input, negative: Input) -> Self {
        self.mux_p = positive;
        self.mux_n = negative;
        self
    }

    pub fn gain(mut self, g: Gain) -> Self {
        self.gain = g;
        self
    }

    /// Bypass the PGA (unity gain, reduced noise performance).
    pub fn bypass_pga(mut self) -> Self {
        self.pga_bypass = true;
        self
    }

    pub fn data_rate(mut self, r: DataRate) -> Self {
        self.rate = r;
        self
    }

    pub fn conversion_mode(mut self, m: ConversionMode) -> Self {
        self.conv_mode = m;
        self
    }

    pub fn reference(mut self, r: Reference) -> Self {
        self.reference = r;
        self
    }

    fn inpmux_byte(&self) -> u8 {
        ((self.mux_p as u8) << 4) | (self.mux_n as u8)
    }

    fn pga_byte(&self) -> u8 {
        let bypass = if self.pga_bypass { 0b00 } else { 0b01 };
        (bypass << 3) | (self.gain as u8)
    }

    fn datarate_byte(&self) -> u8 {
        ((self.conv_mode as u8) << 4) | (self.rate as u8)
    }

    fn ref_byte(&self) -> u8 {
        match self.reference {
            Reference::External0 => 0b00_00,           // REFSEL=00, REFCON=00
            Reference::External1 => 0b01_00,           // REFSEL=01, REFCON=00
            Reference::Internal => (0b10 << 2) | 0b10, // REFSEL=10, REFCON=10 (always on)
        }
    }
}

// ---------------------------------------------------------------------------
// Status register
// ---------------------------------------------------------------------------

/// STATUS register flags (register 0x01).
#[derive(Debug, Clone, Copy, Default)]
pub struct Status {
    /// Power-on reset occurred since last read.
    pub fl_por: bool,
    /// Conversion data not yet ready.
    pub not_rdy: bool,
    /// Positive rail detect: P-channel input at or above AVDD.
    pub fl_p_railp: bool,
    /// Positive rail detect: P-channel input at or below AVSS.
    pub fl_p_railn: bool,
    /// Negative rail detect: N-channel input at or above AVDD.
    pub fl_n_railp: bool,
    /// Negative rail detect: N-channel input at or below AVSS.
    pub fl_n_railn: bool,
    /// Reference monitor: high. Differential reference ≥ 0.3 × AVDD.
    pub fl_ref_l1: bool,
    /// Reference monitor: low. Differential reference ≤ 0.3 × AVDD.
    pub fl_ref_l0: bool,
}

impl Status {
    fn from_byte(b: u8) -> Self {
        Self {
            fl_por: b & (1 << 7) != 0,
            not_rdy: b & (1 << 6) != 0,
            fl_p_railp: b & (1 << 5) != 0,
            fl_p_railn: b & (1 << 4) != 0,
            fl_n_railp: b & (1 << 3) != 0,
            fl_n_railn: b & (1 << 2) != 0,
            fl_ref_l1: b & (1 << 1) != 0,
            fl_ref_l0: b & (1 << 0) != 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Error
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum Error<E> {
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

/// ADS124S08 driver.
pub struct Ads124s08<SPI> {
    spi: SPI,
}

impl<SPI: SpiDevice> Ads124s08<SPI> {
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

    /// Issue a software RESET and wait for the device to come back up.
    ///
    /// The device requires ~1024 t_CLK (~125 µs at 8 MHz) after reset.
    /// The caller must insert an appropriate delay before calling `configure`.
    pub fn reset(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::RESET]).map_err(Error::Spi)
    }

    /// Write INPMUX, PGA, DATARATE, and REF registers from `cfg`.
    pub fn configure(&mut self, cfg: &Config) -> Result<(), Error<SPI::Error>> {
        // Burst write 4 registers starting at INPMUX (0x02): write 4 bytes.
        self.spi
            .write(&[
                cmd::WREG_BASE | reg::INPMUX,
                3, // (n − 1): write 4 registers
                cfg.inpmux_byte(),
                cfg.pga_byte(),
                cfg.datarate_byte(),
                cfg.ref_byte(),
            ])
            .map_err(Error::Spi)
    }

    /// Send START to begin conversions.
    pub fn start(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::START]).map_err(Error::Spi)
    }

    /// Send STOP to halt conversions.
    pub fn stop(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::STOP]).map_err(Error::Spi)
    }

    /// Enter power-down mode.
    pub fn power_down(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::POWERDOWN]).map_err(Error::Spi)
    }

    /// Wake up from power-down or standby.
    pub fn wakeup(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::WAKEUP]).map_err(Error::Spi)
    }

    /// Read the most recent conversion result.
    ///
    /// Returns a signed 24-bit integer (stored as i32). The caller must have
    /// confirmed that DRDY is asserted before calling.
    ///
    /// Full-scale: ±V_REF / gain. Convert to voltage:
    /// `V = (raw as f64 / 8_388_607.0) * v_ref / gain`
    pub fn read_data(&mut self) -> Result<i32, Error<SPI::Error>> {
        // RDATA: send 0x12, read 3 bytes. STATUS_EN is not enabled by default.
        let mut buf = [cmd::RDATA, 0, 0, 0];
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        Ok(sign_extend_24(
            ((buf[1] as u32) << 16) | ((buf[2] as u32) << 8) | (buf[3] as u32),
        ))
    }

    /// Read the STATUS register.
    pub fn status(&mut self) -> Result<Status, Error<SPI::Error>> {
        Ok(Status::from_byte(self.read_reg(reg::STATUS)?))
    }

    // -----------------------------------------------------------------------
    // Calibration commands
    // -----------------------------------------------------------------------

    /// System offset calibration. Requires a zero-input signal.
    pub fn calibrate_offset(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::SYOCAL]).map_err(Error::Spi)
    }

    /// System gain calibration. Requires a full-scale input signal.
    pub fn calibrate_gain(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::SYGCAL]).map_err(Error::Spi)
    }

    /// Self offset calibration (internal, no external signal required).
    pub fn calibrate_self_offset(&mut self) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[cmd::SFOCAL]).map_err(Error::Spi)
    }

    // -----------------------------------------------------------------------
    // MUX switching helper
    // -----------------------------------------------------------------------

    /// Reconfigure only the input multiplexer (P and N channels).
    ///
    /// Faster than a full `configure` when only scanning through channels.
    pub fn set_mux(&mut self, positive: Input, negative: Input) -> Result<(), Error<SPI::Error>> {
        let byte = ((positive as u8) << 4) | (negative as u8);
        self.write_reg(reg::INPMUX, byte)
    }

    // -----------------------------------------------------------------------
    // Raw register access
    // -----------------------------------------------------------------------

    /// Read one register.
    pub fn read_reg(&mut self, addr: u8) -> Result<u8, Error<SPI::Error>> {
        let mut buf = [cmd::RREG_BASE | addr, 0x00, 0x00];
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        Ok(buf[2])
    }

    /// Write one register.
    pub fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), Error<SPI::Error>> {
        self.spi
            .write(&[cmd::WREG_BASE | addr, 0x00, value])
            .map_err(Error::Spi)
    }
}

/// Sign-extend a 24-bit unsigned value to i32.
#[inline]
fn sign_extend_24(v: u32) -> i32 {
    if v & 0x0080_0000 != 0 {
        (v | 0xFF00_0000) as i32
    } else {
        v as i32
    }
}

// ---------------------------------------------------------------------------
// Register address re-exports
// ---------------------------------------------------------------------------

pub mod regs {
    pub use super::reg::*;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::convert::Infallible;
    use embedded_hal::spi::{ErrorType, Operation, SpiDevice};
    use heapless::Vec;

    struct TestSpi<const N: usize> {
        captured: Vec<u8, N>,
        response: Vec<u8, N>,
        rx_pos: usize,
    }

    impl<const N: usize> TestSpi<N> {
        fn responding(data: &[u8]) -> Self {
            let mut r = Vec::new();
            for &b in data {
                r.push(b).ok();
            }
            Self {
                captured: Vec::new(),
                response: r,
                rx_pos: 0,
            }
        }
        fn silent() -> Self {
            Self::responding(&[])
        }
        fn captured(&self) -> &[u8] {
            &self.captured
        }
    }

    impl<const N: usize> ErrorType for TestSpi<N> {
        type Error = Infallible;
    }

    impl<const N: usize> SpiDevice for TestSpi<N> {
        fn transaction(&mut self, ops: &mut [Operation<'_, u8>]) -> Result<(), Infallible> {
            for op in ops.iter_mut() {
                match op {
                    Operation::Write(buf) => {
                        for &b in buf.iter() {
                            self.captured.push(b).ok();
                        }
                    }
                    Operation::TransferInPlace(buf) => {
                        for b in buf.iter_mut() {
                            self.captured.push(*b).ok();
                            *b = self.response.get(self.rx_pos).copied().unwrap_or(0);
                            self.rx_pos += 1;
                        }
                    }
                    Operation::Transfer(read, write) => {
                        for &b in write.iter() {
                            self.captured.push(b).ok();
                        }
                        for b in read.iter_mut() {
                            *b = self.response.get(self.rx_pos).copied().unwrap_or(0);
                            self.rx_pos += 1;
                        }
                    }
                    Operation::Read(buf) => {
                        for b in buf.iter_mut() {
                            *b = self.response.get(self.rx_pos).copied().unwrap_or(0);
                            self.rx_pos += 1;
                        }
                    }
                    Operation::DelayNs(_) => {}
                }
            }
            Ok(())
        }
    }

    #[test]
    fn reset_sends_reset_byte() {
        let mut spi = TestSpi::<4>::silent();
        let mut adc = Ads124s08::new(&mut spi);
        adc.reset().unwrap();
        assert_eq!(spi.captured(), &[0x06]);
    }

    #[test]
    fn start_sends_start_byte() {
        let mut spi = TestSpi::<4>::silent();
        let mut adc = Ads124s08::new(&mut spi);
        adc.start().unwrap();
        assert_eq!(spi.captured(), &[0x08]);
    }

    #[test]
    fn configure_sends_burst_write() {
        // Default config: Ain0+/Aincom-, G1, Sps20, Continuous, External0
        // inpmux = (0x0 << 4) | 0xC = 0x0C
        // pga    = (0b01 << 3) | 0 = 0x08   (bypass=false, G1=0)
        // drate  = (0 << 4) | 4 = 0x04       (Continuous=0, Sps20=4)
        // ref    = 0x00                        (External0)
        let cfg = Config::default();
        let mut spi = TestSpi::<16>::silent();
        let mut adc = Ads124s08::new(&mut spi);
        adc.configure(&cfg).unwrap();
        assert_eq!(spi.captured(), &[0x42, 0x03, 0x0C, 0x08, 0x04, 0x00]);
    }

    #[test]
    fn read_data_positive_value() {
        // +100 = 0x000064; RDATA clocks out [cmd, b1, b2, b3] with RX bytes in positions 1..3
        let mut spi = TestSpi::<8>::responding(&[0x00, 0x00, 0x00, 0x64]);
        let mut adc = Ads124s08::new(&mut spi);
        assert_eq!(adc.read_data().unwrap(), 100);
    }

    #[test]
    fn read_data_negative_sign_extends() {
        // -1 = 0xFFFFFF (24-bit) → sign-extended to -1i32
        let mut spi = TestSpi::<8>::responding(&[0x00, 0xFF, 0xFF, 0xFF]);
        let mut adc = Ads124s08::new(&mut spi);
        assert_eq!(adc.read_data().unwrap(), -1);
    }
}
