# Changelog

Dates are UTC. One line per release, what changed and why, so a reader of the diff has the
sentence beside it.

## Unreleased

- Both halves apply the plausible band. `build_page` returns a `Result` and refuses a rate outside
  the band with `BuildPageError::OutsideBand`, and the reader answers a `NonZeroU64` inside it, so
  no caller divides by a zero rate. `UNKNOWN_RATE_PAGE` is the page of an unknown rate.
- `CounterFrequencyPage::read` decodes sixteen bytes with no `unsafe`, and
  `CounterFrequencyPage::new` takes a pointer to them instead of an integer address. Both answer a `ReadError` that tells an
  unknown rate (`Unknown`) from a page of another layout (`OtherVersion`) and from a rate outside
  the band (`OutsideBand`).
- Each architecture's address has its own constant, `PAGE_VIRTUAL_ADDRESS_X86_64` and
  `PAGE_VIRTUAL_ADDRESS_RISCV64`, on every target. `PAGE_VIRTUAL_ADDRESS` exists only on `x86_64`
  and `riscv64`, so an aarch64 build no longer reads the `x86_64` value.
- `CounterFrequencyPage`'s `Debug` prints the rate instead of the address, and two pages compare
  equal when they hold the same bytes.
- The crate page and `new` carry examples.
- `is_plausible`, `build_page` and `hertz` are `const fn` and `#[must_use]`, so a caller can check
  a rate or build a page in a constant.
- `TickScale` turns the rate into a multiplier and a shift, so a reader converts ticks to
  nanoseconds with one multiplication instead of a division.
- The documentation links the `interfaces_note` crate and no longer cites a check the crate does
  not contain.
- The package lists what it ships, and names its documentation page.
- `VERSION` is the pair 1.0 (`1 << 16`): the breaking part in the high half, the additions part
  held at zero. Before, it read as 0.1. Its documentation lists the numbers it covers.

## 0.1.0-pre.2

- No line of the crate's code changes. The README badges and links, the code owners file and the
  dependency policy name the partsfoundry organization.

## 0.1.0-pre.1

- First version.

## BUGS

- The template's lag check guards the CI pin, not this file; a change that matters to a user of
  the crate belongs in a release line here.
