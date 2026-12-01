//! **The counter frequency page**: how many counter ticks make a second, on the architectures with
//! no register that says so (aarch64 reads `CNTFRQ_EL0` and maps no page). The kernel learns the
//! rate once at boot and writes the page once before mapping it read-only into every process, so no
//! seqlock is needed; a child space's page is written by its parent. This crate is the page's one
//! definition for every writer and reader.
//!
//! Both halves apply the plausible band: [`build_page`] refuses a rate outside it, and
//! [`CounterFrequencyPage::read`] never answers one. A writer with no believable rate writes
//! [`UNKNOWN_RATE_PAGE`], which reads as [`ReadError::Unknown`].
//!
//! # Identity
//!
//! The page's identity is frozen: [`MAGIC`] is the bytes `TIMEBAS1`, [`VERSION`] is 1.0 and
//! [`INTERFACE_ID`] is 9. So is its layout: [`PAGE_CONTENT_BYTES`] is 16, the magic at offset 0
//! and the rate as a little-endian `u64` at offset 8, at [`PAGE_VIRTUAL_ADDRESS_X86_64`]
//! (`0x0000_7000_0000_0000`) on `x86_64` and [`PAGE_VIRTUAL_ADDRESS_RISCV64`]
//! (`0x0000_0038_0000_0000`) on `riscv64`. The id stays 9 for good. A layout break ships as a new
//! magic and a new version together, never a new id, and a retired value is never reused.
//!
//! # Examples
//!
//! The writer builds the page, and a reader decodes the same sixteen bytes:
//!
//! ```
//! use counter_frequency_contract::{CounterFrequencyPage, ReadError, UNKNOWN_RATE_PAGE, build_page};
//!
//! let page = build_page(62_500_000).unwrap();
//! assert_eq!(CounterFrequencyPage::read(&page).unwrap().get(), 62_500_000);
//!
//! assert!(build_page(0).is_err()); // a rate nobody measured is never written as a rate
//! assert_eq!(CounterFrequencyPage::read(&UNKNOWN_RATE_PAGE), Err(ReadError::Unknown));
//! ```
//!
//! # BUGS
//!
//! - The page carries one number for the life of a process, so the contract cannot express a
//!   counter whose rate changes after the page is written. The writer establishes that its counter
//!   keeps one rate before it writes the number.
//! - A process with no mapping at the fixed address faults when it reads the page, by design.
//! - The rate is read once per process, so a later, better number cannot reach it.

#![cfg_attr(not(test), no_std)]

use core::num::NonZeroU64;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExample;

/// The page's first eight bytes: an assembled page from an unrecognized or zeroed frame. Eight
/// ASCII bytes with no padding, the last of them the version's digit.
pub const MAGIC: [u8; 8] = *b"TIMEBAS1";

/// This interface's version, 1.0: the breaking part in bits 31 to 16, the additions part in bits 15
/// to 0, held at zero, so any change a peer can see raises the breaking part. It covers every
/// number a second party compiles in: the 16-byte page and [`MAGIC`], the plausible band
/// ([`MINIMUM_PLAUSIBLE_HERTZ`], [`MAXIMUM_PLAUSIBLE_HERTZ`]) and both addresses
/// ([`PAGE_VIRTUAL_ADDRESS_X86_64`], [`PAGE_VIRTUAL_ADDRESS_RISCV64`]). `VERSION` rides on no
/// page, only in the pair a program declares. The magic's last digit is the breaking part, and a
/// reader's check is the magic itself: a break raises both in one change, and the changelog records
/// it.
pub const VERSION: u32 = 1 << 16;

// The magic's digit is the breaking part.
const _: () = assert!((MAGIC[7] - b'0') as u32 == VERSION >> 16);

/// This interface's identity in a program's `INTERFACES` note, the section the
/// [`interfaces_note`](https://github.com/partsfoundry/interfaces_note) crate defines: 9, naming
/// the counter-frequency page. The number is this interface's for good: no other interface takes
/// it, and a format change is a new version, never a new number. The project that links these
/// crates keeps the table of numbers and holds it to that rule. A program declares the pair of this
/// id and [`VERSION`].
pub const INTERFACE_ID: u64 = 9;

/// **The slowest counter this crate believes**, 100 kilohertz. Far below anything real, because a
/// false refusal on somebody's silicon turns a machine that would have run into one that will not
/// boot: the `VisionFive` 2's 4 megahertz `time` register is the slowest counter met so far, and
/// 100 kilohertz sits above the 32.768 kilohertz watch crystal on purpose. Anything under it is a
/// failed measurement, not a slow part.
pub const MINIMUM_PLAUSIBLE_HERTZ: u64 = 100_000;

/// **The fastest counter this crate believes**, 100 gigahertz, and the same reasoning as
/// [`MINIMUM_PLAUSIBLE_HERTZ`] read from the other end. No part ticks a counter at 100 gigahertz
/// and none will for a long time (the fastest met so far is a few gigahertz), so a number above
/// this came from a division that went the wrong way or a register that was never written. Generous
/// by two orders of magnitude on purpose: this band exists to catch nonsense, not to police
/// hardware.
pub const MAXIMUM_PLAUSIBLE_HERTZ: u64 = 100_000_000_000;

/// Is `hertz` a rate a real machine could plausibly have? See [`MINIMUM_PLAUSIBLE_HERTZ`] and
/// [`MAXIMUM_PLAUSIBLE_HERTZ`] for where the bounds come from and why they are so wide.
///
/// One definition rather than three: a band copied into each architecture's timer drifts, so every
/// architecture's boot path calls this where it first learns its number. [`build_page`] and
/// [`CounterFrequencyPage::read`] call it too.
///
/// # Examples
///
/// ```
/// use counter_frequency_contract::is_plausible;
///
/// assert!(is_plausible(4_000_000)); // the VisionFive 2's `time` register
/// assert!(is_plausible(62_500_000)); // QEMU's aarch64 virtual counter under TCG
/// assert!(!is_plausible(0)); // firmware never wrote it
/// assert!(!is_plausible(1)); // firmware wrote nonsense, below the slowest believable counter
/// ```
#[must_use]
pub const fn is_plausible(hertz: u64) -> bool {
    hertz >= MINIMUM_PLAUSIBLE_HERTZ && hertz <= MAXIMUM_PLAUSIBLE_HERTZ
}

const MAGIC_OFFSET_BYTES: usize = 0;
const HERTZ_OFFSET_BYTES: usize = MAGIC_OFFSET_BYTES + 8;

/// **The size of the page's content** in bytes: the magic, then one little-endian `u64`. This is
/// not a page size. The mapped page is one whole frame (4096 bytes), and this is how much of it
/// carries data; the rest is zeroes.
pub const PAGE_CONTENT_BYTES: usize = HERTZ_OFFSET_BYTES + 8;

/// **The page of an unknown rate**: sixteen zero bytes, which is also what a frame nobody wrote
/// holds. A writer that has no believable rate puts this in the frame instead of a guess, and
/// [`CounterFrequencyPage::read`] answers [`ReadError::Unknown`] for it.
pub const UNKNOWN_RATE_PAGE: [u8; PAGE_CONTENT_BYTES] = [0; PAGE_CONTENT_BYTES];

/// **The fixed virtual address the kernel maps this page at in every `x86_64` process**. It sits at
/// seven-eighths of `x86_64`'s low half, far above every band a program's own address space uses,
/// because the page is mapped into every process unconditionally. Every target defines it, so a
/// tool built for one architecture can place the page for another.
pub const PAGE_VIRTUAL_ADDRESS_X86_64: u64 = 0x0000_7000_0000_0000;

/// **The fixed virtual address the kernel maps this page at in every `riscv64` process**. Sv39's
/// low half ends at `0x40_0000_0000`, where the `x86_64` value is not addressable, and
/// `0x38_0000_0000` is seven-eighths of that ceiling: the rule the `x86_64` address follows, one
/// address width down. It lies 224 GiB in, with 8 GiB of headroom below the boundary and every
/// other user address a program is handed (the highest is a 2 GiB code-model ceiling, below which
/// the whole map lies) more than two hundred gigabytes below it. Every target defines it.
pub const PAGE_VIRTUAL_ADDRESS_RISCV64: u64 = 0x0000_0038_0000_0000;

/// **The fixed virtual address of the page on the build target**:
/// [`PAGE_VIRTUAL_ADDRESS_X86_64`] or [`PAGE_VIRTUAL_ADDRESS_RISCV64`]. It exists only on the two
/// architectures that map the page; aarch64 reads `CNTFRQ_EL0` and has no such address.
#[cfg(target_arch = "x86_64")]
pub const PAGE_VIRTUAL_ADDRESS: u64 = PAGE_VIRTUAL_ADDRESS_X86_64;

/// **The fixed virtual address of the page on the build target**:
/// [`PAGE_VIRTUAL_ADDRESS_X86_64`] or [`PAGE_VIRTUAL_ADDRESS_RISCV64`]. It exists only on the two
/// architectures that map the page; aarch64 reads `CNTFRQ_EL0` and has no such address.
#[cfg(target_arch = "riscv64")]
pub const PAGE_VIRTUAL_ADDRESS: u64 = PAGE_VIRTUAL_ADDRESS_RISCV64;

/// Build a counter frequency page's bytes for `hertz`, the counter's rate in hertz. The writer puts
/// the result into a fresh frame before mapping it read-only into any process; nothing else ever
/// constructs one of these. A writer with no believable rate writes [`UNKNOWN_RATE_PAGE`] instead.
///
/// # Errors
///
/// [`BuildPageError::OutsideBand`] when `hertz` fails [`is_plausible`]: a page never carries a rate
/// that its reader would refuse.
///
/// # Examples
///
/// ```
/// use counter_frequency_contract::{BuildPageError, CounterFrequencyPage, build_page};
///
/// let bytes = build_page(1_000_000_000).unwrap();
/// assert_eq!(CounterFrequencyPage::read(&bytes).unwrap().get(), 1_000_000_000);
/// assert!(matches!(build_page(1), Err(BuildPageError::OutsideBand { hertz: 1, .. })));
/// ```
pub const fn build_page(hertz: u64) -> Result<[u8; PAGE_CONTENT_BYTES], BuildPageError> {
    if !is_plausible(hertz) {
        return Err(BuildPageError::OutsideBand { hertz });
    }
    let mut page = [0u8; PAGE_CONTENT_BYTES];
    let (magic, rate) = page.split_at_mut(HERTZ_OFFSET_BYTES);
    magic.copy_from_slice(&MAGIC);
    rate.copy_from_slice(&hertz.to_le_bytes());
    Ok(page)
}

/// Why [`build_page`] refused a rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BuildPageError {
    /// The rate is outside the band [`is_plausible`] accepts: a failed measurement, which the
    /// writer reports as [`UNKNOWN_RATE_PAGE`] instead.
    #[non_exhaustive]
    OutsideBand {
        /// The refused rate, in hertz.
        hertz: u64,
    },
}

impl core::fmt::Display for BuildPageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            BuildPageError::OutsideBand { hertz } => write!(
                f,
                "{hertz} hertz is outside the plausible band of {MINIMUM_PLAUSIBLE_HERTZ} to \
                 {MAXIMUM_PLAUSIBLE_HERTZ} hertz"
            ),
        }
    }
}

impl core::error::Error for BuildPageError {}

/// Why [`CounterFrequencyPage::read`] gave no rate. Each refusal points at a different cause, so a
/// reader can tell a kernel that does not know the rate from a kernel with a newer layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadError {
    /// The page does not start with [`MAGIC`] or with a counter frequency magic of another
    /// version: the page of an unknown rate ([`UNKNOWN_RATE_PAGE`]), a frame nobody wrote, or a
    /// page of another kind.
    Unknown,
    /// The page starts with a counter frequency magic whose version digit is `digit`, not the
    /// digit of this build's [`VERSION`]: a page from a writer of another layout, which this build
    /// cannot read.
    #[non_exhaustive]
    OtherVersion {
        /// The digit the page's magic ends with.
        digit: u8,
    },
    /// The page carries the magic and a rate outside the band [`is_plausible`] accepts, which no
    /// writer that uses [`build_page`] produces.
    #[non_exhaustive]
    OutsideBand {
        /// The rate the page carries, in hertz.
        hertz: u64,
    },
}

impl core::fmt::Display for ReadError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ReadError::Unknown => f.write_str("the page does not carry a counter frequency"),
            ReadError::OtherVersion { digit } => write!(
                f,
                "the page is a counter frequency page of version digit {}, not {}",
                *digit as char, MAGIC[7] as char
            ),
            ReadError::OutsideBand { hertz } => write!(
                f,
                "the page carries {hertz} hertz, outside the plausible band of \
                 {MINIMUM_PLAUSIBLE_HERTZ} to {MAXIMUM_PLAUSIBLE_HERTZ} hertz"
            ),
        }
    }
}

impl core::error::Error for ReadError {}

/// Nanoseconds in a second, the unit [`TickScale`] converts ticks into.
const NANOSECONDS_PER_SECOND: u128 = 1_000_000_000;

/// **A multiplier and a shift that turn counter ticks into nanoseconds** without a division:
/// `nanoseconds = (ticks * multiplier) >> shift`, the product taken in 128 bits so it never
/// overflows. A reader computes it once from the page's rate and then converts each reading with
/// one multiplication, the shape Linux's `clocks_calc_mult_shift` gives its clock sources.
///
/// The shift is the largest, up to 63, that keeps the multiplier in a `u64`, so a conversion is
/// never above the exact quotient and never more than two nanoseconds below it.
///
/// # Examples
///
/// ```
/// use counter_frequency_contract::TickScale;
///
/// let scale = TickScale::for_hertz(62_500_000).unwrap(); // a 16-nanosecond tick
/// assert_eq!(scale.nanoseconds(3), 48);
/// assert_eq!(scale.nanoseconds(62_500_000), 1_000_000_000);
/// assert_eq!(TickScale::for_hertz(0), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TickScale {
    multiplier: u64,
    shift: u32,
}

impl TickScale {
    /// The scale for a counter that ticks `hertz` times a second, or `None` for a rate of zero.
    /// Any other rate has one, so the reader applies [`is_plausible`] first if the rate came from a
    /// page.
    #[must_use]
    pub const fn for_hertz(hertz: u64) -> Option<Self> {
        if hertz == 0 {
            return None;
        }
        // The quotient at the largest shift, below 2^93 since a billion is below 2^30. Each smaller
        // shift is that quotient shifted right, exactly, because a floor of a floor by a power of
        // two is the floor of the whole. Drop just enough bits to fit a `u64`.
        let widest = (NANOSECONDS_PER_SECOND << 63) / hertz as u128;
        let excess = (u128::BITS - widest.leading_zeros()).saturating_sub(u64::BITS);
        Some(TickScale {
            multiplier: (widest >> excess) as u64,
            shift: 63 - excess,
        })
    }

    /// The multiplier: nanoseconds per tick, scaled up by two to the power of [`shift`](Self::shift).
    #[must_use]
    pub const fn multiplier(&self) -> u64 {
        self.multiplier
    }

    /// The shift: how many bits the product of ticks and [`multiplier`](Self::multiplier) drops.
    #[must_use]
    pub const fn shift(&self) -> u32 {
        self.shift
    }

    /// `ticks` counter ticks in nanoseconds, rounded down, saturating at `u64::MAX`.
    #[must_use]
    pub const fn nanoseconds(&self, ticks: u64) -> u64 {
        let nanoseconds = (ticks as u128 * self.multiplier as u128) >> self.shift;
        if nanoseconds >> u64::BITS == 0 {
            nanoseconds as u64
        } else {
            u64::MAX
        }
    }
}

/// **The counter frequency page**, as seen through one process's read-only mapping of it at its
/// fixed address. Its `Debug` prints the rate the page answers, and two pages are equal when they
/// hold the same sixteen bytes.
#[derive(Clone, Copy)]
pub struct CounterFrequencyPage {
    base: *const [u8; PAGE_CONTENT_BYTES],
}

// SAFETY: the page has one writer (the kernel, before the page is ever mapped into a second
// address space) and every reader after that sees only immutable bytes, so there is no mutable
// aliasing across the `Send`/`Sync` boundary to protect against.
unsafe impl Send for CounterFrequencyPage {}
// SAFETY: as `Send` above.
unsafe impl Sync for CounterFrequencyPage {}

impl CounterFrequencyPage {
    /// Name the counter frequency page mapped at `page`. A caller that already holds the bytes
    /// calls [`read`](Self::read) instead, which needs no `unsafe`.
    ///
    /// # Safety
    ///
    /// `page` must point to [`PAGE_CONTENT_BYTES`] mapped bytes (a page [`build_page`] wrote, or
    /// [`UNKNOWN_RATE_PAGE`]), and they must stay mapped and unwritten by this process for as long
    /// as this value is used. The kernel maps exactly such a page, read-only, at
    /// [`PAGE_VIRTUAL_ADDRESS_X86_64`] in every `x86_64` process and at
    /// [`PAGE_VIRTUAL_ADDRESS_RISCV64`] in every `riscv64` process; see the crate's own `BUGS`
    /// section for a process with no such mapping.
    ///
    /// # Examples
    ///
    /// A process reads the page its kernel mapped:
    ///
    /// ```no_run
    /// # #[cfg(any(target_arch = "x86_64", target_arch = "riscv64"))] {
    /// use counter_frequency_contract::{CounterFrequencyPage, PAGE_VIRTUAL_ADDRESS};
    ///
    /// let address = core::ptr::with_exposed_provenance(PAGE_VIRTUAL_ADDRESS as usize);
    /// // SAFETY: the kernel maps the page read-only at this address for the process's whole life.
    /// let page = unsafe { CounterFrequencyPage::new(address) };
    /// let hertz = page.hertz().expect("the kernel measured the counter");
    /// # let _ = hertz; }
    /// ```
    #[must_use]
    pub const unsafe fn new(page: *const [u8; PAGE_CONTENT_BYTES]) -> Self {
        CounterFrequencyPage { base: page }
    }

    /// # Safety
    ///
    /// Upheld by [`new`](Self::new)'s contract: `base` names `PAGE_CONTENT_BYTES` mapped, stable
    /// bytes.
    const fn bytes(&self) -> &[u8; PAGE_CONTENT_BYTES] {
        // SAFETY: `new`'s contract.
        unsafe { &*self.base }
    }

    /// **Decode a page's sixteen bytes** into the counter's rate in hertz, which is inside the
    /// plausible band and so never zero. Never a fabricated default: a writer that does not know
    /// the rate writes [`UNKNOWN_RATE_PAGE`].
    ///
    /// # Errors
    ///
    /// [`ReadError::Unknown`] when the bytes do not start with a counter frequency magic,
    /// [`ReadError::OtherVersion`] for a counter frequency magic with another version digit, and
    /// [`ReadError::OutsideBand`] for a rate that fails [`is_plausible`].
    ///
    /// # Examples
    ///
    /// ```
    /// use counter_frequency_contract::{CounterFrequencyPage, ReadError, UNKNOWN_RATE_PAGE};
    ///
    /// assert_eq!(CounterFrequencyPage::read(&UNKNOWN_RATE_PAGE), Err(ReadError::Unknown));
    /// let newer = *b"TIMEBAS2\0\0\0\0\0\0\0\0";
    /// assert!(matches!(
    ///     CounterFrequencyPage::read(&newer),
    ///     Err(ReadError::OtherVersion { digit: b'2', .. })
    /// ));
    /// ```
    pub const fn read(bytes: &[u8; PAGE_CONTENT_BYTES]) -> Result<NonZeroU64, ReadError> {
        let (head, rate) = bytes.split_at(HERTZ_OFFSET_BYTES);
        let mut magic = [0u8; 8];
        magic.copy_from_slice(head);
        let magic = u64::from_le_bytes(magic);
        let expected = u64::from_le_bytes(MAGIC);
        if magic != expected {
            // The first seven bytes name this page; only the version digit differs.
            if magic << 8 == expected << 8 {
                return Err(ReadError::OtherVersion { digit: head[7] });
            }
            return Err(ReadError::Unknown);
        }
        let mut raw = [0u8; 8];
        raw.copy_from_slice(rate);
        let hertz = u64::from_le_bytes(raw);
        match NonZeroU64::new(hertz) {
            Some(rate) if is_plausible(hertz) => Ok(rate),
            _ => Err(ReadError::OutsideBand { hertz }),
        }
    }

    /// The counter's rate in hertz, read from the mapped page: [`read`](Self::read) over its
    /// sixteen bytes.
    ///
    /// # Errors
    ///
    /// As [`read`](Self::read).
    pub const fn hertz(&self) -> Result<NonZeroU64, ReadError> {
        Self::read(self.bytes())
    }
}

impl core::fmt::Debug for CounterFrequencyPage {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CounterFrequencyPage")
            .field("hertz", &self.hertz())
            .finish()
    }
}

impl PartialEq for CounterFrequencyPage {
    fn eq(&self, other: &Self) -> bool {
        self.bytes() == other.bytes()
    }
}

impl Eq for CounterFrequencyPage {}

#[cfg(test)]
mod tests {
    use super::*;

    /// `buffer` read as a mapped [`CounterFrequencyPage`] for the length of `f`, and the one place
    /// these tests argue `CounterFrequencyPage::new`'s contract. The page is lent to `f` by
    /// reference; a test that copied it out would break the argument, and none does.
    fn with_page<R>(
        buffer: &[u8; PAGE_CONTENT_BYTES],
        f: impl FnOnce(&CounterFrequencyPage) -> R,
    ) -> R {
        // SAFETY: `buffer` is live and sized for the page by its type, and borrowed for the whole
        // call, so it outlives every use of the page inside `f`.
        f(&unsafe { CounterFrequencyPage::new(buffer) })
    }

    fn rate(hertz: u64) -> Result<NonZeroU64, ReadError> {
        Ok(NonZeroU64::new(hertz).unwrap())
    }

    /// The round trip: build a page for a real-looking rate, read it back through a pointer the
    /// way a mapped frame would be named, and through the safe decoder.
    #[test]
    fn a_built_page_round_trips_its_rate() {
        let bytes = build_page(2_400_000_000).unwrap();
        assert_eq!(CounterFrequencyPage::read(&bytes), rate(2_400_000_000));
        with_page(&bytes, |page| {
            assert_eq!(page.hertz(), rate(2_400_000_000));
        });
    }

    /// The page of an unknown rate is a zeroed frame, and it reads as unknown, not as a fabricated
    /// 0 hertz or a stale value.
    #[test]
    fn the_unknown_rate_page_reads_as_unknown() {
        assert_eq!(UNKNOWN_RATE_PAGE, [0; PAGE_CONTENT_BYTES]);
        with_page(&UNKNOWN_RATE_PAGE, |page| {
            assert_eq!(page.hertz(), Err(ReadError::Unknown));
        });
    }

    /// An unrecognized magic refuses the rate even when the bytes after it look plausible: the
    /// magic check runs first. Each of the first seven bytes is checked on its own.
    #[test]
    fn an_unrecognized_magic_reads_as_unknown() {
        for index in 0..7 {
            let mut bytes = build_page(1_000_000_000).unwrap();
            bytes[MAGIC_OFFSET_BYTES + index] ^= 0x20;
            assert_eq!(
                CounterFrequencyPage::read(&bytes),
                Err(ReadError::Unknown),
                "byte {index}"
            );
        }
    }

    /// A magic that differs only in its version digit is a page of another layout, and the reader
    /// says which digit it found rather than calling it unknown.
    #[test]
    fn another_version_digit_is_its_own_refusal() {
        let mut bytes = build_page(1_000_000_000).unwrap();
        bytes[7] = b'2';
        assert_eq!(
            CounterFrequencyPage::read(&bytes),
            Err(ReadError::OtherVersion { digit: b'2' })
        );
    }

    /// The band accepts every rate real machines have and refuses the two shapes of a failed
    /// measurement: a register firmware never wrote, and a register firmware wrote nonsense into.
    /// The real rates are pinned by value so that a later reader narrowing the band for tidiness
    /// fails here rather than on somebody's board.
    #[test]
    fn the_band_accepts_real_rates_and_refuses_nonsense() {
        for hertz in [
            4_000_000,     // the VisionFive 2's `time` register
            10_000_000,    // QEMU virt, riscv64
            62_500_000,    // QEMU virt, aarch64 under TCG
            24_000_000,    // a common ARM board crystal
            3_000_000_000, // a TSC
        ] {
            assert!(
                is_plausible(hertz),
                "{hertz} hertz is a rate a real machine has"
            );
        }
        for hertz in [0, 1, 1_000, u64::MAX] {
            assert!(
                !is_plausible(hertz),
                "{hertz} hertz is a measurement that failed"
            );
        }
    }

    /// Both halves apply the band, and both ends of it: the writer refuses to build a page for a
    /// rate outside it, and the reader refuses a page that carries one. The band's own edges are
    /// inside it.
    #[test]
    fn neither_half_accepts_a_rate_outside_the_band() {
        for hertz in [
            0,
            1,
            MINIMUM_PLAUSIBLE_HERTZ - 1,
            MAXIMUM_PLAUSIBLE_HERTZ + 1,
            u64::MAX,
        ] {
            assert_eq!(
                build_page(hertz),
                Err(BuildPageError::OutsideBand { hertz })
            );
            let mut bytes = MAGIC.to_vec();
            bytes.extend_from_slice(&hertz.to_le_bytes());
            let bytes: [u8; PAGE_CONTENT_BYTES] = bytes.try_into().unwrap();
            assert_eq!(
                CounterFrequencyPage::read(&bytes),
                Err(ReadError::OutsideBand { hertz })
            );
        }
        for hertz in [MINIMUM_PLAUSIBLE_HERTZ, MAXIMUM_PLAUSIBLE_HERTZ] {
            let bytes = build_page(hertz).unwrap();
            assert_eq!(CounterFrequencyPage::read(&bytes), rate(hertz));
        }
    }

    /// Each refusal says what went wrong in words, with the numbers it carries.
    #[test]
    fn each_refusal_reads_as_a_sentence() {
        assert_eq!(
            BuildPageError::OutsideBand { hertz: 7 }.to_string(),
            "7 hertz is outside the plausible band of 100000 to 100000000000 hertz"
        );
        assert_eq!(
            ReadError::Unknown.to_string(),
            "the page does not carry a counter frequency"
        );
        assert_eq!(
            ReadError::OtherVersion { digit: b'2' }.to_string(),
            "the page is a counter frequency page of version digit 2, not 1"
        );
        assert_eq!(
            ReadError::OutsideBand { hertz: 7 }.to_string(),
            "the page carries 7 hertz, outside the plausible band of 100000 to 100000000000 hertz"
        );
    }

    /// `Debug` prints what the page answers, not where it is mapped, and two pages are equal
    /// exactly when they hold the same bytes, wherever each lives.
    #[test]
    fn a_page_prints_its_rate_and_compares_by_content() {
        let first = build_page(62_500_000).unwrap();
        let second = first;
        let other = build_page(10_000_000).unwrap();
        with_page(&first, |a| {
            assert_eq!(
                format!("{a:?}"),
                "CounterFrequencyPage { hertz: Ok(62500000) }"
            );
            with_page(&second, |b| assert_eq!(a, b));
            with_page(&other, |c| assert_ne!(a, c));
        });
    }

    /// The scale's conversion is never above the exact quotient and never more than two
    /// nanoseconds below it, across the band and at both ends of the tick range.
    #[test]
    fn a_tick_scale_converts_within_a_nanosecond_or_two() {
        for hertz in [
            1,
            3,
            MINIMUM_PLAUSIBLE_HERTZ,
            4_000_000,
            10_000_000,
            24_000_000,
            62_500_000,
            1_000_000_000,
            2_400_000_001,
            MAXIMUM_PLAUSIBLE_HERTZ,
            u64::MAX,
        ] {
            let scale = TickScale::for_hertz(hertz).unwrap();
            assert!(
                scale.multiplier() > u64::MAX / 2 || scale.shift() == 63,
                "{hertz} hertz: the shift is the largest that fits"
            );
            for ticks in [0, 1, 7, hertz, hertz.saturating_mul(3600), u64::MAX / 3] {
                let exact = u128::from(ticks) * NANOSECONDS_PER_SECOND / u128::from(hertz);
                let exact = u64::try_from(exact).unwrap_or(u64::MAX);
                let got = scale.nanoseconds(ticks);
                assert!(
                    got <= exact,
                    "{ticks} ticks at {hertz} hertz: {got} > {exact}"
                );
                assert!(
                    exact - got <= 2 || exact == u64::MAX,
                    "{ticks} ticks at {hertz} hertz: {got} against {exact}"
                );
            }
        }
        assert_eq!(TickScale::for_hertz(0), None);
    }

    /// The exact values for two rates, so that a scale that converts correctly by another
    /// multiplier and shift pair is still caught, and a result past `u64::MAX` saturates.
    #[test]
    fn a_tick_scale_keeps_its_exact_values() {
        let gigahertz = TickScale::for_hertz(1_000_000_000).unwrap();
        assert_eq!((gigahertz.multiplier(), gigahertz.shift()), (1 << 63, 63));
        assert_eq!(gigahertz.nanoseconds(u64::MAX), u64::MAX);
        let one = TickScale::for_hertz(1).unwrap();
        assert_eq!(one.shift(), 34);
        assert_eq!(one.multiplier(), 1_000_000_000 << 34);
        assert_eq!(one.nanoseconds(5), 5_000_000_000);
        assert_eq!(one.nanoseconds(u64::MAX), u64::MAX);
        assert_eq!(
            one.nanoseconds(u64::MAX / 1_000_000_000),
            u64::MAX / 1_000_000_000 * 1_000_000_000
        );
    }

    /// The layout constants do not overlap and the page fits in one frame, pinned so a mutant
    /// swapping an offset is caught here rather than by a torn read on real hardware.
    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn the_layout_offsets_do_not_overlap() {
        assert_eq!(HERTZ_OFFSET_BYTES, 8);
        assert_eq!(PAGE_CONTENT_BYTES, 16);
        assert!(PAGE_CONTENT_BYTES < 4096, "the page must fit in one frame");
    }

    /// The frozen identity, spelled out as literals so that no edit to a constant passes unseen:
    /// the magic as the bytes a page carries, the version, the id, the rate's offset and byte
    /// order in a built page, and both addresses. The bare address is the arm the host build
    /// takes.
    #[test]
    fn the_identity_keeps_its_frozen_values() {
        assert_eq!(MAGIC, *b"TIMEBAS1");
        assert_eq!(VERSION, 1 << 16);
        assert_eq!(INTERFACE_ID, 9);
        assert_eq!(PAGE_CONTENT_BYTES, 16);
        let page = build_page(0x0012_3456_789a).unwrap();
        assert_eq!(&page[..8], b"TIMEBAS1");
        assert_eq!(page[8..], [0x9a, 0x78, 0x56, 0x34, 0x12, 0, 0, 0]);
        assert_eq!(PAGE_VIRTUAL_ADDRESS_X86_64, 0x0000_7000_0000_0000);
        assert_eq!(PAGE_VIRTUAL_ADDRESS_RISCV64, 0x0000_0038_0000_0000);
        #[cfg(target_arch = "x86_64")]
        assert_eq!(PAGE_VIRTUAL_ADDRESS, PAGE_VIRTUAL_ADDRESS_X86_64);
        #[cfg(target_arch = "riscv64")]
        assert_eq!(PAGE_VIRTUAL_ADDRESS, PAGE_VIRTUAL_ADDRESS_RISCV64);
    }
}

/// Machine-checked proofs, run with `cargo kani`. The reader's decisions are the magic compare and
/// the band, and the writer's promise is that the reader gets the number back. No proof covers the
/// caller's promise that a pointer names a mapped page, which Kani cannot see.
#[cfg(kani)]
mod verification {
    use super::*;

    /// Falsification: replayable `falsifications/verification.read_answers_by_the_magic_and_the_band.patch`
    /// **`read` answers by the magic and then the band**, over every 16-byte frame: `Unknown` when
    /// the first seven bytes differ from the magic's, `OtherVersion` when only the eighth does, and
    /// otherwise the little-endian `u64` of the next eight bytes when it is plausible, or
    /// `OutsideBand` when it is not.
    #[kani::proof]
    fn read_answers_by_the_magic_and_the_band() {
        let bytes: [u8; PAGE_CONTENT_BYTES] = kani::any();
        let mut rate = [0u8; 8];
        rate.copy_from_slice(&bytes[8..16]);
        let hertz = u64::from_le_bytes(rate);
        let answer = CounterFrequencyPage::read(&bytes);
        if bytes[..7] != MAGIC[..7] {
            assert_eq!(answer, Err(ReadError::Unknown));
        } else if bytes[7] != MAGIC[7] {
            assert_eq!(answer, Err(ReadError::OtherVersion { digit: bytes[7] }));
        } else if is_plausible(hertz) {
            assert_eq!(answer.map(NonZeroU64::get), Ok(hertz));
        } else {
            assert_eq!(answer, Err(ReadError::OutsideBand { hertz }));
        }
    }

    /// Falsification: replayable `falsifications/verification.a_built_page_reads_back_its_rate.patch`
    /// **A built page reads back its rate**: for any plausible `u64`, `build_page(x)` read through
    /// the pointer reader is `x`.
    #[kani::proof]
    fn a_built_page_reads_back_its_rate() {
        let hertz: u64 = kani::any();
        kani::assume(is_plausible(hertz));
        let bytes = build_page(hertz).unwrap();
        // SAFETY: `bytes` is a live buffer of exactly `PAGE_CONTENT_BYTES`.
        let page = unsafe { CounterFrequencyPage::new(&bytes) };
        assert_eq!(page.hertz().map(NonZeroU64::get), Ok(hertz));
    }

    /// Falsification: replayable `falsifications/verification.the_writer_refuses_exactly_the_rates_outside_the_band.patch`
    /// **The writer refuses exactly the rates outside the band**: for any `u64`, `build_page(x)` is
    /// a page when `x` is plausible and `OutsideBand { hertz: x }` when it is not, so no page the
    /// writer builds is one the reader refuses.
    #[kani::proof]
    fn the_writer_refuses_exactly_the_rates_outside_the_band() {
        let hertz: u64 = kani::any();
        match build_page(hertz) {
            Ok(_) => assert!(is_plausible(hertz)),
            Err(error) => {
                assert!(!is_plausible(hertz));
                assert_eq!(error, BuildPageError::OutsideBand { hertz });
            }
        }
    }
}
