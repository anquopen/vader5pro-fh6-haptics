# Changelog

## v0.2.0-beta

### English

**New & Improved**
- **Pulse shaping ("jackhammer" mode)** for both LT ABS (`lt_abs_pulse_*`) and RT redline (`rpm_pulse_*`): choose waveform (`sine` / `square`), modulation depth (`0–100%`, down to full off between hits), and duty cycle (`10–90%` for square wave).
- **Decoupled upshift kick:** `shift_pulse_strength` (0–255) is now overlaid on top of normal RT smoothing and is no longer capped by `rt_max`.
- **Updated Default preset** tuned on live FH6 telemetry: punchier RT (`rt_max=140`, `rt_min_active=16`, `rt_gamma=1.6`, `rt_release=0.8`, `rt_slip_full=18.0`, `rpm_start_ratio=0.92`, `rpm_full_ratio=0.97`, `rpm_rt_max=75`, `rpm_pulse_hz=7.5`, `shift_pulse_enabled=true`, `shift_pulse_strength=140`, `shift_pulse_ms=65`), clearer 7.5 Hz ABS pulse on LT (`lt_slip_full=4.0`, `lt_gamma=1.0`, `lt_attack=1.0`, `lt_release=0.8`, `lt_slew_up=255.0`), and stronger road rumble (`grip_rumble_gain=0.5`).
- **Updated named presets:** `Dry Track`, `Drift & Gravel`, and `Smooth Comfort` updated; GUI slider ranges for `rt_slip_full` and `grip_slip_full` expanded so wide Drift values (`30.0` / `35.0`) are no longer clamped.
- **Preset Undo & backup:** switching a preset or resetting now saves the previous config to `config.json.bak` and exposes an Undo button.
- **`Stop (0)` hold:** pressing Stop during a race now holds all motors at zero for 500 ms instead of a single tick.
- **Peak levels in logs:** `[status]` lines now print per-second peak outputs (`pk L/R/LT/RT`) alongside current values.
- **English error localization:** UDP socket and config errors now display in English when the UI language is set to EN.

**Fixes**
- **No lost telemetry peaks between ticks:** `observe_packet` now accumulates slip, rumble, and suspension deltas between 30 Hz ticks (handles `TimestampMS` wrap and ignores `> 200 ms` gaps).
- **Gear `11` (neutral / mid-shift) ignored** for shift kicks, redline, and top-speed limiter boost — prevents false kicks on `4 -> 11 -> 3` while keeping valid `3 -> 11 -> 4` upshifts.
- **Frame-rate-independent smoothing** normalized to a 30 Hz reference (`slew_up = 255` stays unlimited at 60 Hz).
- **Safe & atomic config handling:** `config.json` is written atomically (temp + `sync_all` + rename), and invalid hand-edited JSON is no longer overwritten on exit.
- **Bind error & watcher fixes:** failed `bind_addr` changes no longer block other slider edits or poison saved config; `bind_error` stays visible until bind succeeds; saving no longer gets reverted by the file watcher; external edits sync back to the GUI.
- **GUI polish:** clicking a numeric badge and blurring without edits no longer snaps `7.2 -> 7.0` or `0.32 -> 0.30`; `detect_preset` compares floats with tolerance (`1e-4`); Debug Log only copies lines when the ring buffer revision changes.
- **CLI `--test`** now reads `vid`, `pid`, `report_id`, and `with_checksum` from `config.json` (with CLI flag overrides).
- **`CrashAccelEstimator`** now uses `wrapping_sub` for `TimestampMS` overflow.

**Build, Packaging & Docs**
- Added `+crt-static` for MSVC builds (portable exe without `vcruntime140.dll`).
- Added `trim-paths = "object"` in `[profile.release]` (Rust 1.101+) to strip local file paths from release binaries.
- Added GitHub Actions workflow (`.github/workflows/build.yml`) with fmt, test, release build, SHA-256, build provenance attestation, and draft releases on `v*` tags.
- Fixed the README disclaimer casing test (`not affiliated...`).
- Corrected Google Sans copyright notice (`2025 The Google Sans Project Authors`) and bundled font licenses (`OFL-*.txt` + `epaint_default_fonts`: Hack, Noto Emoji, Ubuntu Light, emoji-icon-font) in the repo and release archive.
- Updated wording: `"dedicated HID writer thread"` and factual process/file/memory wording instead of claiming guaranteed online safety.
- Added screenshots to README.

**Known / Feedback Welcome**
- `crash_accel` still uses raw `hypot(Ax, Az)`, so sustained high-G corners (> 4.3 G) in high-downforce cars may trigger the crash overlay; feedback from live testing is welcome.

---

### Русский

**Новое и улучшенное**
- **Настройка формы пульсации («отбойный молоток»)** для ABS на LT (`lt_abs_pulse_*`) и отсечки на RT (`rpm_pulse_*`): форма (`sine` — плавная / `square` — удар), глубина (`0–100%`, вплоть до полного сброса в `0` между ударами) и скважность (`10–90%` для «Удар»).
- **Независимый пинок переключения:** `shift_pulse_strength` (0–255) накладывается поверх сглаженного RT и больше не ограничен `rt_max`.
- **Обновлённый пресет Default / Основной** (по живому логу FH6): мощнее и собраннее RT (`rt_max=140`, `rt_min_active=16`, `rt_gamma=1.6`, `rt_release=0.8`, `rt_slip_full=18.0`, `rpm_start_ratio=0.92`, `rpm_full_ratio=0.97`, `rpm_rt_max=75`, `rpm_pulse_hz=7.5`, `shift_pulse_enabled=true`, `shift_pulse_strength=140`, `shift_pulse_ms=65`), читаемый ABS-пульс 7.5 Гц на LT (`lt_slip_full=4.0`, `lt_gamma=1.0`, `lt_attack=1.0`, `lt_release=0.8`, `lt_slew_up=255.0`), заметнее румбл покрытия (`grip_rumble_gain=0.5`).
- **Обновлены пресеты** `Сухой спорт`, `Дрифт и гравий` и `Мягкий комфорт`; в GUI расширены диапазоны ползунков `rt_slip_full` и `grip_slip_full`, чтобы значения Дрифта (`30.0` / `35.0`) не обрезались.
- **Отмена пресета и бэкап:** перед сменой пресета или сбросом старые настройки сохраняются в `config.json.bak` и доступна кнопка «Отменить».
- **Удержание «Стоп (0)»:** в заезде моторы удерживаются в нуле 500 мс вместо одного тика.
- **Пиковые значения в логе:** в строках `[status]` добавлены секундные максимумы (`pk L/R/LT/RT`).
- **Перевод ошибок на EN:** ошибки сокета и конфига локализуются при английском языке интерфейса.

**Исправления**
- **Не теряются пики между тиками:** `observe_packet` копит максимумы слипа, румбла и хода подвески между 30 Гц тиками (с учётом переполнения `TimestampMS` и фильтрацией разрывов `> 200 мс`).
- **Игнорирование `gear >= 11` (нейтраль / момент переключения)** для толчка переключения, красной зоны и ограничителя скорости — нет ложных толчков на `4 -> 11 -> 3`, настоящие апшифты `3 -> 11 -> 4` сохраняются.
- **Сглаживание не зависит от `send_rate_hz`** (нормировано к 30 Гц; лимит `255` остаётся безлимитным на 60 Гц).
- **Безопасная и атомарная работа с `config.json`:** запись через temp + `sync_all` + rename; битый JSON при выходе не перезаписывается.
- **Ошибки bind и watcher:** неудачная смена `bind_addr` не блокирует правки слайдеров и не портит рабочий адрес; `bind_error` не стирается до реального успеха; кнопка «Сохранить» не откатывает следующую правку; внешние правки файла подхватываются в GUI.
- **Мелочи GUI:** клик по числу на слайдере без правок не меняет `7.2 -> 7.0` и `0.32 -> 0.30`; `detect_preset` сравнивает `f32` с допуском `1e-4`; вкладка «Дебаг-лог» копирует строки только при изменении ревизии буфера.
- **CLI `--test`** читает `vid`, `pid`, `report_id` и `with_checksum` из `config.json` (флаги CLI имеют приоритет).
- **`CrashAccelEstimator`** использует `wrapping_sub` для переполнения `TimestampMS`.

**Сборка, упаковка и документация**
- Добавлен `+crt-static` для MSVC (портативный exe без `vcruntime140.dll`).
- Добавлен `trim-paths = "object"` в `[profile.release]` (Rust 1.101+) — локальные пути больше не попадают в exe.
- Добавлен workflow GitHub Actions (`.github/workflows/build.yml`): `fmt`, `test`, release-сборка, SHA-256, build provenance attestation и черновик релиза по тегу `v*`.
- Исправлен регистр строки дисклеймера для теста README (`not affiliated...`).
- Поправлен копирайт Google Sans (`2025 The Google Sans Project Authors`), лицензии `OFL-*.txt` и шрифтов `epaint_default_fonts` (`Hack`, `Noto Emoji`, `Ubuntu Light`, `emoji-icon-font`) добавлены в репозиторий и архив.
- Уточнены формулировки: «выделенный поток записи в HID» и честное описание работы без доступа к процессам, файлам и памяти игры (вместо гарантии «безопасно для онлайна»).
- В README добавлены скриншоты.

**Известные нюансы**
- `crash_accel` сейчас считается по сырому `hypot(Ax, Az)` — в быстрых поворотах с перегрузкой > 4.3 G на машинах с высокой прижимной силой возможны срабатывания удара.
