# Contributing to Nutshell

Bug reports, conversion edge cases and pull requests are welcome.

## Reporting a problem

[Open an issue](https://github.com/raunaksahahere/nutshell/issues) with your
distribution or Windows/macOS version, desktop, session type
(`echo $XDG_SESSION_TYPE`) and the log from `RUST_LOG=debug nutshell`. Report
security problems privately instead: see [SECURITY.md](SECURITY.md).

## Pull requests

- Run `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` before opening a PR; CI runs both.
- A new conversion route needs a fixture in `tests/fixtures/` and must be
  covered by `crates/nutshell-core/tests/conversions.rs`. Add it to
  `registry.rs` only once it works, and describe known limitations in the
  route's `note`.
- Keep OS-specific code in `nutshell-platform`; `nutshell-core` stays
  platform-independent.
- UI changes: render the screens with
  `cargo run -p nutshell --example snapshots -- /tmp/shots` and include
  before/after images.
- Add a line to `CHANGELOG.md` under an "Unreleased" heading.

## License

Nutshell is licensed under the [Apache License 2.0](LICENSE). By submitting a
contribution you agree that it is licensed under the same terms (section 5 of
the license), and that you have the right to submit it.
