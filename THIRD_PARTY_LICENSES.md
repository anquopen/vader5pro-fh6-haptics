# Third-Party Licenses & Acknowledgements

Vader5Pro Haptic Manager for FH6 is released under the MIT License (see `LICENSE`).
It bundles the following third-party resources and builds upon the references below.

## Bundled fonts

### Google Sans
- **Files:** `assets/fonts/GoogleSans-Regular.ttf`, `assets/fonts/GoogleSans-Bold.ttf`
- **License:** SIL Open Font License 1.1 — see `assets/fonts/OFL-GoogleSans.txt`
- **Source:** <https://github.com/googlefonts/googlesans> (release `v14.000`, static TTFs)
- **Usage:** primary interface font (`ui_font = "google_sans"`).
- **Copyright:** Copyright 2025 The Google Sans Project Authors (github.com/googlefonts/googlesans).

### JetBrains Mono
- **Files:** `assets/fonts/JetBrainsMono-Regular.ttf`, `assets/fonts/JetBrainsMono-SemiBold.ttf`
- **License:** SIL Open Font License 1.1 — see `assets/fonts/OFL-JetBrainsMono.txt`
- **Source:** <https://github.com/JetBrains/JetBrainsMono> (release `v2.304`)
- **Usage:** log and numeric monospace font, plus optional full-UI font (`ui_font = "jetbrains_mono"`).
- **Copyright:** Copyright 2020 The JetBrains Mono Project Authors.

The `system` font option loads Segoe UI and Consolas from the user's own Windows installation; those fonts are not redistributed with this project.

### egui / epaint default fonts (`epaint_default_fonts` 0.38.1)
The GUI is built on `eframe` / `egui` with the `default_fonts` feature. `FontDefinitions::default()`
embeds a small set of fallback fonts from the `epaint_default_fonts` crate
(<https://github.com/emilk/egui/tree/main/crates/epaint_default_fonts>); our UI fonts use them as
fallbacks for glyphs and emoji not present in Google Sans / JetBrains Mono. Their license texts are
bundled in `assets/licenses/egui/`:

- **Hack Regular** (`Hack-Regular.ttf`, bundled fallback monospace font) — MIT License
  (Copyright 2018 Source Foundry Authors), with DejaVu (public domain) and Bitstream Vera
  (Bitstream Vera License) components — see `assets/licenses/egui/Hack-Regular.txt`.
- **Ubuntu Light** (`Ubuntu-Light.ttf`, bundled fallback proportional font) — Ubuntu Font
  Licence 1.0 (Copyright Canonical Ltd.) — see `assets/licenses/egui/UFL.txt`.
- **egui icons** (`egui-icons.ttf`, a subset of `emoji-icon-font.ttf` by John Slegers with the
  Android, Apple, GitHub, Windows and `git` glyphs) — MIT License (Copyright 2014 John Slegers) —
  see `assets/licenses/egui/emoji-icon-font-mit-license.txt`.
- **Noto Emoji / full emoji-icon-font** — the license texts shipped with the crate are included
  for completeness: `assets/licenses/egui/OFL.txt` (SIL Open Font License 1.1, Noto Emoji) and
  `assets/licenses/egui/emoji-icon-font-mit-license.txt` (MIT, emoji-icon-font). The full
  `NotoEmoji-Regular.ttf` / `emoji-icon-font.ttf` files belong to the crate's optional
  `monochrome_emoji_fonts` feature and are not enabled in this build.

## References and protocol documentation

### SDL / Flydigi HID haptics command reference
- **Project:** [`libsdl-org/SDL`](https://github.com/libsdl-org/SDL) — `src/joystick/hidapi/SDL_hidapi_flydigi.c`
- **License:** zlib License
- **Usage:** reference for the Flydigi Vader 5 Pro haptic report layout (`0x12` command, `0x5A 0xA5` magic, unnumbered report ID, motor bytes for grips/triggers, optional checksum). No SDL code is compiled into this project; the report builder in `src/hid.rs` was written for this manager.

### Forza Horizon 6 Data Out packet layout
- **Project:** [`Tautellini/ForzaTuningAdvisor`](https://github.com/Tautellini/ForzaTuningAdvisor) — `Docs/forza-data-format.md`
- **Usage:** reference offset table for the 324-byte Forza Horizon 6 UDP telemetry packet, including the FH6 dash block shift (+12 bytes). The parser in `src/telemetry.rs` implements this documented layout.

## Rust crates

The project is built with the following open-source crates (see `Cargo.lock` for the exact resolved versions and transitive dependencies):

- **`eframe` / `egui`** — MIT OR Apache-2.0 — <https://github.com/emilk/egui>
- **`hidapi`** — MIT — <https://github.com/ruabmbua/hidapi-rs>
- **`serde`** — MIT OR Apache-2.0 — <https://github.com/serde-rs/serde>
- **`serde_json`** — MIT OR Apache-2.0 — <https://github.com/serde-rs/json>
- **`winresource`** (build-time only) — MIT — <https://github.com/BenjaminRi/winresource>

## Trademarks & disclaimer

Flydigi, Vader 5 Pro, Steam, Valve, Microsoft, Xbox, Forza Horizon and Playground Games are trademarks or registered trademarks of their respective owners. This is an independent, unofficial community project and is **not affiliated with, endorsed by, or sponsored by** Flydigi, Valve, Microsoft, or Playground Games.
