# Changelog

Dates are UTC. One line per release, what changed and why, so a reader of the diff has the
sentence beside it.

## Unreleased

- `is_plausible`, `build_page` and `hertz` are `const fn` and `#[must_use]`, so a caller can check
  a rate or build a page in a constant.
- `TickScale` turns the rate into a multiplier and a shift, so a reader converts ticks to
  nanoseconds with one multiplication instead of a division.
- The documentation links the `interfaces_note` crate and no longer cites a check the crate does
  not contain.
- The package lists what it ships, and names its documentation page.

## 0.1.0-pre.2

- The crate's code is unchanged. The README badges and links, the code owners file and the
  dependency policy name the partsfoundry organization.

## 0.1.0-pre.1

- First version.

## BUGS

- The template's lag check guards the CI pin, not this file; a change that matters to a user of
  the crate belongs in a release line here.
