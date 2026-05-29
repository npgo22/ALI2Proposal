#![doc = include_str!("../README.md")]
#![no_std]
#![deny(unsafe_code)]

use embedded_hal::spi::SpiDevice;

// ---------------------------------------------------------------------------
// Re-exported SPI mode constant
// ---------------------------------------------------------------------------

/// SPI mode compatible with the MAX31856 (CPOL=1, CPHA=1 = Mode 3).
///
/// The device also accepts Mode 1. Mode 3 is the datasheet-recommended default
/// when CS is de-asserted between frames.
pub use embedded_hal::spi::MODE_3 as MODE;

// ---------------------------------------------------------------------------
// Register addresses
// ---------------------------------------------------------------------------

mod reg {
    pub const CR0_R: u8 = 0x00;
    pub const CR0_W: u8 = 0x80;
    pub const CR1_R: u8 = 0x01;
    pub const CR1_W: u8 = 0x81;
    pub const MASK_R: u8 = 0x02;
    pub const MASK_W: u8 = 0x82;
    pub const CJHF_W: u8 = 0x83;
    pub const CJLF_W: u8 = 0x84;
    pub const LTHFTH_W: u8 = 0x85;
    pub const LTHFTL_W: u8 = 0x86;
    pub const LTLFTH_W: u8 = 0x87;
    pub const LTLFTL_W: u8 = 0x88;
    pub const CJTO_W: u8 = 0x89;
    pub const CJTH_R: u8 = 0x0A;
    pub const LTCBH_R: u8 = 0x0C;
    pub const SR_R: u8 = 0x0F;
}

// ---------------------------------------------------------------------------
// Configuration types
// ---------------------------------------------------------------------------

/// Thermocouple type selection (CR1 register bits \[3:0\]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ThermocoupleType {
    B = 0b0000,
    E = 0b0001,
    J = 0b0010,
    #[default]
    K = 0b0011,
    N = 0b0100,
    R = 0b0101,
    S = 0b0110,
    T = 0b0111,
    /// Voltage mode, gain = 8 (±78.125 mV range)
    VoltageGain8 = 0b1000,
    /// Voltage mode, gain = 32 (±19.531 mV range)
    VoltageGain32 = 0b1100,
}

/// Number of samples averaged per conversion (CR1 bits \[6:4\]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Averaging {
    #[default]
    Single = 0b000,
    Two = 0b001,
    Four = 0b010,
    Eight = 0b011,
    Sixteen = 0b100,
}

/// Conversion mode (CR0 bit 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ConversionMode {
    /// Single conversion triggered by software. Device is off between readings.
    #[default]
    NormallyOff = 0,
    /// Continuously converts at the rate determined by thermocouple type and averaging.
    Automatic = 1,
}

/// Mains noise rejection frequency (CR0 bits \[1:0\]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum NoiseFilter {
    #[default]
    Hz60 = 0b00,
    Hz50 = 0b01,
}

/// Device configuration. Build with method chaining, then pass to [`Max31856::configure`].
#[derive(Debug, Clone, Copy)]
pub struct Config {
    tc_type: ThermocoupleType,
    averaging: Averaging,
    conv_mode: ConversionMode,
    filter: NoiseFilter,
    /// Open-circuit detection: 0 = disabled, 1–3 = increasing sensitivity (CR0 bits \[5:4\]).
    open_circuit_detection: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tc_type: ThermocoupleType::K,
            averaging: Averaging::Single,
            conv_mode: ConversionMode::NormallyOff,
            filter: NoiseFilter::Hz60,
            open_circuit_detection: 0,
        }
    }
}

impl Config {
    pub fn thermocouple_type(mut self, t: ThermocoupleType) -> Self {
        self.tc_type = t;
        self
    }

    pub fn averaging(mut self, a: Averaging) -> Self {
        self.averaging = a;
        self
    }

    pub fn conversion_mode(mut self, m: ConversionMode) -> Self {
        self.conv_mode = m;
        self
    }

    pub fn noise_filter(mut self, f: NoiseFilter) -> Self {
        self.filter = f;
        self
    }

    /// Enable open-circuit detection. `level` must be 0–3 (0 = disabled).
    pub fn open_circuit_detection(mut self, level: u8) -> Self {
        self.open_circuit_detection = level.min(3);
        self
    }

    fn cr0(&self) -> u8 {
        let cmode = (self.conv_mode as u8) << 7;
        let oc = (self.open_circuit_detection & 0x03) << 4;
        let filter = self.filter as u8;
        cmode | oc | filter
    }

    fn cr1(&self) -> u8 {
        let avg = (self.averaging as u8) << 4;
        let tc = self.tc_type as u8;
        avg | tc
    }
}

// ---------------------------------------------------------------------------
// Fault flags
// ---------------------------------------------------------------------------

/// Fault flags from the Status Register (SR, address 0x0F).
#[derive(Debug, Clone, Copy, Default)]
pub struct Faults {
    /// Cold-junction temperature outside normal operating range.
    pub cj_range: bool,
    /// Thermocouple temperature outside normal operating range.
    pub tc_range: bool,
    /// Cold-junction temperature above the high threshold.
    pub cj_high: bool,
    /// Cold-junction temperature below the low threshold.
    pub cj_low: bool,
    /// Thermocouple temperature above the high threshold.
    pub tc_high: bool,
    /// Thermocouple temperature below the low threshold.
    pub tc_low: bool,
    /// Open circuit detected on the thermocouple input.
    pub open_circuit: bool,
    /// Over- or under-voltage on the thermocouple input.
    pub ovuv: bool,
}

impl Faults {
    fn from_byte(sr: u8) -> Self {
        Self {
            cj_range: sr & (1 << 7) != 0,
            tc_range: sr & (1 << 6) != 0,
            cj_high: sr & (1 << 5) != 0,
            cj_low: sr & (1 << 4) != 0,
            tc_high: sr & (1 << 3) != 0,
            tc_low: sr & (1 << 2) != 0,
            open_circuit: sr & (1 << 1) != 0,
            ovuv: sr & (1 << 0) != 0,
        }
    }

    /// True if any fault flag is set.
    pub fn any(&self) -> bool {
        self.cj_range
            || self.tc_range
            || self.cj_high
            || self.cj_low
            || self.tc_high
            || self.tc_low
            || self.open_circuit
            || self.ovuv
    }
}

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Driver error.
#[derive(Debug)]
pub enum Error<E> {
    /// SPI transfer failed.
    Spi(E),
    /// A hardware fault was detected; inspect the returned [`Faults`].
    Fault(Faults),
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Error::Spi(e)
    }
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

/// MAX31856 driver.
///
/// `SPI` must implement [`embedded_hal::spi::SpiDevice`] and manage chip-select
/// internally (the standard embedded-hal 1.0 contract).
pub struct Max31856<SPI> {
    spi: SPI,
    conv_mode: ConversionMode,
}

impl<SPI: SpiDevice> Max31856<SPI> {
    /// Create a new driver instance. No SPI transaction is issued.
    pub fn new(spi: SPI) -> Self {
        Self {
            spi,
            conv_mode: ConversionMode::NormallyOff,
        }
    }

    /// Consume the driver and return the inner SPI device.
    pub fn release(self) -> SPI {
        self.spi
    }

    /// Write CR0 and CR1 with the given [`Config`].
    ///
    /// Call this once after power-on before reading temperatures.
    pub fn configure(&mut self, cfg: Config) -> Result<(), Error<SPI::Error>> {
        self.conv_mode = cfg.conv_mode;
        // Write CR0 and CR1 in a single burst (sequential write starting at 0x80).
        self.spi
            .write(&[reg::CR0_W, cfg.cr0(), cfg.cr1()])
            .map_err(Error::Spi)
    }

    // -----------------------------------------------------------------------
    // Temperature reads
    // -----------------------------------------------------------------------

    /// Read the raw thermocouple temperature register (LTCBH/LTCBM/LTCBL).
    ///
    /// Returns a signed 19-bit value (stored in the upper 19 bits of an i32).
    /// Resolution is 1/128 °C per LSB. Divide by `128.0` for degrees Celsius.
    ///
    /// In [`ConversionMode::NormallyOff`] this triggers a one-shot conversion
    /// and waits ~143 ms (K-type, single sample) before reading.
    pub fn thermocouple_temp_raw(&mut self) -> Result<i32, Error<SPI::Error>> {
        if self.conv_mode == ConversionMode::NormallyOff {
            self.trigger_oneshot()?;
        }
        let mut buf = [reg::LTCBH_R, 0, 0, 0];
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        // Assemble via u32 to avoid i32 shift overflow, then arithmetic right-shift.
        let raw = ((buf[1] as u32) << 24) | ((buf[2] as u32) << 16) | ((buf[3] as u32) << 8);
        Ok((raw as i32) >> 13)
    }

    /// Read the thermocouple temperature as degrees Celsius.
    pub fn thermocouple_temp_celsius(&mut self) -> Result<f32, Error<SPI::Error>> {
        Ok(self.thermocouple_temp_raw()? as f32 / 128.0)
    }

    /// Read the raw cold-junction temperature register (CJTH/CJTL).
    ///
    /// Returns a signed 14-bit value (stored in the upper 14 bits of an i16).
    /// Resolution is 1/64 °C per LSB. Divide by `64.0` for degrees Celsius.
    pub fn cold_junction_temp_raw(&mut self) -> Result<i16, Error<SPI::Error>> {
        let mut buf = [reg::CJTH_R, 0, 0];
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        // Assemble via u16 to avoid i16 shift overflow, then arithmetic right-shift.
        let raw = ((buf[1] as u16) << 8) | (buf[2] as u16);
        Ok((raw as i16) >> 2)
    }

    /// Read the cold-junction temperature as degrees Celsius.
    pub fn cold_junction_temp_celsius(&mut self) -> Result<f32, Error<SPI::Error>> {
        Ok(self.cold_junction_temp_raw()? as f32 / 64.0)
    }

    // -----------------------------------------------------------------------
    // Fault status
    // -----------------------------------------------------------------------

    /// Read the fault status register without clearing it.
    pub fn faults(&mut self) -> Result<Faults, Error<SPI::Error>> {
        let mut buf = [reg::SR_R, 0];
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        Ok(Faults::from_byte(buf[1]))
    }

    /// Read faults and return `Err(Error::Fault)` if any flag is set.
    pub fn check_faults(&mut self) -> Result<(), Error<SPI::Error>> {
        let f = self.faults()?;
        if f.any() {
            Err(Error::Fault(f))
        } else {
            Ok(())
        }
    }

    // -----------------------------------------------------------------------
    // One-shot trigger
    // -----------------------------------------------------------------------

    /// Trigger a single conversion (CR0 bit 6). Has no effect in automatic mode.
    ///
    /// The conversion takes approximately 82–2130 ms depending on thermocouple
    /// type and averaging setting. Poll [`faults`](Self::faults) or use DRDY
    /// if precise timing is needed; otherwise wait the expected duration before
    /// reading. See Table 2 of the datasheet for conversion times.
    pub fn trigger_oneshot(&mut self) -> Result<(), Error<SPI::Error>> {
        // Read CR0, set the ONESHOT bit (bit 6), write back.
        let mut buf = [reg::CR0_R, 0];
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        let cr0 = buf[1] | (1 << 6);
        self.spi.write(&[reg::CR0_W, cr0]).map_err(Error::Spi)
    }

    // -----------------------------------------------------------------------
    // Raw register access
    // -----------------------------------------------------------------------

    /// Write a single register.
    pub fn write_reg(&mut self, write_addr: u8, value: u8) -> Result<(), Error<SPI::Error>> {
        self.spi.write(&[write_addr, value]).map_err(Error::Spi)
    }

    /// Read a single register. `read_addr` must be the read-address form (bit 7 = 0).
    pub fn read_reg(&mut self, read_addr: u8) -> Result<u8, Error<SPI::Error>> {
        let mut buf = [read_addr, 0];
        self.spi.transfer_in_place(&mut buf).map_err(Error::Spi)?;
        Ok(buf[1])
    }
}

// ---------------------------------------------------------------------------
// Register address re-exports for raw access
// ---------------------------------------------------------------------------

/// Raw register write addresses (bit 7 set).
pub mod regs {
    pub use super::reg::{
        CJHF_W as CJHF, CJLF_W as CJLF, CJTO_W as CJTO, CR0_W as CR0, CR1_W as CR1,
        LTHFTH_W as LTHFTH, LTHFTL_W as LTHFTL, LTLFTH_W as LTLFTH, LTLFTL_W as LTLFTL,
        MASK_W as MASK,
    };
    pub use super::reg::{CJTH_R, CR0_R, CR1_R, LTCBH_R, MASK_R, SR_R};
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

    fn automatic_k_config() -> Config {
        Config::default()
            .thermocouple_type(ThermocoupleType::K)
            .conversion_mode(ConversionMode::Automatic)
            .noise_filter(NoiseFilter::Hz60)
    }

    #[test]
    fn configure_writes_cr0_cr1() {
        // Automatic(1) → cr0 bit7=1, OCD=0, Hz60=0 → 0x80
        // K(3), Single(0)                           → 0x03
        let mut spi = TestSpi::<8>::silent();
        let mut tc = Max31856::new(&mut spi);
        tc.configure(automatic_k_config()).unwrap();
        assert_eq!(spi.captured(), &[0x80, 0x80, 0x03]);
    }

    #[test]
    fn thermocouple_temp_raw_positive_25c() {
        // 25 °C × 128 LSB/°C = 3200; register bytes = 0x01, 0x90, 0x00
        // configure TX consumes no response bytes (write op); read response follows
        let mut spi = TestSpi::<16>::responding(&[0x00, 0x01, 0x90, 0x00]);
        let mut tc = Max31856::new(&mut spi);
        tc.configure(automatic_k_config()).unwrap();
        assert_eq!(tc.thermocouple_temp_raw().unwrap(), 3200);
    }

    #[test]
    fn thermocouple_temp_raw_negative_10c() {
        // -10 °C × 128 = -1280; register bytes = 0xFF, 0x60, 0x00 (u32 path: 0xFF600000 >> 13)
        let mut spi = TestSpi::<16>::responding(&[0x00, 0xFF, 0x60, 0x00]);
        let mut tc = Max31856::new(&mut spi);
        tc.configure(automatic_k_config()).unwrap();
        assert_eq!(tc.thermocouple_temp_raw().unwrap(), -1280);
    }

    #[test]
    fn cold_junction_temp_raw_25c() {
        // 25 °C × 64 LSB/°C = 1600; 14-bit left-shifted: 0x1900 >> 2 = 1600
        let mut spi = TestSpi::<8>::responding(&[0x00, 0x19, 0x00]);
        let mut tc = Max31856::new(&mut spi);
        assert_eq!(tc.cold_junction_temp_raw().unwrap(), 1600);
    }

    #[test]
    fn faults_decodes_bits_correctly() {
        // SR = 0b00000110 → open_circuit (bit 1) + tc_low (bit 2)
        let mut spi = TestSpi::<8>::responding(&[0x00, 0b0000_0110]);
        let mut tc = Max31856::new(&mut spi);
        let f = tc.faults().unwrap();
        assert!(f.open_circuit);
        assert!(f.tc_low);
        assert!(!f.ovuv);
        assert!(f.any());
    }
}
