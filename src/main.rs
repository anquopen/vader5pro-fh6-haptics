//! vader5-fh6-haptics: desktop GUI binary (eframe/egui, no console window).
//!
//! Legacy CLI flags are still accepted for compatibility: when launched with
//! `--test`, `--dump-udp`, `--mock-fh6` or `--help`, the binary attaches to the
//! parent console and runs the console frontend from the shared library.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gui;
mod i18n;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        // Legacy console flags: attach to the calling terminal so output is visible
        // despite the Windows GUI subsystem, then run the shared CLI frontend.
        vader5_fh6_haptics::cli::attach_parent_console();
        return vader5_fh6_haptics::cli::main_entry(args);
    }

    match gui::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // No console in release GUI mode: log to the file/ring and also show a
            // native message box so startup failures (e.g. old GPU driver) are visible.
            vader5_fh6_haptics::runtime::init_runtime_logging();
            vader5_fh6_haptics::log_error!("[gui] не удалось запустить окно: {e}");
            let lang = vader5_fh6_haptics::config::load(&vader5_fh6_haptics::config_path())
                .map(|c| crate::i18n::Lang::from_config(&c.ui_lang))
                .unwrap_or(crate::i18n::Lang::Ru);
            let message = if lang.is_en() {
                format!(
                    "Could not start the graphical interface:\n{e}\n\nSee vader5-fh6.log next to the program."
                )
            } else {
                format!(
                    "Не удалось запустить графический интерфейс:\n{e}\n\nПодробности в vader5-fh6.log рядом с программой."
                )
            };
            show_error_box(&message);
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn show_error_box(message: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            utype: u32,
        ) -> i32;
    }
    let to_wide = |s: &str| -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let text = to_wide(message);
    let caption = to_wide("Vader5Pro Haptic Manager for FH6");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            0x0000_0010, // MB_ICONERROR
        );
    }
}

#[cfg(not(windows))]
fn show_error_box(message: &str) {
    eprintln!("{message}");
}
