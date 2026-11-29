# Contributing

Thanks for helping. Issues with what you saw on your own keyboard are as welcome as code.

## Running from a checkout

```bash
cargo run -p ak980-gui              # the window
cargo run -p ak980 -- --help        # the command line
cargo test --workspace              # unit tests, the recorded keyboard bytes, translations
cargo fmt --all                     # the format rustfmt.toml sets; CI checks it
cargo clippy --all-targets -- -D warnings
make screenshots                    # every page, both themes and languages, without a window
cargo clean                         # target/ grows to gigabytes
```

Run heavy builds under `nice -n 19 ionice -c3` if your desktop is sensitive to load.

The screenshot test also takes `AK980_SHOTS_PICK=page:theme[:colourway[:accent]]`,
`AK980_SHOTS_LANG` and `AK980_SHOTS_WIDTH=980` (the narrowest window): look at a page you changed in
both languages at that width before calling it done.

`crates/ak980-core/tests/golden.json` holds what the first implementation, verified on the
keyboard, sent for a profile with every kind of setting, and `tests/parity.rs` requires the code to
send the same bytes. A difference is a bug, unless the protocol itself changed on purpose: then
change the expected bytes in that file by hand and say why in the commit.

## Layout of the code

| Path | What it is |
|---|---|
| `crates/ak980-core/src/hid.rs` | hidraw enumeration, feature/output reports, the cross-process device lock |
| `crates/ak980-core/src/device.rs` | the keyboard protocol (wired and dongle) |
| `lcd/` (frames, rendering, the upload blob, the history), `keymap.rs`, `macros.rs`, `lighting.rs` | encoders for the screen, keys, macros, effects |
| `effects/` (settings, colours, the effects), `engine.rs`, `audio.rs`, `keyinput.rs` | PC lighting effects and their inputs |
| `config.rs`, `profiles.rs` | settings, profiles, sending a profile |
| `agent/`, `service/`, `permissions.rs` | background agent (clock, 2.4 GHz link, reminders, programs), init systems (dinit, user and system services), udev rule |
| `process.rs`, `files.rs` | running other programs (also as root), files replaced in one rename |
| `crates/ak980/` | the `ak980` command: `cli.rs` defines every command and its arguments, `commands/` does them, by subject |
| `crates/ak980-gui/` | the window (iced); `theme/` holds every design token (`mod.rs`: roles, sizes; `palettes.rs`; `styles.rs`) |
| `crates/ak980-core/locale/` | translations |
| `data/` | layout, udev rule, init templates, fonts, icon |
| `packaging/` | PKGBUILD, AppImage, desktop entry, man page, completions |

## Rules for hardware tests

- Never send a command that does not come from the vendor driver or a documented source. Some
  opcodes may put the firmware into its bootloader.
- Writing a key layer or the macro memory replaces what is stored. Note the current state first and
  restore it after the test.
- An uploaded animation cannot be read back. Do not upload test images over someone's animation
  without asking; the app keeps copies in `~/.local/share/ak980/history`, use them to restore.
- Real-time frames need at least ~1 ms between reports, or the keyboard stalls the pipe.
- Record what you verified in `docs/PROTOCOL.md` (the table at the end), with the date.

## Translations

Interface strings are English and go through `tr()` / `tr!()` (`crates/ak980-core/src/i18n.rs`). A
language is one JSON file, `crates/ak980-core/locale/<code>.json`, from the English string to the
translation; plural forms are lists of three (one, few, many). Add the language to `LANGUAGES` in
`i18n.rs`. `tests/i18n.rs` fails when a string the code translates is missing or a placeholder
differs.

## Design

Read `docs/DESIGN.md` before changing the interface. Styles read colour roles, never colours; sizes
and radii come from `crates/ak980-gui/src/theme/mod.rs`. If a token is missing, add it there first.

## Releases

1. Update the version in `Cargo.toml` (and `Cargo.lock`), `PKGBUILD`, the man page, the metainfo
   file and `docs/DESIGN.md`, and add a `CHANGELOG.md` entry; `crates/ak980/tests/release_files.rs`
   checks that they agree. A heading with "(pre-release)" publishes a pre-release.
2. Tag `vX.Y.Z` and push the tag: GitHub Actions builds the AppImage, the source archive and the
   pacman package (with `makepkg` in the checkout, as `git clone` + `makepkg -si` does), and the
   release notes get the CHANGELOG entry and `packaging/release-install.md`.
