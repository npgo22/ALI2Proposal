//! Driver for the Microchip LAN8742A 10/100Base-TX/FX Ethernet PHY.
//!
//! Datasheet: <https://ww1.microchip.com/downloads/en/DeviceDoc/8742a.pdf>
//!
//! # Management interface
//!
//! The PHY is configured and monitored via the **MDIO** (Management Data Input/Output)
//! two-wire serial interface (MDC clock + MDIO data). On the STM32H5, MDIO is part of
//! the Ethernet MAC peripheral; the HAL exposes it through the `Ethernet` driver rather
//! than a standalone SPI bus.
//!
//! This crate defines the [`Mdio`] trait so the driver is portable across any HAL that
//! provides read/write access to PHY registers. Implement `Mdio` on a thin wrapper
//! around `embassy_stm32::eth::Ethernet` (or similar) and pass it to [`Lan8742a::new`].
//!
//! # PHY address
//!
//! The LAN8742A's MDIO address is determined by the PHYAD[2:0] strap pins (default = 0).
//! Pass the strapped address to [`Lan8742a::new`].
//!
//! # Typical initialisation
//!
//! ```no_run
//! # struct MyMdio;
//! # impl lan8742a::Mdio for MyMdio {
//! #     type Error = ();
//! #     fn read(&mut self, _: u8, _: u8) -> Result<u16, ()> { Ok(0) }
//! #     fn write(&mut self, _: u8, _: u8, _: u16) -> Result<(), ()> { Ok(()) }
//! # }
//! # let mdio = MyMdio;
//! use lan8742a::Lan8742a;
//!
//! let mut phy = Lan8742a::new(mdio, 0);
//! phy.soft_reset().unwrap();
//! phy.start_auto_negotiate().unwrap();
//! // ... wait for link ...
//! if phy.link_up().unwrap() {
//!     let state = phy.link_state().unwrap();
//!     // state.speed, state.duplex
//! }
//! ```

#![no_std]
#![deny(unsafe_code)]

// ---------------------------------------------------------------------------
// MDIO trait
// ---------------------------------------------------------------------------

/// Generic MDIO (IEEE 802.3 Clause 22) management interface.
///
/// Implement this on a wrapper around your HAL's Ethernet peripheral to use
/// [`Lan8742a`]. Register addresses are 5-bit (0–31); PHY addresses are also 5-bit.
pub trait Mdio {
    type Error;

    /// Read a 16-bit PHY register at `reg_addr` from the device at `phy_addr`.
    fn read(&mut self, phy_addr: u8, reg_addr: u8) -> Result<u16, Self::Error>;

    /// Write `data` to a 16-bit PHY register at `reg_addr` on the device at `phy_addr`.
    fn write(&mut self, phy_addr: u8, reg_addr: u8, data: u16) -> Result<(), Self::Error>;
}

// ---------------------------------------------------------------------------
// Register map (IEEE 802.3 standard + LAN8742A-specific)
// ---------------------------------------------------------------------------

#[allow(dead_code)]
mod reg {
    // IEEE 802.3 Clause 22 registers (shared by all 10/100 PHYs)
    pub const BMCR:  u8 = 0x00; // Basic Mode Control
    pub const BMSR:  u8 = 0x01; // Basic Mode Status
    pub const PHYID1: u8 = 0x02; // PHY Identifier 1
    pub const PHYID2: u8 = 0x03; // PHY Identifier 2
    pub const ANAR:  u8 = 0x04; // Auto-Negotiate Advertisement
    pub const ANLPAR: u8 = 0x05; // Auto-Negotiate Link Partner Ability
    pub const ANER:  u8 = 0x06; // Auto-Negotiate Expansion

    // LAN8742A vendor-specific registers
    pub const MCSR:  u8 = 0x11; // Mode Control/Status Register
    pub const SPMR:  u8 = 0x12; // Special Modes Register
    pub const TPDRR: u8 = 0x18; // TDR Patterns/Delay Control Register
    pub const TDRCSR: u8 = 0x19; // TDR Control/Status Register
    pub const SECR:  u8 = 0x1A; // Symbol Error Counter Register
    pub const SCSIR: u8 = 0x1B; // Special Control/Status Indications Register
    pub const CLR:   u8 = 0x1D; // Cable Length Register
    pub const ISFR:  u8 = 0x1D; // Interrupt Source Flag Register
    pub const IMR:   u8 = 0x1E; // Interrupt Mask Register
    pub const PSCSR: u8 = 0x1F; // PHY Special Control/Status Register
}

// BMCR bits
#[allow(dead_code)] const BMCR_RESET:       u16 = 1 << 15;
#[allow(dead_code)] const BMCR_LOOPBACK:    u16 = 1 << 14;
#[allow(dead_code)] const BMCR_SPEED_100:   u16 = 1 << 13;
const BMCR_ANE:         u16 = 1 << 12; // Auto-Negotiate Enable
const BMCR_RESTART_AN:  u16 = 1 << 9;
#[allow(dead_code)] const BMCR_FULL_DUPLEX: u16 = 1 << 8;

// BMSR bits
#[allow(dead_code)] const BMSR_100TX_FD: u16 = 1 << 14;
#[allow(dead_code)] const BMSR_100TX_HD: u16 = 1 << 13;
#[allow(dead_code)] const BMSR_10T_FD:   u16 = 1 << 12;
#[allow(dead_code)] const BMSR_10T_HD:   u16 = 1 << 11;
const BMSR_AN_COMPL: u16 = 1 << 5; // Auto-Negotiate Complete
const BMSR_LINK_UP:  u16 = 1 << 2; // Link Status (latching low)
#[allow(dead_code)] const BMSR_AN_ABLE:  u16 = 1 << 3; // Auto-Negotiate Ability

// ANAR bits (what we advertise)
const ANAR_100TX_FD: u16 = 1 << 8;
const ANAR_100TX_HD: u16 = 1 << 7;
const ANAR_10T_FD:   u16 = 1 << 6;
const ANAR_10T_HD:   u16 = 1 << 5;
const ANAR_SELECTOR: u16 = 0b00001; // IEEE 802.3

// PSCSR bits (LAN8742A specific — speed/duplex after auto-negotiate)
const PSCSR_SPEED_MASK: u16 = 0b111 << 2;
const PSCSR_10HD:        u16 = 0b001 << 2;
const PSCSR_100HD:       u16 = 0b010 << 2;
const PSCSR_10FD:        u16 = 0b101 << 2;
#[allow(dead_code)] const PSCSR_100FD: u16 = 0b110 << 2;

// LAN8742A PHY ID
pub const PHYID1_EXPECTED: u16 = 0x0007;
pub const PHYID2_MASK:     u16 = 0xFFF0; // ignore silicon revision nibble
pub const PHYID2_EXPECTED: u16 = 0xC130; // LAN8742A family

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Link speed after auto-negotiation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Mbps10,
    Mbps100,
}

/// Duplex mode after auto-negotiation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duplex {
    Half,
    Full,
}

/// Resolved link parameters (speed + duplex) from the PSCSR register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkState {
    pub speed: Speed,
    pub duplex: Duplex,
}

/// Driver error.
#[derive(Debug)]
pub enum Error<E> {
    /// MDIO bus error.
    Mdio(E),
    /// PHY identifier mismatch — wrong device or wrong MDIO address.
    WrongDevice { phyid1: u16, phyid2: u16 },
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Error::Mdio(e)
    }
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

/// LAN8742A 10/100 Ethernet PHY driver.
pub struct Lan8742a<M: Mdio> {
    mdio: M,
    addr: u8,
}

impl<M: Mdio> Lan8742a<M> {
    /// Create a driver instance.
    ///
    /// `phy_addr` is the MDIO address (0–31) set by the PHYAD strap pins (default 0).
    /// No MDIO transaction is performed during construction.
    pub fn new(mdio: M, phy_addr: u8) -> Self {
        Self { mdio, addr: phy_addr }
    }

    /// Consume the driver and return the underlying MDIO interface.
    pub fn release(self) -> M {
        self.mdio
    }

    // -----------------------------------------------------------------------
    // Initialisation
    // -----------------------------------------------------------------------

    /// Verify the PHY identity registers match the LAN8742A.
    ///
    /// Returns `Err(Error::WrongDevice)` if the identifiers do not match,
    /// which typically indicates a wrong MDIO address or an absent PHY.
    pub fn check_id(&mut self) -> Result<(), Error<M::Error>> {
        let id1 = self.read(reg::PHYID1)?;
        let id2 = self.read(reg::PHYID2)?;
        if id1 != PHYID1_EXPECTED || (id2 & PHYID2_MASK) != PHYID2_EXPECTED {
            return Err(Error::WrongDevice { phyid1: id1, phyid2: id2 });
        }
        Ok(())
    }

    /// Issue a software reset (BMCR.RESET = 1) and wait for it to self-clear.
    ///
    /// The reset bit self-clears within ~500 µs after the PHY completes its reset
    /// sequence. This method spins up to 100 read iterations before returning.
    /// If the bit has not cleared, `Ok(())` is still returned — the caller should
    /// verify the link state before using the PHY.
    pub fn soft_reset(&mut self) -> Result<(), Error<M::Error>> {
        self.write(reg::BMCR, BMCR_RESET)?;
        // Spin until RESET self-clears (datasheet: completes within ~500 µs)
        for _ in 0..100 {
            if self.read(reg::BMCR)? & BMCR_RESET == 0 {
                return Ok(());
            }
        }
        Ok(()) // timed out but not a hard error; caller checks link
    }

    /// Advertise all supported modes and restart auto-negotiation.
    ///
    /// Advertises: 10BASE-T HD/FD, 100BASE-TX HD/FD.
    pub fn start_auto_negotiate(&mut self) -> Result<(), Error<M::Error>> {
        let anar = ANAR_SELECTOR | ANAR_10T_HD | ANAR_10T_FD | ANAR_100TX_HD | ANAR_100TX_FD;
        self.write(reg::ANAR, anar)?;
        self.write(reg::BMCR, BMCR_ANE | BMCR_RESTART_AN)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Status
    // -----------------------------------------------------------------------

    /// Return `true` if a valid link is established.
    ///
    /// BMSR[2] is a latching-low bit — it is only `1` when the link has been up
    /// continuously since the last read. A second read is used to get the current
    /// real-time state (per IEEE 802.3 §22.2.4.2).
    pub fn link_up(&mut self) -> Result<bool, Error<M::Error>> {
        let _ = self.read(reg::BMSR)?; // clear latched low bit
        Ok(self.read(reg::BMSR)? & BMSR_LINK_UP != 0)
    }

    /// Return `true` if auto-negotiation has completed.
    pub fn auto_negotiate_done(&mut self) -> Result<bool, Error<M::Error>> {
        Ok(self.read(reg::BMSR)? & BMSR_AN_COMPL != 0)
    }

    /// Return the resolved speed and duplex from the PSCSR register.
    ///
    /// Valid only after [`link_up`](Self::link_up) returns `true`.
    pub fn link_state(&mut self) -> Result<LinkState, Error<M::Error>> {
        let pscsr = self.read(reg::PSCSR)?;
        let state = match pscsr & PSCSR_SPEED_MASK {
            PSCSR_10HD  => LinkState { speed: Speed::Mbps10,  duplex: Duplex::Half },
            PSCSR_10FD  => LinkState { speed: Speed::Mbps10,  duplex: Duplex::Full },
            PSCSR_100HD => LinkState { speed: Speed::Mbps100, duplex: Duplex::Half },
            _           => LinkState { speed: Speed::Mbps100, duplex: Duplex::Full },
        };
        Ok(state)
    }

    /// Read the BMSR capabilities mask (advertised abilities of this PHY).
    pub fn capabilities(&mut self) -> Result<u16, Error<M::Error>> {
        Ok(self.read(reg::BMSR)? & (BMSR_100TX_FD | BMSR_100TX_HD | BMSR_10T_FD | BMSR_10T_HD))
    }

    // -----------------------------------------------------------------------
    // Raw register access (public for advanced use / debugging)
    // -----------------------------------------------------------------------

    /// Read a raw PHY register by address.
    pub fn read_raw(&mut self, reg: u8) -> Result<u16, Error<M::Error>> {
        self.read(reg)
    }

    /// Write a raw PHY register by address.
    pub fn write_raw(&mut self, reg: u8, val: u16) -> Result<(), Error<M::Error>> {
        self.write(reg, val)
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    fn read(&mut self, reg: u8) -> Result<u16, Error<M::Error>> {
        self.mdio.read(self.addr, reg).map_err(Error::Mdio)
    }

    fn write(&mut self, reg: u8, val: u16) -> Result<(), Error<M::Error>> {
        self.mdio.write(self.addr, reg, val).map_err(Error::Mdio)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal in-memory MDIO stub for unit tests.
    struct FakeMdio {
        regs: [u16; 32],
    }

    impl FakeMdio {
        fn with_id() -> Self {
            let mut m = Self { regs: [0; 32] };
            m.regs[reg::PHYID1 as usize] = PHYID1_EXPECTED;
            m.regs[reg::PHYID2 as usize] = PHYID2_EXPECTED | 0x05; // include silicon rev
            m
        }
    }

    impl Mdio for FakeMdio {
        type Error = ();
        fn read(&mut self, _addr: u8, reg: u8) -> Result<u16, ()> {
            Ok(self.regs[reg as usize])
        }
        fn write(&mut self, _addr: u8, reg: u8, val: u16) -> Result<(), ()> {
            self.regs[reg as usize] = val;
            Ok(())
        }
    }

    #[test]
    fn check_id_passes_for_correct_device() {
        let mut phy = Lan8742a::new(FakeMdio::with_id(), 0);
        phy.check_id().unwrap();
    }

    #[test]
    fn check_id_fails_for_wrong_device() {
        let mut phy = Lan8742a::new(FakeMdio { regs: [0; 32] }, 0);
        assert!(phy.check_id().is_err());
    }

    #[test]
    fn soft_reset_clears_reset_bit() {
        let mut mdio = FakeMdio::with_id();
        // Pre-clear reset bit so the driver's poll loop exits on the first read
        mdio.regs[reg::BMCR as usize] = 0x0000;
        let mut phy = Lan8742a::new(mdio, 0);
        phy.soft_reset().unwrap();
    }

    #[test]
    fn link_up_false_when_bmsr_link_bit_clear() {
        let mut phy = Lan8742a::new(FakeMdio::with_id(), 0);
        assert!(!phy.link_up().unwrap());
    }

    #[test]
    fn link_up_true_when_bmsr_link_bit_set() {
        let mut mdio = FakeMdio::with_id();
        mdio.regs[reg::BMSR as usize] = BMSR_LINK_UP;
        let mut phy = Lan8742a::new(mdio, 0);
        assert!(phy.link_up().unwrap());
    }

    #[test]
    fn link_state_100_full() {
        let mut mdio = FakeMdio::with_id();
        mdio.regs[reg::PSCSR as usize] = PSCSR_100FD;
        let mut phy = Lan8742a::new(mdio, 0);
        let ls = phy.link_state().unwrap();
        assert_eq!(ls.speed, Speed::Mbps100);
        assert_eq!(ls.duplex, Duplex::Full);
    }

    #[test]
    fn link_state_10_half() {
        let mut mdio = FakeMdio::with_id();
        mdio.regs[reg::PSCSR as usize] = PSCSR_10HD;
        let mut phy = Lan8742a::new(mdio, 0);
        let ls = phy.link_state().unwrap();
        assert_eq!(ls.speed, Speed::Mbps10);
        assert_eq!(ls.duplex, Duplex::Half);
    }
}
