# counter_frequency_contract

[![check](https://github.com/partsfoundry/counter_frequency_contract/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/partsfoundry/counter_frequency_contract/actions/workflows/ci.yml?query=branch%3Amain)
[![proofs](https://github.com/partsfoundry/counter_frequency_contract/actions/workflows/proofs.yml/badge.svg?branch=main)](https://github.com/partsfoundry/counter_frequency_contract/actions/workflows/proofs.yml?query=branch%3Amain)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/partsfoundry/counter_frequency_contract#license)
[![minimum Rust version](https://img.shields.io/badge/rust-1.88%2B-blue.svg)](https://github.com/partsfoundry/counter_frequency_contract/blob/main/Cargo.toml)

> This crate moved to the module `moho_abi::counter_frequency` in [nifeos/moho_abi](https://github.com/nifeos/moho_abi).
> This repository is archived, and no change lands here.

The page that tells a process how many counter ticks make a second, on the architectures that have
no register that says so (aarch64 reads `CNTFRQ_EL0` and maps no page). `no_std`, no dependencies.
A kernel and the user-mode runtime of its processes share this one definition, so the writer and
the reader cannot drift on the page's layout or its fixed virtual address.

The writer learns the rate once at boot, writes the page once, and maps it read-only into every
process, so no seqlock is necessary. A parent writes a child space's page. An unknown rate is a page
of zeroes, which reads as `None`; a page never carries a fabricated default.

## The contract

- The page is `PAGE_CONTENT_BYTES` (16) bytes: `MAGIC` (the ASCII text `TIMEBAS1`) and then the
  rate in hertz as one little-endian `u64`. `VERSION` is 1.0 (`1 << 16`): the high half holds the
  breaking part, which is the digit the magic carries, and the additions part stays at zero. It
  covers the layout, the band and both addresses, and any change a peer can see raises the breaking
  part and the magic's digit in one change.
- `build_page(hertz)` makes the bytes, and refuses a rate outside the band with
  `BuildPageError::OutsideBand`. A writer with no believable rate writes `UNKNOWN_RATE_PAGE`, which
  is sixteen zero bytes.
- `CounterFrequencyPage::read(&bytes)` decodes the bytes with no `unsafe` and returns the rate as a
  `NonZeroU64` inside the band. It refuses with `ReadError`: `Unknown` for a frame without the
  magic (the page of an unknown rate among them), `OtherVersion` for the magic of another layout,
  and `OutsideBand` for a rate the band refuses. `CounterFrequencyPage::new(pointer)` is `unsafe`
  and names a mapped page, and its `hertz()` reads it the same way. Its `Debug` prints the rate,
  and two pages are equal when they hold the same bytes.
- Each architecture that maps the page has its own named address, and every target defines both:
  `PAGE_VIRTUAL_ADDRESS_X86_64` is `0x0000_7000_0000_0000`, and `PAGE_VIRTUAL_ADDRESS_RISCV64` is
  `0x0000_0038_0000_0000`, where the low half of the address space ends at `0x40_0000_0000`. Each
  sits at seven-eighths of its low half, far above every other address a program receives.
  `PAGE_VIRTUAL_ADDRESS` names the build target's address, on `x86_64` and `riscv64` alone;
  aarch64 maps no page.
- A rate is believable only between `MINIMUM_PLAUSIBLE_HERTZ` (100 kilohertz, above the 32.768
  kilohertz watch crystal and far below the slowest real counter) and `MAXIMUM_PLAUSIBLE_HERTZ` (100
  gigahertz). The band exists to catch nonsense, not to police hardware, and `is_plausible(hertz)`
  is its one definition, so each architecture's boot path, the writer and the reader call the same
  check.
- `TickScale::for_hertz(hertz)` gives a multiplier and a shift that turn ticks into nanoseconds
  with one multiplication and no division, at most two nanoseconds below the exact quotient.
- The identity does not change: the magic `TIMEBAS1`, `VERSION` 1.0, `INTERFACE_ID` 9, the 16-byte
  layout above and both fixed addresses. A layout break ships as a new magic and version together.

## EXAMPLES

```rust
use counter_frequency_contract::{CounterFrequencyPage, ReadError, UNKNOWN_RATE_PAGE, build_page};

let bytes = build_page(1_000_000_000).unwrap();
assert_eq!(CounterFrequencyPage::read(&bytes).unwrap().get(), 1_000_000_000);

assert!(build_page(1).is_err()); // firmware wrote nonsense, below the slowest believable counter
assert_eq!(CounterFrequencyPage::read(&UNKNOWN_RATE_PAGE), Err(ReadError::Unknown));

// SAFETY: `bytes` is a live buffer of `PAGE_CONTENT_BYTES` for the whole of this block.
let page = unsafe { CounterFrequencyPage::new(&bytes) };
assert_eq!(page.hertz().unwrap().get(), 1_000_000_000);
```

## What is proven

Three Kani harnesses cover the crate. `read_answers_by_the_magic_and_the_band` proves, over every
16-byte frame, that `read` answers `Unknown` when the first seven bytes differ from those of
`MAGIC`, and `OtherVersion` when only the eighth differs. Otherwise it answers the little-endian
`u64` of the next eight bytes when that rate is plausible, and `OutsideBand` when it is not.
`a_built_page_reads_back_its_rate` proves that a page built for any plausible rate reads back that
rate through the pointer reader. `the_writer_refuses_exactly_the_rates_outside_the_band` proves that
`build_page` refuses exactly the rates outside the band. Each has a falsification patch in
`falsifications/` that turns it red. No proof covers the caller's promise that a pointer names a
mapped page, because Kani cannot see a mapping. Whether the page address lies above every address a
consumer places programs at is the consumer's check, because this crate knows nothing of any
address-space layout.

## Building and testing

```sh
cargo test
rustup target add x86_64-unknown-none aarch64-unknown-none-softfloat riscv64imac-unknown-none-elf
cargo build --lib --target x86_64-unknown-none   # also aarch64-unknown-none-softfloat, riscv64imac-unknown-none-elf
```

Run `rustup target add` once, before the first bare-metal build. The tests drive both halves of the
page without a kernel. The end-to-end test, which compares the number a user process reads with the
one the kernel measured, lives with the kernel that maps the page.

### Running the proofs

Install Kani 0.68.0, the version CI uses, with `cargo install --locked kani-verifier --version
0.68.0`, then `cargo kani setup`, which downloads a model checker. Plain `cargo kani` runs the
three harnesses in about 12 seconds. To run one:

```sh
cargo kani --harness verification::a_built_page_reads_back_its_rate --exact
```

A passing run prints lines that look alarming and are expected. Among them are `warning: use of an
unstable feature`, a `trailing semicolon in macro` warning on the `const` assertion, and a list of
unsupported constructs. Some checks read `UNREACHABLE`, in a summary such as `0 of 99 failed (5
unreachable)`.
Trust the last line: `Complete - 3 successfully verified harnesses, 0 failures, 3 total.`

### Running one falsification patch

```sh
git apply falsifications/verification.a_built_page_reads_back_its_rate.patch
cargo kani --harness verification::a_built_page_reads_back_its_rate --exact   # ends VERIFICATION:- FAILED
git checkout -- src
```

The harness name is the part of the patch's file name after `verification.`, and each patch turns
its own harness red.

## BUGS

- The page carries one number for the life of a process, so the contract cannot express a counter
  whose rate changes after the writer writes the page. The writer establishes that its counter keeps one
  rate before it writes the number.
- A process with no mapping at the fixed address faults when it reads the page, by design.
- A process reads the rate once, so a later, better number cannot reach it.

## Minimum Rust version

Rust 1.88. To check it:

```sh
rustup toolchain install 1.88 --profile minimal --target x86_64-unknown-none
cargo +1.88 test
cargo +1.88 build --lib --target x86_64-unknown-none
```

## License

Licensed under either of MIT (LICENSE-MIT) or Apache-2.0 (LICENSE-APACHE), at your option.
