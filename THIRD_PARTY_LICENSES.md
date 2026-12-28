# Third-Party Licenses & Acknowledgements

Vader5Pro Haptic Manager for FH6 is released under the MIT License (see `LICENSE`).
It bundles the following third-party resources and builds upon the references below.

## Bundled fonts

### Google Sans
- **Files:** `assets/fonts/GoogleSans-Regular.ttf`, `assets/fonts/GoogleSans-Bold.ttf`
- **License:** SIL Open Font License 1.1 — see `assets/fonts/OFL-GoogleSans.txt`
- **Source:** <https://github.com/googlefonts/googlesans> (release `v14.000`, static TTFs)
- **Usage:** primary interface font (`ui_font = "google_sans"`).
- **Copyright:** Copyright 2022 The Google Sans Flex Project Authors.

### JetBrains Mono
- **Files:** `assets/fonts/JetBrainsMono-Regular.ttf`, `assets/fonts/JetBrainsMono-SemiBold.ttf`
- **License:** SIL Open Font License 1.1 — see `assets/fonts/OFL-JetBrainsMono.txt`
- **Source:** <https://github.com/JetBrains/JetBrainsMono> (release `v2.304`)
- **Usage:** log and numeric monospace font, plus optional full-UI font (`ui_font = "jetbrains_mono"`).
- **Copyright:** Copyright 2020 The JetBrains Mono Project Authors.

The `system` font option loads Segoe UI and Consolas from the user's own Windows installation; those fonts are not redistributed with this project.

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
