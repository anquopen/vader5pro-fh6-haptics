//! Russian / English localization for the desktop GUI.

use vader5_fh6_haptics::runtime::GameState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn from_config(value: &str) -> Self {
        if value.eq_ignore_ascii_case("en") {
            Self::En
        } else {
            Self::Ru
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    pub fn is_en(self) -> bool {
        matches!(self, Self::En)
    }
}

/// Static strings for one UI language. Grabbing `S::get(lang)` returns a
/// `'static` reference, so the UI can hold it while mutably borrowing the app.
pub struct S {
    pub lang: Lang,
    // Header & tabs
    pub app_title: &'static str,
    pub subtitle: &'static str,
    pub tab_main: &'static str,
    pub tab_debug: &'static str,
    pub tab_settings: &'static str,

    // Status card
    pub status_title: &'static str,
    pub badge_sim: &'static str,
    pub badge_test: &'static str,
    pub tile_gamepad: &'static str,
    pub tile_game: &'static str,
    pub tile_speed: &'static str,
    pub tile_gear_rpm: &'static str,
    pub hid_connected: &'static str,
    pub hid_not_found: &'static str,
    pub hid_connect_hint: &'static str,
    pub game_waiting: &'static str,
    pub game_in_race: &'static str,
    pub game_in_menu: &'static str,
    pub game_menu_sub: &'static str,
    pub speed_placeholder: &'static str,
    pub speed_menu_sub: &'static str,

    // Motors card
    pub motors_title: &'static str,
    pub motor_left: &'static str,
    pub motor_right: &'static str,
    pub motor_lt: &'static str,
    pub motor_rt: &'static str,
    pub test_title: &'static str,
    pub test_all: &'static str,
    pub test_l: &'static str,
    pub test_r: &'static str,
    pub test_lt: &'static str,
    pub test_rt: &'static str,
    pub test_stop: &'static str,
    pub presets_title: &'static str,
    pub preset_default: &'static str,
    pub preset_dry: &'static str,
    pub preset_drift: &'static str,
    pub preset_comfort: &'static str,
    pub preset_reset: &'static str,
    pub preset_undo: &'static str,

    // Units
    pub unit_ms: &'static str,
    pub unit_kmh: &'static str,
    pub unit_hz: &'static str,
    pub unit_ms2: &'static str,
    pub unit_cm: &'static str,
    pub unit_percent: &'static str,

    // Section 1: power
    pub sec_power_title: &'static str,
    pub sec_power_sub: &'static str,
    pub par_grip_max_t: &'static str,
    pub par_grip_max_d: &'static str,
    pub par_lt_max_t: &'static str,
    pub par_lt_max_d: &'static str,
    pub par_rt_max_t: &'static str,
    pub par_rt_max_d: &'static str,
    pub par_grip_min_t: &'static str,
    pub par_grip_min_d: &'static str,
    pub par_lt_min_t: &'static str,
    pub par_lt_min_d: &'static str,
    pub par_rt_min_t: &'static str,
    pub par_rt_min_d: &'static str,
    pub par_grip_gamma_t: &'static str,
    pub par_grip_gamma_d: &'static str,
    pub par_lt_gamma_t: &'static str,
    pub par_lt_gamma_d: &'static str,
    pub par_rt_gamma_t: &'static str,
    pub par_rt_gamma_d: &'static str,
    pub par_grip_gain_t: &'static str,
    pub par_grip_gain_d: &'static str,

    // Section 2: smoothing
    pub sec_smooth_title: &'static str,
    pub sec_smooth_sub: &'static str,
    pub btn_smooth_reset: &'static str,
    pub group_lt: &'static str,
    pub group_rt: &'static str,
    pub group_grips: &'static str,
    pub par_lt_attack_t: &'static str,
    pub par_lt_attack_d: &'static str,
    pub par_lt_release_t: &'static str,
    pub par_lt_release_d: &'static str,
    pub par_lt_slew_t: &'static str,
    pub par_lt_slew_d: &'static str,
    pub par_rt_attack_t: &'static str,
    pub par_rt_attack_d: &'static str,
    pub par_rt_release_t: &'static str,
    pub par_rt_release_d: &'static str,
    pub par_rt_slew_t: &'static str,
    pub par_rt_slew_d: &'static str,
    pub par_grip_attack_t: &'static str,
    pub par_grip_attack_d: &'static str,
    pub par_grip_release_t: &'static str,
    pub par_grip_release_d: &'static str,

    // Section 3: ABS / LT
    pub sec_abs_title: &'static str,
    pub sec_abs_sub: &'static str,
    pub par_lt_enabled_t: &'static str,
    pub par_lt_enabled_d: &'static str,
    pub par_brake_dz_t: &'static str,
    pub par_brake_dz_d: &'static str,
    pub par_slip_dz_lt_t: &'static str,
    pub par_slip_dz_lt_d: &'static str,
    pub par_lt_slip_full_t: &'static str,
    pub par_lt_slip_full_d: &'static str,
    pub par_lt_abs_pulse_t: &'static str,
    pub par_lt_abs_pulse_d: &'static str,

    // Shared pulse waveform controls (LT ABS and RT RPM)
    pub pulse_shape_label: &'static str,
    pub pulse_shape_smooth: &'static str,
    pub pulse_shape_punch: &'static str,
    pub pulse_shape_hint: &'static str,
    pub par_pulse_depth_t: &'static str,
    pub par_pulse_depth_d: &'static str,
    pub par_pulse_duty_t: &'static str,
    pub par_pulse_duty_d: &'static str,

    // Section 4: wheelspin / RT
    pub sec_spin_title: &'static str,
    pub sec_spin_sub: &'static str,
    pub par_rt_slip_enabled_t: &'static str,
    pub par_rt_slip_enabled_d: &'static str,
    pub par_throttle_dz_t: &'static str,
    pub par_throttle_dz_d: &'static str,
    pub par_slip_dz_rt_t: &'static str,
    pub par_slip_dz_rt_d: &'static str,
    pub par_rt_slip_full_t: &'static str,
    pub par_rt_slip_full_d: &'static str,
    pub par_rt_max_slip_t: &'static str,
    pub par_rt_max_slip_d: &'static str,

    // Section 5: RPM / shifts
    pub sec_rpm_title: &'static str,
    pub sec_rpm_sub: &'static str,
    pub par_rpm_enabled_t: &'static str,
    pub par_rpm_enabled_d: &'static str,
    pub par_rpm_start_t: &'static str,
    pub par_rpm_start_d: &'static str,
    pub par_rpm_full_t: &'static str,
    pub par_rpm_full_d: &'static str,
    pub par_rpm_rt_max_t: &'static str,
    pub par_rpm_rt_max_d: &'static str,
    pub par_rpm_pulse_t: &'static str,
    pub par_rpm_pulse_d: &'static str,
    pub par_shift_enabled_t: &'static str,
    pub par_shift_enabled_d: &'static str,
    pub par_shift_strength_t: &'static str,
    pub par_shift_strength_d: &'static str,
    pub par_shift_ms_t: &'static str,
    pub par_shift_ms_d: &'static str,

    // Section 6: top speed
    pub sec_top_title: &'static str,
    pub sec_top_sub: &'static str,
    pub par_top_enabled_t: &'static str,
    pub par_top_enabled_d: &'static str,
    pub par_top_start_t: &'static str,
    pub par_top_start_d: &'static str,
    pub par_top_full_t: &'static str,
    pub par_top_full_d: &'static str,
    pub top_target_label: &'static str,
    pub top_target_rt: &'static str,
    pub top_target_grips: &'static str,
    pub top_target_both: &'static str,
    pub top_target_hint: &'static str,
    pub par_top_gain_t: &'static str,
    pub par_top_gain_d: &'static str,
    pub par_top_boost_t: &'static str,
    pub par_top_boost_d: &'static str,

    // Section 7: surface
    pub sec_rumble_title: &'static str,
    pub sec_rumble_sub: &'static str,
    pub par_rumble_enabled_t: &'static str,
    pub par_rumble_enabled_d: &'static str,
    pub par_rumble_gain_t: &'static str,
    pub par_rumble_gain_d: &'static str,
    pub par_grip_deadzone_t: &'static str,
    pub par_grip_deadzone_d: &'static str,
    pub par_rumble_min_speed_t: &'static str,
    pub par_rumble_min_speed_d: &'static str,

    // Section 8: suspension
    pub sec_impact_title: &'static str,
    pub sec_impact_sub: &'static str,
    pub par_impact_enabled_t: &'static str,
    pub par_impact_enabled_d: &'static str,
    pub par_impact_gain_t: &'static str,
    pub par_impact_gain_d: &'static str,
    pub par_impact_full_t: &'static str,
    pub par_impact_full_d: &'static str,
    pub par_spawn_ignore_t: &'static str,
    pub par_spawn_ignore_d: &'static str,

    // Section 9: drift
    pub sec_drift_title: &'static str,
    pub sec_drift_sub: &'static str,
    pub par_drift_enabled_t: &'static str,
    pub par_drift_enabled_d: &'static str,
    pub par_slip_deadzone_t: &'static str,
    pub par_slip_deadzone_d: &'static str,
    pub par_slip_full_t: &'static str,
    pub par_slip_full_d: &'static str,
    pub par_slip_gain_t: &'static str,
    pub par_slip_gain_d: &'static str,
    pub par_drift_balance_t: &'static str,
    pub par_drift_balance_d: &'static str,

    // Section 10: crash
    pub sec_crash_title: &'static str,
    pub sec_crash_sub: &'static str,
    pub par_crash_enabled_t: &'static str,
    pub par_crash_enabled_d: &'static str,
    pub par_crash_thr_t: &'static str,
    pub par_crash_full_t: &'static str,
    pub par_crash_max_t: &'static str,
    pub par_crash_max_d: &'static str,
    pub par_crash_hold_t: &'static str,
    pub par_crash_hold_d: &'static str,
    pub par_crash_decay_t: &'static str,
    pub par_crash_decay_d: &'static str,
    pub par_crash_balance_t: &'static str,
    pub par_crash_balance_d: &'static str,
    pub par_crash_impact_t: &'static str,
    pub par_crash_impact_d: &'static str,

    // Debug tab
    pub dbg_metrics_title: &'static str,
    pub dbg_udp: &'static str,
    pub dbg_bad: &'static str,
    pub dbg_age: &'static str,
    pub dbg_rumble: &'static str,
    pub dbg_impact: &'static str,
    pub dbg_crash: &'static str,
    pub dbg_speed: &'static str,
    pub dbg_gear: &'static str,
    pub dbg_hid_tx: &'static str,
    pub dbg_hid_err: &'static str,
    pub dbg_max_write: &'static str,
    pub dbg_hid_iface: &'static str,
    pub dbg_pause_scroll: &'static str,
    pub dbg_filter_all: &'static str,
    pub dbg_filter_events: &'static str,
    pub dbg_filter_errors: &'static str,
    pub dbg_copy_log: &'static str,
    pub dbg_open_log: &'static str,
    pub dbg_clear: &'static str,
    pub dbg_sim_start: &'static str,
    pub dbg_sim_stop: &'static str,
    pub dbg_log_empty: &'static str,

    // Settings tab
    pub about_title: &'static str,
    pub about_sub: &'static str,
    pub about_version_prefix: &'static str,
    pub about_author_label: &'static str,
    pub about_license_label: &'static str,
    pub about_license: &'static str,
    pub about_fonts_note: &'static str,
    pub about_github_label: &'static str,
    pub about_copy_link: &'static str,
    pub about_copied: &'static str,

    pub set_ui_title: &'static str,
    pub set_ui_sub: &'static str,
    pub set_theme_label: &'static str,
    pub set_theme_dark: &'static str,
    pub set_theme_light: &'static str,
    pub set_theme_hint: &'static str,
    pub set_font_label: &'static str,
    pub set_font_google: &'static str,
    pub set_font_jetbrains: &'static str,
    pub set_font_system: &'static str,
    pub set_font_hint: &'static str,
    pub par_ui_scale_t: &'static str,
    pub par_ui_scale_d: &'static str,
    pub par_ui_anim_t: &'static str,
    pub par_ui_anim_d: &'static str,

    pub set_fh6_title: &'static str,
    pub set_fh6_sub: &'static str,
    pub set_bind_t: &'static str,
    pub set_bind_d: &'static str,
    pub btn_apply_addr: &'static str,
    pub set_watchdog_t: &'static str,
    pub set_watchdog_d: &'static str,
    pub memo_title: &'static str,
    pub memo_lines: &'static [&'static str],

    pub set_hid_title: &'static str,
    pub set_hid_sub: &'static str,
    pub set_ids_t: &'static str,
    pub set_ids_d: &'static str,
    pub btn_apply_ids: &'static str,
    pub par_send_rate_t: &'static str,
    pub par_send_rate_d: &'static str,
    pub par_hid_delta_t: &'static str,
    pub par_hid_delta_d: &'static str,
    pub par_keepalive_t: &'static str,
    pub par_keepalive_d: &'static str,
    pub par_report_id_t: &'static str,
    pub par_report_id_d: &'static str,
    pub par_checksum_t: &'static str,
    pub par_checksum_d: &'static str,
    pub btn_reconnect: &'static str,

    pub set_files_title: &'static str,
    pub set_files_sub: &'static str,
    pub par_log_file_t: &'static str,
    pub par_log_file_d: &'static str,
    pub btn_save_cfg: &'static str,
    pub btn_reload_cfg: &'static str,
    pub btn_open_folder: &'static str,
    pub btn_reset_all: &'static str,
    pub files_hint: &'static str,

    // Generic UI / toasts / errors
    pub err_prefix: &'static str,
    pub toast_addr_applied: &'static str,
    pub toast_ids_applied: &'static str,
    pub toast_reconnecting: &'static str,
    pub toast_saved: &'static str,
    pub toast_reloaded: &'static str,
    pub toast_reset: &'static str,
    pub toast_undo: &'static str,
    pub toast_log_disabled: &'static str,
    pub toast_log_cleared: &'static str,
    pub now_not_found: &'static str,
}

impl S {
    pub fn get(lang: Lang) -> &'static S {
        match lang {
            Lang::Ru => &RU,
            Lang::En => &EN,
        }
    }

    pub fn game_state_label(&self, state: GameState) -> &'static str {
        match state {
            GameState::Waiting => self.game_waiting,
            GameState::InRace => self.game_in_race,
            GameState::InMenu => self.game_in_menu,
        }
    }

    /// Compact age text: "<1 ms", "350 ms", "1.2 s", or "> 5 s" for stale data.
    pub fn age_text_short(&self, age_ms: Option<f64>) -> String {
        let en = self.lang.is_en();
        match age_ms {
            None => "—".to_string(),
            Some(ms) if ms > 5000.0 => {
                if en {
                    "> 5 s".to_string()
                } else {
                    "> 5 с".to_string()
                }
            }
            Some(ms) if ms < 1.0 => {
                if en {
                    "<1 ms".to_string()
                } else {
                    "<1 мс".to_string()
                }
            }
            Some(ms) if ms < 1000.0 => {
                if en {
                    format!("{ms:.0} ms")
                } else {
                    format!("{ms:.0} мс")
                }
            }
            Some(ms) => format!("{:.1} s", ms / 1000.0),
        }
    }

    pub fn game_panel_sub(&self, state: GameState, age_ms: Option<f64>, bind_addr: &str) -> String {
        let en = self.lang.is_en();
        match state {
            GameState::InRace => {
                if en {
                    format!("Data Out live · {}", self.age_text_short(age_ms))
                } else {
                    format!("Data Out активен · {}", self.age_text_short(age_ms))
                }
            }
            GameState::InMenu => self.game_menu_sub.to_string(),
            GameState::Waiting => {
                if en {
                    format!("Waiting for telemetry · {bind_addr}")
                } else {
                    format!("Ожидание телеметрии · {bind_addr}")
                }
            }
        }
    }

    pub fn speed_panel_sub(
        &self,
        state: GameState,
        pps: f64,
        age_ms: Option<f64>,
        bad: u64,
    ) -> String {
        let en = self.lang.is_en();
        match state {
            GameState::InRace => {
                if en {
                    format!("UDP {pps:.0} pkt/s · age {}", self.age_text_short(age_ms))
                } else {
                    format!(
                        "UDP {pps:.0} пак/с · возраст {}",
                        self.age_text_short(age_ms)
                    )
                }
            }
            GameState::InMenu => self.speed_menu_sub.to_string(),
            GameState::Waiting => {
                if en {
                    format!("UDP {pps:.0} pkt/s · bad {bad}")
                } else {
                    format!("UDP {pps:.0} пак/с · брак {bad}")
                }
            }
        }
    }

    pub fn gear_value(&self, gear: u8) -> String {
        if gear == 0 {
            return self.speed_placeholder.to_string();
        }
        if self.lang.is_en() {
            format!("Gear {gear}")
        } else {
            format!("Передача {gear}")
        }
    }

    pub fn rpm_sub(&self, rpm_pct: f32) -> String {
        if self.lang.is_en() {
            format!("RPM {rpm_pct:.0}%")
        } else {
            format!("Обороты {rpm_pct:.0}%")
        }
    }

    /// "Интерфейс #1 · 0.0 мс" / "Interface #1 · 0.0 ms" (no usage_page clutter).
    pub fn hid_line(&self, interface_number: Option<i32>, write_ms: f64) -> String {
        let en = self.lang.is_en();
        match interface_number {
            Some(n) if en => format!("Interface #{n} · {write_ms:.1} ms"),
            Some(n) => format!("Интерфейс #{n} · {write_ms:.1} мс"),
            None if en => format!("HID · {write_ms:.1} ms"),
            None => format!("HID · {write_ms:.1} мс"),
        }
    }

    pub fn hid_tx_stats(&self, tx: u32, err: u32) -> String {
        if self.lang.is_en() {
            format!("HID TX {tx}/s · errors {err}")
        } else {
            format!("HID TX {tx}/с · ошибок {err}")
        }
    }

    pub fn crash_threshold_desc(&self, g: f32) -> String {
        if self.lang.is_en() {
            format!("Crash acceleration threshold; currently about {g:.1} G (1 G = 9.81 m/s²).")
        } else {
            format!("Порог перегрузки для удара; сейчас примерно {g:.1} G (1 G = 9.81 м/с²).")
        }
    }

    pub fn crash_full_desc(&self, g: f32) -> String {
        if self.lang.is_en() {
            format!(
                "Acceleration at which the crash envelope reaches its full ceiling (≈ {g:.1} G)."
            )
        } else {
            format!("Перегрузка, при которой удар выходит на полный потолок (≈ {g:.1} G).")
        }
    }

    pub fn fmt_socket(&self, err: &str) -> String {
        let err = localize_error(err, self.lang);
        if self.lang.is_en() {
            format!("Socket: {err}")
        } else {
            format!("Сокет: {err}")
        }
    }

    pub fn fmt_listening(&self, addr: &str) -> String {
        if self.lang.is_en() {
            format!("Listening on: {addr}")
        } else {
            format!("Сейчас слушается: {addr}")
        }
    }

    pub fn now_connected_text(&self, iface: &str) -> String {
        if self.lang.is_en() {
            format!("Now: connected ({iface})")
        } else {
            format!("Сейчас: подключён ({iface})")
        }
    }

    pub fn preset_toast(&self, name: &str) -> String {
        if self.lang.is_en() {
            format!("Preset: {name}")
        } else {
            format!("Пресет: {name}")
        }
    }

    pub fn copied_toast(&self, n: usize) -> String {
        if self.lang.is_en() {
            format!("Copied lines: {n}")
        } else {
            format!("Скопировано строк: {n}")
        }
    }

    pub fn save_error_toast(&self, err: &str) -> String {
        let err = localize_error(err, self.lang);
        if self.lang.is_en() {
            format!("Save error: {err}")
        } else {
            format!("Ошибка сохранения: {err}")
        }
    }

    pub fn load_error_toast(&self, err: &str) -> String {
        let err = localize_error(err, self.lang);
        if self.lang.is_en() {
            format!("Failed to load: {err}")
        } else {
            format!("Не удалось загрузить: {err}")
        }
    }

    /// Synced with `Cargo.toml` (`version = "0.2.0-beta"`):
    /// "Бета 0.2 (v0.2.0-beta)" / "Beta 0.2 (v0.2.0-beta)".
    pub fn about_version(&self) -> String {
        format!(
            "{}{})",
            self.about_version_prefix,
            env!("CARGO_PKG_VERSION")
        )
    }
}

static RU: S = S {
    lang: Lang::Ru,
    app_title: "Vader5Pro Haptic Manager for FH6",
    subtitle: "Раздельная 4-канальная вибрация Flydigi Vader 5 Pro по телеметрии Forza Horizon 6",
    tab_main: "Основа",
    tab_debug: "Дебаг-лог",
    tab_settings: "Настройки",

    status_title: "СОСТОЯНИЕ",
    badge_sim: "● Симулятор FH6",
    badge_test: "● Тест мотора",
    tile_gamepad: "ГЕЙМПАД",
    tile_game: "ИГРА",
    tile_speed: "СКОРОСТЬ",
    tile_gear_rpm: "ПЕРЕДАЧА / ОБОРОТЫ",
    hid_connected: "Подключён",
    hid_not_found: "Не найден",
    hid_connect_hint: "Подключите по USB или 2.4G-донглу",
    game_waiting: "Ожидание FH6",
    game_in_race: "В заезде",
    game_in_menu: "В меню",
    game_menu_sub: "Data Out идёт, сейчас меню или пауза",
    speed_placeholder: "—",
    speed_menu_sub: "Нажмите «Поехали» в игре",

    motors_title: "Моторы сейчас",
    motor_left: "Левая рукоятка",
    motor_right: "Правая рукоятка",
    motor_lt: "Левый курок LT",
    motor_rt: "Правый курок RT",
    test_title: "Проверка моторов",
    test_all: "Тест всех",
    test_l: "Тест L",
    test_r: "Тест R",
    test_lt: "Тест LT",
    test_rt: "Тест RT",
    test_stop: "Стоп (0)",
    presets_title: "Пресеты",
    preset_default: "Основной",
    preset_dry: "Сухой спорт",
    preset_drift: "Дрифт и гравий",
    preset_comfort: "Мягкий комфорт",
    preset_reset: "Сбросить",
    preset_undo: "Отменить",

    unit_ms: "мс",
    unit_kmh: "км/ч",
    unit_hz: "Гц",
    unit_ms2: "м/с²",
    unit_cm: "см",
    unit_percent: "%",

    sec_power_title: "Общая мощность и кривая моторов",
    sec_power_sub: "Потолки силы L/R, LT и RT, пороги старта и кривые отклика",
    par_grip_max_t: "Предел силы рукояток L/R",
    par_grip_max_d: "Максимальная сила вибрации левой и правой рукояток (0–255).",
    par_lt_max_t: "Предел силы левого курка (LT)",
    par_lt_max_d: "Максимальная сила торможения и ABS на левом курке.",
    par_rt_max_t: "Предел силы правого курка (RT)",
    par_rt_max_d: "Максимальная сила пробуксовки, оборотов и других эффектов на правом курке.",
    par_grip_min_t: "Минимальный порог старта L/R",
    par_grip_min_d: "Ниже этого уровня рукоятки молчат — убирает едва заметный дребезг.",
    par_lt_min_t: "Минимальный порог старта LT",
    par_lt_min_d: "Ниже этого уровня левый курок не запускается.",
    par_rt_min_t: "Минимальный порог старта RT",
    par_rt_min_d: "Ниже этого уровня правый курок не запускается.",
    par_grip_gamma_t: "Кривая отклика L/R",
    par_grip_gamma_d: "Больше — мягче начало и резче рост к максимуму.",
    par_lt_gamma_t: "Кривая отклика LT",
    par_lt_gamma_d: "Больше — плавнее старт торможения и круче выход на максимум.",
    par_rt_gamma_t: "Кривая отклика RT",
    par_rt_gamma_d: "Больше — плавнее старт пробуксовки и круче выход на максимум.",
    par_grip_gain_t: "Общий усилитель рукояток",
    par_grip_gain_d: "Множитель всех эффектов L/R; 0 полностью выключает рукоятки.",

    sec_smooth_title: "Плавность и сглаживание (раздельно)",
    sec_smooth_sub: "LT, RT и рукоятки сглаживаются независимо: можно смягчить только ABS на LT",
    btn_smooth_reset: "Убрать всё сглаживание (1.0)",
    group_lt: "Левый курок LT (торможение / ABS)",
    group_rt: "Правый курок RT (пробуксовка / обороты)",
    group_grips: "Рукоятки L/R (покрытие, подвеска, дрифт)",
    par_lt_attack_t: "Вход LT",
    par_lt_attack_d: "Доля разгона за тик: 1.0 — мгновенно, 0.3 — мягко и плавно.",
    par_lt_release_t: "Затухание LT",
    par_lt_release_d: "Скорость спада: 1.0 — сразу в ноль, 0.12 — плавный хвост.",
    par_lt_slew_t: "Лимит скачка LT за тик",
    par_lt_slew_d: "Максимальный прирост за тик; 255 — без ограничения.",
    par_rt_attack_t: "Вход RT",
    par_rt_attack_d: "Доля разгона за тик: 1.0 — мгновенно, 0.5 — мягче.",
    par_rt_release_t: "Затухание RT",
    par_rt_release_d: "Скорость спада: 1.0 — сразу в ноль, 0.2 — плавное затухание.",
    par_rt_slew_t: "Лимит скачка RT за тик",
    par_rt_slew_d: "Максимальный прирост за тик; 255 — без ограничения.",
    par_grip_attack_t: "Вход L/R",
    par_grip_attack_d: "Доля разгона рукояток за тик: 0.36 — основной баланс, 1.0 — без сглаживания.",
    par_grip_release_t: "Затухание L/R",
    par_grip_release_d: "Скорость спада рукояток: 0.18 — плавный хвост, 1.0 — сразу в ноль.",

    sec_abs_title: "Торможение и ABS (левый курок LT)",
    sec_abs_sub: "Когда и с какой силой пульсирует левый курок при торможении",
    par_lt_enabled_t: "Включить торможение и ABS (LT)",
    par_lt_enabled_d: "Выключает левый курок целиком, не трогая остальные моторы.",
    par_brake_dz_t: "Порог нажатия педали тормоза",
    par_brake_dz_d: "Ниже этого нажатия (0–1) левый курок молчит.",
    par_slip_dz_lt_t: "Начало срабатывания по скольжению",
    par_slip_dz_lt_d: "С какого скольжения шин начинается ABS; общий порог с пробуксовкой RT.",
    par_lt_slip_full_t: "Полная блокировка при скольжении",
    par_lt_slip_full_d: "Скольжение, при котором торможение выходит на полную силу.",
    par_lt_abs_pulse_t: "Импульс ABS, частота пульсации",
    par_lt_abs_pulse_d: "0 — ровная вибрация; 6–12 Гц — аккуратный треск ABS на блокировке (по умолчанию 7.5 Гц).",
    pulse_shape_label: "Форма пульсации",
    pulse_shape_smooth: "Плавная",
    pulse_shape_punch: "Удар",
    pulse_shape_hint: "Плавная — мягкая синусоида; Удар — резкий прямоугольный стук (скважность ниже). При 30 Гц самый чёткий удар получается на 3–7.5 Гц; для резкого стука лучше release = 0.8–1.0.",
    par_pulse_depth_t: "Глубина пульсации",
    par_pulse_depth_d: "0% — ровная вибрация; 35% — мягкая модуляция; 100% — полный сброс в 0 между ударами.",
    par_pulse_duty_t: "Скважность импульса (доля включения)",
    par_pulse_duty_d: "Для формы «Удар»: доля времени, когда мотор включён (10–90%).",

    sec_spin_title: "Разгон и пробуксовка (правый курок RT)",
    sec_spin_sub: "Отклик правого курка на срыв ведущих колёс в пробуксовку",
    par_rt_slip_enabled_t: "Включить пробуксовку (RT)",
    par_rt_slip_enabled_d: "Выключает отклик RT на срыв колёс, оставляя обороты и другие эффекты.",
    par_throttle_dz_t: "Порог нажатия педали газа",
    par_throttle_dz_d: "Ниже этого нажатия (0–1) правый курок молчит.",
    par_slip_dz_rt_t: "Начало срыва колёс (скольжение)",
    par_slip_dz_rt_d: "С какого скольжения ведущих колёс начинается отклик; тот же порог, что у ABS.",
    par_rt_slip_full_t: "Полная пробуксовка при скольжении",
    par_rt_slip_full_d: "Скольжение, при котором пробуксовка выходит на полную силу.",
    par_rt_max_slip_t: "Сила полной пробуксовки (потолок RT)",
    par_rt_max_slip_d: "Максимальная сила, которую даёт пробуксовка на правом курке.",

    sec_rpm_title: "Обороты, красная зона и переключения (RT)",
    sec_rpm_sub: "Гул отсечки, ритмичный стук и короткий импульс при переключении вверх",
    par_rpm_enabled_t: "Включить красную зону (RT)",
    par_rpm_enabled_d: "Мягко предупреждает правым курком, когда обороты подходят к отсечке.",
    par_rpm_start_t: "Начало красной зоны",
    par_rpm_start_d: "С какой доли максимальных оборотов начинается предупреждение.",
    par_rpm_full_t: "Пик отсечки",
    par_rpm_full_d: "Доля оборотов, на которой отсечка выходит на полную силу.",
    par_rpm_rt_max_t: "Сила отсечки",
    par_rpm_rt_max_d: "Потолок выхода RT от красной зоны (0–255).",
    par_rpm_pulse_t: "Характер отсечки",
    par_rpm_pulse_d: "0 Гц — ровный гул; 5–10 Гц — ритмичный стук отсечки.",
    par_shift_enabled_t: "Импульс переключения передач",
    par_shift_enabled_d: "Короткий толчок RT при переключении вверх с нажатым газом.",
    par_shift_strength_t: "Сила импульса переключения",
    par_shift_strength_d: "Сила толчка RT при переключении (0–255); не зависит от потолка rt_max.",
    par_shift_ms_t: "Длительность импульса переключения",
    par_shift_ms_d: "Сколько миллисекунд держится толчок при переключении.",

    sec_top_title: "Предельная скорость",
    sec_top_sub: "Поведение на предельной скорости",
    par_top_enabled_t: "Включить эффект предельной скорости",
    par_top_enabled_d: "Добавляет вибрацию на высокой скорости и усиливает её у ограничителя.",
    par_top_start_t: "Скорость начала",
    par_top_start_d: "С какой скорости эффект начинает появляться.",
    par_top_full_t: "Полная скорость",
    par_top_full_d: "На какой скорости эффект выходит на полную силу.",
    top_target_label: "Куда отдавать эффект",
    top_target_rt: "Правый курок",
    top_target_grips: "Рукоятки",
    top_target_both: "Оба",
    top_target_hint: "Правый курок — только RT; рукоятки — обе L/R; оба — везде.",
    par_top_gain_t: "Сила эффекта",
    par_top_gain_d: "Прибавка к выходу в единицах 0–255 на полной скорости.",
    par_top_boost_t: "Усиление у ограничителя",
    par_top_boost_d: "Усиливает сигнал на высшей передаче с полным газом, когда скорость перестала расти, а обороты у потолка.",

    sec_rumble_title: "Дорожное покрытие, трава и поребрики (L/R)",
    sec_rumble_sub: "Гул покрытия и поребриков в левой и правой рукоятках",
    par_rumble_enabled_t: "Включить покрытие и поребрики",
    par_rumble_enabled_d: "Выключает гул от SurfaceRumble и поребриков, не трогая подвеску и дрифт.",
    par_rumble_gain_t: "Чувствительность и сила покрытия",
    par_rumble_gain_d: "Насколько громко рукоятки отзываются на траву, песок и поребрики.",
    par_grip_deadzone_t: "Порог фильтра шума",
    par_grip_deadzone_d: "Мелкая рябь асфальта ниже этого порога не вызывает вибрации.",
    par_rumble_min_speed_t: "Минимальная скорость покрытия",
    par_rumble_min_speed_d: "Ниже этой скорости покрытие молчит (7.2 км/ч ≈ 2 м/с — защита от ложного гула на стоянке).",

    sec_impact_title: "Подвеска и кочки (L/R)",
    sec_impact_sub: "Удары подвески и неровности в рукоятках",
    par_impact_enabled_t: "Включить подвеску и кочки",
    par_impact_enabled_d: "Выключает отклик на скачки подвески, не трогая покрытие и дрифт.",
    par_impact_gain_t: "Сила кочек",
    par_impact_gain_d: "Насколько сильно рукоятки отзываются на удары подвески.",
    par_impact_full_t: "Амплитуда полного хода подвески",
    par_impact_full_d: "Скачок подвески в сантиметрах, который даёт максимальный импульс.",
    par_spawn_ignore_t: "Задержка после респавна",
    par_spawn_ignore_d: "Сколько миллисекунд после появления машины игнорировать удары подвески.",

    sec_drift_title: "Дрифт и занос шин (L/R)",
    sec_drift_sub: "Отклик рукояток на снос и скольжение шин",
    par_drift_enabled_t: "Включить дрифт и занос шин",
    par_drift_enabled_d: "Выключает отклик рукояток на скольжение шин.",
    par_slip_deadzone_t: "Порог начала сноса",
    par_slip_deadzone_d: "С какого слипа шин начинается вибрация дрифта.",
    par_slip_full_t: "Полный снос",
    par_slip_full_d: "Слип, при котором дрифт выходит на полную силу.",
    par_slip_gain_t: "Сила дрифта",
    par_slip_gain_d: "Насколько ярко рукоятки передают занос.",
    par_drift_balance_t: "Разделение на левый и правый борт",
    par_drift_balance_d: "0% — дрифт одинаково в обе рукоятки; 100% — максимум в рукоятку со стороны заноса.",

    sec_crash_title: "Столкновения и аварии (L/R)",
    sec_crash_sub: "Резкий удар обеими рукоятками при столкновении или жёстком приземлении",
    par_crash_enabled_t: "Включить столкновения и аварии",
    par_crash_enabled_d: "Выключает ударную огибающую L/R, не меняя обычные эффекты рукояток.",
    par_crash_thr_t: "Порог перегрузки",
    par_crash_full_t: "Полная сила перегрузки",
    par_crash_max_t: "Потолок силы в аварии",
    par_crash_max_d: "Максимальная сила удара в рукоятках (до 255); 0 полностью отключает удар.",
    par_crash_hold_t: "Длительность удержания пика",
    par_crash_hold_d: "Сколько миллисекунд удар держится на пике.",
    par_crash_decay_t: "Время затухания",
    par_crash_decay_d: "За сколько миллисекунд после пика удар плавно сходит до нуля.",
    par_crash_balance_t: "Боковой баланс удара",
    par_crash_balance_d: "0% — удар одинаково в обе рукоятки; 100% — всей силой в сторону удара.",
    par_crash_impact_t: "Порог удара подвески",
    par_crash_impact_d: "Скачок подвески за кадр (в сантиметрах), который тоже считается ударом.",

    dbg_metrics_title: "Живые метрики",
    dbg_udp: "UDP пакетов/с",
    dbg_bad: "Брак пакетов",
    dbg_age: "Возраст пакета",
    dbg_rumble: "rumble",
    dbg_impact: "impact_m",
    dbg_crash: "crash_accel",
    dbg_speed: "speed_kmh",
    dbg_gear: "gear",
    dbg_hid_tx: "hid_tx/с",
    dbg_hid_err: "hid_err",
    dbg_max_write: "max_write_ms",
    dbg_hid_iface: "HID интерфейс",
    dbg_pause_scroll: "Пауза скролла",
    dbg_filter_all: "Все",
    dbg_filter_events: "События",
    dbg_filter_errors: "Ошибки",
    dbg_copy_log: "Копировать лог",
    dbg_open_log: "Открыть файл лога",
    dbg_clear: "Очистить",
    dbg_sim_start: "Симулятор FH6",
    dbg_sim_stop: "Остановить симулятор",
    dbg_log_empty: "Строк пока нет — запустите симулятор FH6 или подключите игру.",

    about_title: "О программе",
    about_sub: "Версия, автор, лицензия и ссылка на проект",
    about_version_prefix: "Бета 0.2 (v",
    about_author_label: "Автор",
    about_license_label: "Лицензия",
    about_license: "MIT License",
    about_fonts_note: "Встроенные шрифты Google Sans и JetBrains Mono используются по лицензии SIL OFL 1.1.",
    about_github_label: "GitHub",
    about_copy_link: "Копировать ссылку",
    about_copied: "Ссылка скопирована",

    set_ui_title: "Оформление",
    set_ui_sub: "Монохромная тема, шрифт, масштаб интерфейса и плавность анимаций",
    set_theme_label: "Тема",
    set_theme_dark: "Тёмная монохром",
    set_theme_light: "Светлая монохром",
    set_theme_hint: "Строгая чёрно-белая палитра без ярких акцентов; тёмная включена по умолчанию.",
    set_font_label: "Шрифт",
    set_font_google: "Google Sans",
    set_font_jetbrains: "JetBrains Mono",
    set_font_system: "Системный",
    set_font_hint: "Google Sans — интерфейс и JetBrains Mono — лог и числа; JetBrains Mono — весь интерфейс; Системный — Segoe UI и Consolas.",
    par_ui_scale_t: "Масштаб интерфейса",
    par_ui_scale_d: "Размер всех элементов окна от 85% до 130%.",
    par_ui_anim_t: "Плавные анимации",
    par_ui_anim_d: "Пружинные переключатели, плавные вкладки, карточки и шкалы; можно выключить для экономии ресурсов.",

    set_fh6_title: "Телеметрия FH6",
    set_fh6_sub: "Адрес Data Out, watchdog и памятка по настройке игры и Steam",
    set_bind_t: "Адрес и порт UDP (Data Out)",
    set_bind_d: "Куда игра отправляет телеметрию; порты 5200–5300 запрещены — их занимает сама Forza Horizon 6.",
    btn_apply_addr: "Применить адрес",
    set_watchdog_t: "Таймаут ожидания телеметрии",
    set_watchdog_d: "Если валидные пакеты не приходят дольше этого времени — все моторы мгновенно сбрасываются в 0.",
    memo_title: "Памятка: Forza Horizon 6 и Steam",
    memo_lines: &[
        "Forza Horizon 6 → Настройки → HUD и геймплей → Data Out:",
        "• Data Out = Вкл; IP = 127.0.0.1; порт = 20440 (не 5200–5300); формат Dash (324 байта), 60 Гц.",
        "• Vibration Scale = 0 — иначе игра параллельно шлёт свою XInput-вибрацию.",
        "Steam Input оставить включённым; выключить только вибрацию / Rumble в настройках контроллера Steam.",
        "Геймпад: USB или 2.4G-донгл (не Bluetooth), режим Xbox/XInput; в Flydigi Space Station включить «Allow third-party apps to take over».",
    ],

    set_hid_title: "Геймпад и HID",
    set_hid_sub: "Идентификаторы устройства, частота отправки, гистерезис и протокол",
    set_ids_t: "VID / PID контроллера (hex)",
    set_ids_d: "По умолчанию Flydigi Vader 5 Pro: VID 37D7, PID 2401. Меняйте только для нестандартной прошивки или другого устройства.",
    btn_apply_ids: "Применить VID/PID",
    par_send_rate_t: "Частота отправки вибрации",
    par_send_rate_d: "15–60 Гц: 30 Гц — оптимальный баланс плавности и низкой нагрузки на HID.",
    par_hid_delta_t: "Гистерезис отправки (hid_min_delta)",
    par_hid_delta_d: "Не отправлять новый пакет, пока ни один мотор не изменился хотя бы на столько единиц (0–255).",
    par_keepalive_t: "Повтор пакета (keepalive)",
    par_keepalive_d: "Как часто повторять последний пакет, пока моторы активны; в простое нули не шлются.",
    par_report_id_t: "Report ID",
    par_report_id_d: "Первый байт HID-отчёта: 0 — стандартный Vader 5, 3 — для экспериментов.",
    par_checksum_t: "Контрольная сумма отчёта",
    par_checksum_d: "Добавлять сумму байтов в отчёт; для стоковой прошивки 7.1.5.4 через донгл не требуется.",
    btn_reconnect: "Переподключить контроллер",

    set_files_title: "Файлы",
    set_files_sub: "Сохранение config.json, запись лога и служебные действия",
    par_log_file_t: "Записывать лог в vader5-fh6.log",
    par_log_file_d: "Дублировать все строки лога в файл рядом с программой (ротация после 5 МБ).",
    btn_save_cfg: "Сохранить config.json",
    btn_reload_cfg: "Перезагрузить из файла",
    btn_open_folder: "Открыть папку программы",
    btn_reset_all: "Сбросить всё к оптимальным дефолтам",
    files_hint: "Изменения применяются на лету и сохраняются в config.json при выходе или по кнопке «Сохранить config.json».",

    err_prefix: "Ошибка:",
    toast_addr_applied: "Адрес UDP применён",
    toast_ids_applied: "VID/PID применены — контроллер переподключится",
    toast_reconnecting: "Переподключаю контроллер…",
    toast_saved: "config.json сохранён",
    toast_reloaded: "config.json перечитан с диска",
    toast_reset: "Сброшено к основному пресету",
    toast_undo: "Предыдущие настройки восстановлены",
    toast_log_disabled: "Файл лога отключён (включите запись в Настройках)",
    toast_log_cleared: "Экранный лог очищен",
    now_not_found: "Сейчас: не найден",
};

/// Translates known Russian error templates from `net.rs`, `config.rs` and
/// `runtime.rs` for the English UI, preserving ports, paths and OS error text.
/// Russian output is returned unchanged.
pub fn localize_error(err: &str, lang: Lang) -> String {
    if !lang.is_en() {
        return err.to_string();
    }
    if let Some(rest) = err.strip_prefix("не удалось занять UDP ") {
        if let Some(rest) =
            rest.strip_suffix(". Возможно, порт уже занят другим экземпляром утилиты")
        {
            if let Some((addr, sys)) = rest.split_once(": ") {
                return format!(
                    "could not bind UDP {addr}: {sys}. The port may already be in use by another instance of the utility"
                );
            }
        }
    }
    if let Some(rest) = err.strip_prefix("некорректный bind_addr '") {
        if let Some(rest) = rest.strip_suffix(" (нужен IP:порт)") {
            if let Some((addr, parse)) = rest.split_once("': ") {
                return format!("invalid bind_addr '{addr}': {parse} (expected IP:port)");
            }
        }
    }
    if err == "bind_addr: порт 0 не подходит, укажите например 127.0.0.1:20440"
    {
        return "bind_addr: port 0 is not valid, use for example 127.0.0.1:20440".to_string();
    }
    if let Some(rest) = err.strip_prefix("порт ") {
        if let Some(port) = rest.strip_suffix(
            " находится в диапазоне 5200–5300, который FH6 занимает своим исходящим сокетом; выберите 127.0.0.1:20440",
        ) {
            return format!(
                "port {port} is in the 5200–5300 range reserved by FH6 for its outgoing socket; choose 127.0.0.1:20440"
            );
        }
    }
    if let Some(rest) = err.strip_prefix("не удалось настроить новый UDP-сокет: ")
    {
        if let Some((sys, old)) = rest.split_once("; адрес не изменён, остаётся ")
        {
            return format!(
                "could not set up the new UDP socket: {sys}; address unchanged, keeping {old}"
            );
        }
    }
    if let Some(rest) = err.strip_prefix("новый bind_addr '") {
        if let Some(rest) = rest.strip_suffix(").") {
            if let Some((addr, rest)) = rest.split_once("' не применён: ") {
                if let Some((sys, old)) = rest.split_once(". Остаётся прежний адрес (")
                {
                    return format!(
                        "new bind_addr '{addr}' was not applied: {sys}. Keeping the previous address ({old})."
                    );
                }
            }
        }
    }
    if let Some(rest) = err.strip_prefix("не удалось перевести UDP-сокет в nonblocking: ")
    {
        return format!("could not switch the UDP socket to nonblocking: {rest}");
    }
    if let Some(rest) = err.strip_prefix("сериализация config.json: ") {
        return format!("serializing config.json: {rest}");
    }
    // `load()` wraps parse errors as "{e} в {path}".
    if let Some((head, path)) = err.rsplit_once(" в ") {
        if head.starts_with("некорректный JSON: ") {
            return format!("{} in {path}", localize_error(head, lang));
        }
    }
    if let Some(rest) = err.strip_prefix("некорректный JSON: ") {
        return format!("invalid JSON: {rest}");
    }
    for (ru, en) in [
        ("не удалось прочитать ", "could not read "),
        ("не удалось создать ", "could not create "),
        ("не удалось записать ", "could not write "),
        ("не удалось заменить ", "could not replace "),
    ] {
        if let Some(rest) = err.strip_prefix(ru) {
            if let Some((path, sys)) = rest.split_once(": ") {
                return format!("{en}{path}: {sys}");
            }
        }
    }
    if let Some(path) = err.strip_suffix(" удалён или недоступен; оставляю прежний конфиг")
    {
        return format!("{path} was removed or is unavailable; keeping the previous config");
    }
    err.to_string()
}

static EN: S = S {
    lang: Lang::En,
    app_title: "Vader5Pro Haptic Manager for FH6",
    subtitle: "Four-channel haptics for Flydigi Vader 5 Pro driven by Forza Horizon 6 telemetry",
    tab_main: "Main",
    tab_debug: "Debug Log",
    tab_settings: "Settings",

    status_title: "STATUS",
    badge_sim: "● FH6 Simulator",
    badge_test: "● Motor test",
    tile_gamepad: "GAMEPAD",
    tile_game: "GAME",
    tile_speed: "SPEED",
    tile_gear_rpm: "GEAR / RPM",
    hid_connected: "Connected",
    hid_not_found: "Not found",
    hid_connect_hint: "Connect via USB or the 2.4G dongle",
    game_waiting: "Waiting for FH6",
    game_in_race: "In race",
    game_in_menu: "In menu",
    game_menu_sub: "Data Out is live, game is in a menu or paused",
    speed_placeholder: "—",
    speed_menu_sub: "Start driving in the game",

    motors_title: "Motors Now",
    motor_left: "Left grip",
    motor_right: "Right grip",
    motor_lt: "Left trigger LT",
    motor_rt: "Right trigger RT",
    test_title: "Motor test",
    test_all: "Test all",
    test_l: "Test L",
    test_r: "Test R",
    test_lt: "Test LT",
    test_rt: "Test RT",
    test_stop: "Stop (0)",
    presets_title: "Presets",
    preset_default: "Default",
    preset_dry: "Dry Track",
    preset_drift: "Drift & Gravel",
    preset_comfort: "Smooth Comfort",
    preset_reset: "Reset",
    preset_undo: "Undo",

    unit_ms: "ms",
    unit_kmh: "km/h",
    unit_hz: "Hz",
    unit_ms2: "m/s²",
    unit_cm: "cm",
    unit_percent: "%",

    sec_power_title: "Output limits & response curves",
    sec_power_sub: "L/R, LT and RT strength limits, start thresholds and response curves",
    par_grip_max_t: "L/R grip output limit",
    par_grip_max_d: "Maximum vibration strength of the left and right grips (0–255).",
    par_lt_max_t: "Left trigger (LT) output limit",
    par_lt_max_d: "Maximum braking and ABS strength on the left trigger.",
    par_rt_max_t: "Right trigger (RT) output limit",
    par_rt_max_d: "Maximum wheelspin, RPM and other effect strength on the right trigger.",
    par_grip_min_t: "L/R start threshold",
    par_grip_min_d: "Below this level the grips stay silent, removing faint buzzing.",
    par_lt_min_t: "LT start threshold",
    par_lt_min_d: "The left trigger does not start below this level.",
    par_rt_min_t: "RT start threshold",
    par_rt_min_d: "The right trigger does not start below this level.",
    par_grip_gamma_t: "L/R response curve",
    par_grip_gamma_d: "Higher values give a softer start and a steeper rise to maximum.",
    par_lt_gamma_t: "LT response curve",
    par_lt_gamma_d: "Higher values soften the start of braking and sharpen the top end.",
    par_rt_gamma_t: "RT response curve",
    par_rt_gamma_d: "Higher values soften the start of wheelspin and sharpen the top end.",
    par_grip_gain_t: "Grip master gain",
    par_grip_gain_d: "Multiplier for all L/R effects; 0 disables both grips completely.",

    sec_smooth_title: "Smoothing & response (independent)",
    sec_smooth_sub: "LT, RT and grips are smoothed separately: you can soften only LT ABS without dulling RT or grips",
    btn_smooth_reset: "Remove all smoothing (1.0)",
    group_lt: "Left trigger LT (braking / ABS)",
    group_rt: "Right trigger RT (wheelspin / RPM)",
    group_grips: "L/R grips (surface, suspension, drift)",
    par_lt_attack_t: "LT attack",
    par_lt_attack_d: "Rise fraction per tick: 1.0 is instant, 0.3 is soft and smooth.",
    par_lt_release_t: "LT release",
    par_lt_release_d: "Fall speed: 1.0 drops to zero immediately, 0.12 leaves a smooth tail.",
    par_lt_slew_t: "LT rise limit per tick",
    par_lt_slew_d: "Maximum increase per tick; 255 means unlimited.",
    par_rt_attack_t: "RT attack",
    par_rt_attack_d: "Rise fraction per tick: 1.0 is instant, 0.5 is softer.",
    par_rt_release_t: "RT release",
    par_rt_release_d: "Fall speed: 1.0 drops to zero immediately, 0.2 fades smoothly.",
    par_rt_slew_t: "RT rise limit per tick",
    par_rt_slew_d: "Maximum increase per tick; 255 means unlimited.",
    par_grip_attack_t: "L/R attack",
    par_grip_attack_d: "Rise fraction per tick: 0.36 is the calibrated default, 1.0 disables smoothing.",
    par_grip_release_t: "L/R release",
    par_grip_release_d: "Fall speed: 0.18 leaves a smooth tail, 1.0 drops immediately.",

    sec_abs_title: "Braking & ABS (left trigger LT)",
    sec_abs_sub: "When and how strongly the left trigger pulses under braking",
    par_lt_enabled_t: "Enable braking & ABS (LT)",
    par_lt_enabled_d: "Disables the left trigger completely without affecting other motors.",
    par_brake_dz_t: "Brake pedal threshold",
    par_brake_dz_d: "Below this pedal travel (0–1) the left trigger stays silent.",
    par_slip_dz_lt_t: "Slip activation threshold",
    par_slip_dz_lt_d: "Tire slip where ABS starts; shared with RT wheelspin.",
    par_lt_slip_full_t: "Full lock slip threshold",
    par_lt_slip_full_d: "Slip value at which braking reaches full strength.",
    par_lt_abs_pulse_t: "ABS pulse frequency",
    par_lt_abs_pulse_d: "0 gives steady vibration; 6–12 Hz adds a neat ABS chatter under lockup (default 7.5 Hz).",
    pulse_shape_label: "Pulse shape",
    pulse_shape_smooth: "Smooth",
    pulse_shape_punch: "Punch",
    pulse_shape_hint: "Smooth is a soft sine wave; Punch is a sharp square knock (duty below). At 30 Hz the clearest knock is around 3–7.5 Hz; for the sharpest punch use release = 0.8–1.0.",
    par_pulse_depth_t: "Pulse depth",
    par_pulse_depth_d: "0% gives steady vibration; 35% is soft modulation; 100% drops fully to 0 between hits.",
    par_pulse_duty_t: "Pulse duty (on-time share)",
    par_pulse_duty_d: "For the Punch shape: share of each period when the motor is on (10–90%).",

    sec_spin_title: "Acceleration & wheelspin (right trigger RT)",
    sec_spin_sub: "Right trigger response when the driven wheels break traction",
    par_rt_slip_enabled_t: "Enable wheelspin (RT)",
    par_rt_slip_enabled_d: "Disables the RT wheelspin response while keeping RPM and other effects.",
    par_throttle_dz_t: "Throttle pedal threshold",
    par_throttle_dz_d: "Below this pedal travel (0–1) the right trigger stays silent.",
    par_slip_dz_rt_t: "Wheelspin trigger (slip)",
    par_slip_dz_rt_d: "Driven-wheel slip where the response starts; same threshold as ABS.",
    par_rt_slip_full_t: "Full wheelspin slip threshold",
    par_rt_slip_full_d: "Slip value at which wheelspin reaches full strength.",
    par_rt_max_slip_t: "Full wheelspin strength (RT limit)",
    par_rt_max_slip_d: "Maximum strength the wheelspin effect can produce on the right trigger.",

    sec_rpm_title: "RPM, redline & shifts (RT)",
    sec_rpm_sub: "Redline hum, rhythmic limiter pulse and a short kick on upshifts",
    par_rpm_enabled_t: "Enable redline warning (RT)",
    par_rpm_enabled_d: "Gently warns through the right trigger as RPM approaches the limiter.",
    par_rpm_start_t: "Redline start",
    par_rpm_start_d: "Fraction of maximum RPM where the warning begins.",
    par_rpm_full_t: "Redline peak",
    par_rpm_full_d: "RPM fraction where the redline effect reaches full strength.",
    par_rpm_rt_max_t: "Redline strength",
    par_rpm_rt_max_d: "RT ceiling from the redline effect (0–255).",
    par_rpm_pulse_t: "Redline character",
    par_rpm_pulse_d: "0 Hz is a steady hum; 5–10 Hz gives a rhythmic limiter pulse.",
    par_shift_enabled_t: "Gear shift pulse",
    par_shift_enabled_d: "Short RT kick on upshifts while the throttle is held.",
    par_shift_strength_t: "Shift pulse strength",
    par_shift_strength_d: "RT kick strength on shifts (0–255); independent of the rt_max ceiling.",
    par_shift_ms_t: "Shift pulse duration",
    par_shift_ms_d: "How many milliseconds the shift kick lasts.",

    sec_top_title: "Top Speed",
    sec_top_sub: "Haptics near top speed",
    par_top_enabled_t: "Enable top-speed effect",
    par_top_enabled_d: "Adds vibration at high speed and strengthens it at the limiter.",
    par_top_start_t: "Start speed",
    par_top_start_d: "Speed at which the effect begins to fade in.",
    par_top_full_t: "Full speed",
    par_top_full_d: "Speed at which the effect reaches full strength.",
    top_target_label: "Effect target",
    top_target_rt: "Right trigger",
    top_target_grips: "Grips",
    top_target_both: "Both",
    top_target_hint: "Right trigger sends RT only; Grips sends both L/R; Both sends everywhere.",
    par_top_gain_t: "Effect strength",
    par_top_gain_d: "Output gain in 0–255 units at full speed.",
    par_top_boost_t: "Limiter boost",
    par_top_boost_d: "Boosts the signal in top gear at full throttle when speed stops rising and RPM is near the ceiling.",

    sec_rumble_title: "Surface, grass & kerbs (L/R)",
    sec_rumble_sub: "Surface rumble and kerb hum in the left and right grips",
    par_rumble_enabled_t: "Enable surface & kerbs",
    par_rumble_enabled_d: "Disables SurfaceRumble and kerb hum without affecting suspension or drift.",
    par_rumble_gain_t: "Surface sensitivity & strength",
    par_rumble_gain_d: "How strongly the grips respond to grass, gravel and kerbs.",
    par_grip_deadzone_t: "Noise filter threshold",
    par_grip_deadzone_d: "Fine asphalt ripple below this threshold never triggers vibration.",
    par_rumble_min_speed_t: "Minimum surface speed",
    par_rumble_min_speed_d: "Below this speed surface rumble is muted (7.2 km/h ≈ 2 m/s prevents a false hum at standstill).",

    sec_impact_title: "Suspension & bumps (L/R)",
    sec_impact_sub: "Suspension jolts and road bumps in the grips",
    par_impact_enabled_t: "Enable suspension & bumps",
    par_impact_enabled_d: "Disables suspension-impact response without affecting surface or drift.",
    par_impact_gain_t: "Bump strength",
    par_impact_gain_d: "How strongly the grips respond to suspension impacts.",
    par_impact_full_t: "Full suspension travel amplitude",
    par_impact_full_d: "Suspension jump in centimetres that produces a full-strength impact.",
    par_spawn_ignore_t: "Delay after respawn",
    par_spawn_ignore_d: "How many milliseconds to ignore suspension impacts after the car appears.",

    sec_drift_title: "Drift & tire slip (L/R)",
    sec_drift_sub: "Grip response to slides and tire slip",
    par_drift_enabled_t: "Enable drift & tire slip",
    par_drift_enabled_d: "Disables grip response to tire slip.",
    par_slip_deadzone_t: "Drift start threshold",
    par_slip_deadzone_d: "Tire slip at which drift vibration begins.",
    par_slip_full_t: "Full slide",
    par_slip_full_d: "Slip value at which drift reaches full strength.",
    par_slip_gain_t: "Drift strength",
    par_slip_gain_d: "How vividly the grips convey a slide.",
    par_drift_balance_t: "Left / right balance",
    par_drift_balance_d: "0% sends drift equally to both grips; 100% sends maximum to the side that slides.",

    sec_crash_title: "Collisions & crashes (L/R)",
    sec_crash_sub: "A sharp jolt in both grips on a collision or hard landing",
    par_crash_enabled_t: "Enable collisions & crashes",
    par_crash_enabled_d: "Disables the L/R crash envelope without changing normal grip effects.",
    par_crash_thr_t: "Overload threshold",
    par_crash_full_t: "Full overload strength",
    par_crash_max_t: "Crash output ceiling",
    par_crash_max_d: "Maximum crash strength in the grips (up to 255); 0 disables the impact.",
    par_crash_hold_t: "Peak hold time",
    par_crash_hold_d: "How many milliseconds the impact holds at its peak.",
    par_crash_decay_t: "Decay time",
    par_crash_decay_d: "How many milliseconds the impact fades from peak to zero.",
    par_crash_balance_t: "Impact side balance",
    par_crash_balance_d: "0% hits both grips equally; 100% sends the full bias to the side of impact.",
    par_crash_impact_t: "Suspension impact threshold",
    par_crash_impact_d: "Suspension jump per frame (centimetres) that also counts as a crash.",

    dbg_metrics_title: "Live Metrics",
    dbg_udp: "UDP packets/s",
    dbg_bad: "Bad packets",
    dbg_age: "Packet age",
    dbg_rumble: "rumble",
    dbg_impact: "impact_m",
    dbg_crash: "crash_accel",
    dbg_speed: "speed_kmh",
    dbg_gear: "gear",
    dbg_hid_tx: "hid_tx/s",
    dbg_hid_err: "hid_err",
    dbg_max_write: "max_write_ms",
    dbg_hid_iface: "HID interface",
    dbg_pause_scroll: "Pause scroll",
    dbg_filter_all: "All",
    dbg_filter_events: "Events",
    dbg_filter_errors: "Errors",
    dbg_copy_log: "Copy log",
    dbg_open_log: "Open log file",
    dbg_clear: "Clear",
    dbg_sim_start: "FH6 Simulator",
    dbg_sim_stop: "Stop simulator",
    dbg_log_empty: "No entries yet — run the FH6 simulator or start the game.",

    about_title: "About",
    about_sub: "Version, author, license and project link",
    about_version_prefix: "Beta 0.2 (v",
    about_author_label: "Author",
    about_license_label: "License",
    about_license: "MIT License",
    about_fonts_note: "Bundled Google Sans and JetBrains Mono fonts are used under the SIL Open Font License 1.1.",
    about_github_label: "GitHub",
    about_copy_link: "Copy link",
    about_copied: "Link copied",

    set_ui_title: "Appearance",
    set_ui_sub: "Monochrome theme, font, interface scale and animation smoothness",
    set_theme_label: "Theme",
    set_theme_dark: "Dark monochrome",
    set_theme_light: "Light monochrome",
    set_theme_hint: "Strict black-and-white palette with no bright accents; dark is enabled by default.",
    set_font_label: "Font",
    set_font_google: "Google Sans",
    set_font_jetbrains: "JetBrains Mono",
    set_font_system: "System",
    set_font_hint: "Google Sans for UI with JetBrains Mono for log and numbers; JetBrains Mono for the whole UI; System uses Segoe UI and Consolas.",
    par_ui_scale_t: "Interface scale",
    par_ui_scale_d: "Size of all window elements from 85% to 130%.",
    par_ui_anim_t: "Smooth animations",
    par_ui_anim_d: "Springy switches, smooth tabs, cards and motor bars; turn off to save resources.",

    set_fh6_title: "FH6 Telemetry",
    set_fh6_sub: "Data Out address, watchdog and a checklist for the game and Steam",
    set_bind_t: "UDP address & port (Data Out)",
    set_bind_d: "Where the game sends telemetry; ports 5200–5300 are forbidden because Forza Horizon 6 uses them itself.",
    btn_apply_addr: "Apply address",
    set_watchdog_t: "Telemetry timeout",
    set_watchdog_d: "If no valid packet arrives for longer than this, all motors reset to 0 immediately.",
    memo_title: "Checklist: Forza Horizon 6 & Steam",
    memo_lines: &[
        "Forza Horizon 6 → Settings → HUD and Gameplay → Data Out:",
        "• Data Out = On; IP = 127.0.0.1; port = 20440 (not 5200–5300); format Dash (324 bytes), 60 Hz.",
        "• Vibration Scale = 0 — otherwise the game also sends its own XInput vibration.",
        "Keep Steam Input enabled; disable only Rumble / Vibration in the Steam controller settings for this game.",
        "Controller: USB or 2.4G dongle (not Bluetooth), Xbox/XInput mode; enable “Allow third-party apps to take over” in Flydigi Space Station.",
    ],

    set_hid_title: "Controller & HID",
    set_hid_sub: "Device IDs, send rate, hysteresis and protocol",
    set_ids_t: "Controller VID / PID (hex)",
    set_ids_d: "Defaults for Flydigi Vader 5 Pro: VID 37D7, PID 2401. Change only for custom firmware or another device.",
    btn_apply_ids: "Apply VID/PID",
    par_send_rate_t: "Vibration send rate",
    par_send_rate_d: "15–60 Hz: 30 Hz is the best balance of smoothness and low HID load.",
    par_hid_delta_t: "Send hysteresis (hid_min_delta)",
    par_hid_delta_d: "Skip a new packet until at least one motor changes by this many units (0–255).",
    par_keepalive_t: "Packet repeat (keepalive)",
    par_keepalive_d: "How often to repeat the last packet while motors are active; idle zeros are not sent.",
    par_report_id_t: "Report ID",
    par_report_id_d: "First byte of the HID report: 0 for stock Vader 5, 3 for experiments.",
    par_checksum_t: "Report checksum",
    par_checksum_d: "Append the byte sum to the report; not needed for stock 7.1.5.4 over the dongle.",
    btn_reconnect: "Reconnect controller",

    set_files_title: "Files",
    set_files_sub: "Saving config.json, log file and maintenance actions",
    par_log_file_t: "Write log to vader5-fh6.log",
    par_log_file_d: "Duplicate all log lines to a file next to the program (rotates after 5 MB).",
    btn_save_cfg: "Save config.json",
    btn_reload_cfg: "Reload from file",
    btn_open_folder: "Open program folder",
    btn_reset_all: "Reset everything to optimal defaults",
    files_hint: "Changes apply instantly and are saved to config.json on exit or via “Save config.json”.",

    err_prefix: "Error:",
    toast_addr_applied: "UDP address applied",
    toast_ids_applied: "VID/PID applied — controller will reconnect",
    toast_reconnecting: "Reconnecting controller…",
    toast_saved: "config.json saved",
    toast_reloaded: "config.json reloaded from disk",
    toast_reset: "Reset to the Default preset",
    toast_undo: "Previous settings restored",
    toast_log_disabled: "Log file is disabled (enable it in Settings)",
    toast_log_cleared: "On-screen log cleared",
    now_not_found: "Now: not found",
};
