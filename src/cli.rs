//! Console frontend shared by `vader5-fh6-cli` and the GUI binary's legacy CLI flags
//! (`--test`, `--dump-udp`, `--mock-fh6`, `--help`, normal console mode).

use crate::config::{self, Config, ConfigWatcher};
use crate::haptics::{
    crash_envelope_ticks, CrashAccelEstimator, HapticsEngine, CH_LEFT_GRIP, CH_LEFT_TRIGGER,
    CH_RIGHT_GRIP, CH_RIGHT_TRIGGER,
};
use crate::hid::{self, HidLink, WRITE_LEN};
#[cfg(test)]
use crate::keeper::WriteStatsWindow;
use crate::keeper::{maybe_send, HidKeeper};
use crate::logging;
#[cfg(test)]
use crate::metrics::PeakSnapshot;
use crate::metrics::{current_gear, current_speed_kmh, StatusPeaks};
use crate::mock::{mock_frame, MockPhase, MOCK_PHASES, MOCK_UDP_HZ};
use crate::net::{bind_udp, loopback_target};
use crate::telemetry::{parse_fh6_packet, Telemetry, PACKET_LEN};
use crate::{config_path, log_error, log_info, log_path, log_warn};
use hidapi::HidApi;
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static STOP: AtomicBool = AtomicBool::new(false);

fn stop_requested() -> bool {
    STOP.load(Ordering::SeqCst)
}

#[cfg(windows)]
mod platform {
    use super::{Ordering, STOP};
    use std::time::Duration;

    type HandlerRoutine = Option<unsafe extern "system" fn(u32) -> i32>;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler_routine: HandlerRoutine, add: i32) -> i32;
        fn SetConsoleOutputCP(w_code_page: u32) -> i32;
        fn SetConsoleCP(w_code_page: u32) -> i32;
        fn AttachConsole(process_id: u32) -> i32;
    }

    /// Make Russian console text readable in both Windows Terminal and conhost.
    pub fn init_console() {
        unsafe {
            SetConsoleOutputCP(65001);
            SetConsoleCP(65001);
        }
    }

    /// GUI subsystem binary: when invoked with legacy CLI flags from a terminal,
    /// attach to the parent console so `--test`, `--dump-udp`, `--mock-fh6`
    /// and `--help` print visible output.
    pub fn attach_parent_console() {
        const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }

    unsafe extern "system" fn ctrl_handler(ctrl_type: u32) -> i32 {
        STOP.store(true, Ordering::SeqCst);
        match ctrl_type {
            // CTRL_C_EVENT, CTRL_BREAK_EVENT: let the main loop wake up and send 0,0,0,0.
            0 | 1 => 1,
            // CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT: Windows may
            // terminate us as soon as the handler returns, so keep it alive briefly
            // while the main loop performs the stop write.
            2 | 5 | 6 => {
                std::thread::sleep(Duration::from_millis(350));
                1
            }
            _ => 0,
        }
    }

    pub fn install_ctrl_handler() {
        let ok = unsafe { SetConsoleCtrlHandler(Some(ctrl_handler), 1) };
        if ok == 0 {
            crate::log_warn!(
                "не удалось установить обработчик Ctrl+C; аварийный стоп сработает только при штатном выходе"
            );
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn init_console() {}
    pub fn install_ctrl_handler() {}
    pub fn attach_parent_console() {}
}

/// Used by the GUI binary before delegating legacy CLI flags.
pub fn attach_parent_console() {
    platform::attach_parent_console();
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    Normal,
    /// `None` means the flag was not passed explicitly: `--test` then inherits
    /// `report_id` / `with_checksum` from `config.json`.
    Test {
        report_id: Option<u8>,
        with_checksum: Option<bool>,
    },
    DumpUdp,
    MockFh6,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    Normal,
    Test,
    DumpUdp,
    MockFh6,
    Help,
}

fn set_selection(slot: &mut Option<Selection>, new: Selection) -> Result<(), String> {
    if let Some(previous) = *slot {
        if previous != new {
            return Err("режимы --test, --dump-udp и --mock-fh6 взаимоисключающие".to_string());
        }
    }
    *slot = Some(new);
    Ok(())
}

fn parse_u8(text: &str) -> Option<u8> {
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16).ok()
    } else {
        text.parse::<u8>().ok()
    }
}

fn parse_cli<I>(args: I) -> Result<Mode, String>
where
    I: IntoIterator<Item = String>,
{
    let mut it = args.into_iter();
    let mut selection: Option<Selection> = None;
    let mut report_id: Option<u8> = None;
    let mut with_checksum: Option<bool> = None;

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--test" => set_selection(&mut selection, Selection::Test)?,
            "--dump-udp" => set_selection(&mut selection, Selection::DumpUdp)?,
            "--mock-fh6" => set_selection(&mut selection, Selection::MockFh6)?,
            "--help" | "-h" => set_selection(&mut selection, Selection::Help)?,
            "--checksum" => with_checksum = Some(true),
            "--report-id" => {
                let value = it
                    .next()
                    .ok_or_else(|| "--report-id требует число 0..255".to_string())?;
                let parsed = parse_u8(&value).ok_or_else(|| {
                    format!("некорректный --report-id '{value}' (нужно 0..255 или 0x00..0xFF)")
                })?;
                report_id = Some(parsed);
            }
            other => {
                if let Some(value) = other.strip_prefix("--report-id=") {
                    let parsed = parse_u8(value).ok_or_else(|| {
                        format!("некорректный --report-id '{value}' (нужно 0..255 или 0x00..0xFF)")
                    })?;
                    report_id = Some(parsed);
                } else {
                    return Err(format!("неизвестный аргумент '{other}' (см. --help)"));
                }
            }
        }
    }

    match selection.unwrap_or(Selection::Normal) {
        Selection::Normal => {
            if report_id.is_some() || with_checksum.is_some() {
                return Err("--report-id и --checksum используются только вместе с --test".into());
            }
            Ok(Mode::Normal)
        }
        Selection::Test => Ok(Mode::Test {
            report_id,
            with_checksum,
        }),
        Selection::DumpUdp => {
            if report_id.is_some() || with_checksum.is_some() {
                return Err("--report-id и --checksum используются только вместе с --test".into());
            }
            Ok(Mode::DumpUdp)
        }
        Selection::MockFh6 => {
            if report_id.is_some() || with_checksum.is_some() {
                return Err("--report-id и --checksum используются только вместе с --test".into());
            }
            Ok(Mode::MockFh6)
        }
        Selection::Help => Ok(Mode::Help),
    }
}

fn print_help() {
    print!(
        "\
Vader5Pro Haptic Manager for FH6 {version} — раздельная 4-канальная вибрация
Flydigi Vader 5 Pro по официальной UDP-телеметрии Forza Horizon 6 «Data Out» (324 байта).
LT/RT — раздельные потолки, кривые, сглаживание и эффекты (ABS-пульс,
пробуксовка, красная зона, импульс переключения, упор в максимальную скорость);
L/R — покрытие, подвеска, дрифт и ударная огибающая столкновений.

Использование:
  vader5-fh6-haptics
      Запускает десктопный GUI (eframe/egui, без консольного окна).
      Все настройки, тесты моторов, пресеты, дебаг-лог и config.json — в окне.

  vader5-fh6-cli
      Консольный обычный режим: слушает UDP из config.json, считает моторы
      и отправляет их в HID. config.json создаётся рядом с .exe и горячо
      перечитывается при изменении.

  vader5-fh6-cli --test [--report-id N] [--checksum]
      (также работает у vader5-fh6-haptics) Печатает все HID-интерфейсы 37d7:2401
      и по очереди проверяет левую рукоятку, правую рукоятку, LT и RT.

  vader5-fh6-cli --dump-udp
      Слушает UDP-порт из config.json и ~10 раз в секунду печатает длину пакета,
      IsRaceOn, Throttle, Brake, TireSlipRatio[4], TireCombinedSlip[4],
      SurfaceRumble[4], SuspensionTravel[4], Speed. Помогает сверить смещения FH6.

  vader5-fh6-cli --mock-fh6
      Шлёт сам себе синтетические 324-байтные пакеты FH6 (ровная езда -> ABS ->
      пробуксовка -> дрифт -> поребрики -> меню -> удар -> красная зона) и
      прогоняет их через основной пайплайн с проверками PASS/FAIL.

  vader5-fh6-cli --help
      Эта справка.

Порты 5200–5300 не используются: FH6 сама биндит их для исходящего сокета.
По умолчанию: 127.0.0.1:20440. Bluetooth-режим геймпада не поддерживается.
Лог с метками [HH:MM:SS] дублируется в vader5-fh6.log рядом с .exe (log_file).",
        version = env!("CARGO_PKG_VERSION")
    );
}

fn sleep_interruptible(duration: Duration) {
    let end = Instant::now() + duration;
    while !stop_requested() {
        let now = Instant::now();
        if now >= end {
            break;
        }
        std::thread::sleep((end - now).min(Duration::from_millis(10)));
    }
}

fn apply_log_file(enabled: bool) {
    if let Some(err) = logging::set_file_enabled(enabled) {
        log_warn!(
            "[log] не удалось открыть {}: {err}; пишу только в консоль",
            log_path().display()
        );
    }
}

/// Initializes `[HH:MM:SS]` logging and enables `vader5-fh6.log` according to
/// an existing config.json (`log_file`, default true when the file is missing/broken).
fn init_logging() {
    logging::init(Some(log_path()));
    let path = config_path();
    let log_enabled = if path.exists() {
        config::load(&path).map(|c| c.log_file).unwrap_or(true)
    } else {
        true
    };
    apply_log_file(log_enabled);
}

/// Loads config next to the exe, creating the default file when missing.
/// A broken file is reported, defaults are used in memory, and the file is left
/// untouched so the user can fix it and trigger the regular hot reload.
fn load_startup_config() -> (Config, ConfigWatcher) {
    let path = config_path();
    match config::write_default_if_missing(&path) {
        Ok(true) => log_info!("[config] создан файл по умолчанию: {}", path.display()),
        Ok(false) => {}
        Err(e) => log_warn!("[config] {e}. Работаю на значениях по умолчанию."),
    }

    let config = match config::load(&path) {
        Ok(cfg) => {
            log_info!(
                "[config] загружен {} (bind={}, {} Гц, watchdog={} мс, keepalive={} мс, hid_min_delta={}, log_file={}, report_id={}, checksum={})",
                path.display(),
                cfg.bind_addr,
                cfg.send_rate_hz,
                cfg.watchdog_ms,
                cfg.keepalive_ms,
                cfg.hid_min_delta,
                cfg.log_file,
                cfg.report_id,
                cfg.with_checksum
            );
            cfg
        }
        Err(e) => {
            log_warn!(
                "[config] {e}. Использую значения по умолчанию; файл не перезаписан. Исправьте JSON и сохраните — конфиг перечитается."
            );
            Config::default()
        }
    };

    apply_log_file(config.log_file);
    let watcher = ConfigWatcher::new(path);
    (config, watcher)
}

fn write_counted(
    link: &mut HidLink,
    levels: [u8; 4],
    writes: &mut u64,
    bytes: &mut u64,
    errors: &mut u64,
) -> Result<usize, String> {
    match link.send(levels) {
        Ok(n) => {
            *writes += 1;
            *bytes += n as u64;
            Ok(n)
        }
        Err(e) => {
            *errors += 1;
            Err(e)
        }
    }
}

fn run_test(cfg: &Config, report_id: u8, with_checksum: bool) -> Result<(), String> {
    let vid = cfg.vid;
    let pid = cfg.pid;
    log_info!(
        "[test] Flydigi Vader 5 Pro {vid:04x}:{pid:04x} | report_id={report_id} (0x{report_id:02X}) checksum={with_checksum} | 33-байтная запись"
    );

    let mut api = HidApi::new().map_err(|e| format!("HidApi::new: {e}"))?;
    let list = hid::enumerate_hid(&mut api, vid, pid)?;

    log_info!(
        "[test] Найдено интерфейсов {vid:04x}:{pid:04x}: {}",
        list.len()
    );
    for info in &list {
        log_info!("  {info}");
    }

    let (target, reason) = match hid::choose_target(&list) {
        Some((info, reason)) => (info.clone(), reason),
        None => {
            return Err(if list.is_empty() {
                format!(
                    "Flydigi Vader 5 Pro ({vid:04x}:{pid:04x}) не найден. Подключите геймпад по USB или через 2.4G-донгл (не Bluetooth)"
                )
            } else {
                format!(
                    "интерфейсы {vid:04x}:{pid:04x} найдены, но нет ни usage_page=0xFFA0, ни interface_number=1"
                )
            });
        }
    };
    log_info!(
        "[test] Выбран интерфейс #{} по правилу: {}",
        target.index,
        reason
    );

    let mut link = HidLink::new(report_id, with_checksum);
    link.adopt_api(api);
    let open = link.open_interface(&target)?;
    log_info!("[test] Открыт: {open}");
    if open.zero_bytes != WRITE_LEN {
        log_info!(
            "[test] Примечание: стартовая запись вернула {} байт (ожидалось обычно {WRITE_LEN}); продолжаю.",
            open.zero_bytes
        );
    }

    // The initial stop inside open_interface() is a real write too.
    let mut total_writes = 1u64;
    let mut total_bytes = open.zero_bytes as u64;
    let mut total_errors = 0u64;

    let steps: [(&str, [u8; 4]); 4] = [
        ("ЛЕВАЯ РУКОЯТКА (L grip)", [255, 0, 0, 0]),
        ("ПРАВАЯ РУКОЯТКА (R grip)", [0, 255, 0, 0]),
        ("ЛЕВЫЙ КУРОК (LT)", [0, 0, 255, 0]),
        ("ПРАВЫЙ КУРОК (RT)", [0, 0, 0, 255]),
    ];

    let mut aborted = false;
    let mut interrupted = false;

    'steps: for (name, levels) in steps {
        log_info!("\n[test] {name}: {levels:?} на 700 мс");
        let writes_before = total_writes;
        let bytes_before = total_bytes;
        let errors_before = total_errors;
        let mut consecutive_errors = 0u32;
        let started = Instant::now();

        while started.elapsed() < Duration::from_millis(700) {
            if stop_requested() {
                interrupted = true;
                break 'steps;
            }
            match write_counted(
                &mut link,
                levels,
                &mut total_writes,
                &mut total_bytes,
                &mut total_errors,
            ) {
                Ok(_) => consecutive_errors = 0,
                Err(e) => {
                    log_error!("[test]   ошибка записи: {e}");
                    consecutive_errors += 1;
                    if consecutive_errors >= 3 {
                        log_warn!("[test]   три ошибки подряд — прерываю тест");
                        aborted = true;
                        break;
                    }
                }
            }
            sleep_interruptible(Duration::from_millis(20));
        }

        if interrupted {
            break 'steps;
        }

        // Mandatory stop between channels.
        match write_counted(
            &mut link,
            [0, 0, 0, 0],
            &mut total_writes,
            &mut total_bytes,
            &mut total_errors,
        ) {
            Ok(n) => log_info!("[test]   стоп 0,0,0,0: записано {n} байт"),
            Err(e) => log_error!("[test]   стоп 0,0,0,0: ошибка: {e}"),
        }
        log_info!(
            "[test]   итог шага: записей {}, байт {}, ошибок {}",
            total_writes - writes_before,
            total_bytes - bytes_before,
            total_errors - errors_before
        );

        if aborted {
            break;
        }

        // 400 ms pause with the motors stopped and no reports in flight.
        let pause = Instant::now();
        while pause.elapsed() < Duration::from_millis(400) {
            if stop_requested() {
                interrupted = true;
                break;
            }
            sleep_interruptible(Duration::from_millis(20));
        }
        if interrupted {
            break;
        }
    }

    // Final stop in every case (normal finish, write errors, Ctrl+C).
    match write_counted(
        &mut link,
        [0, 0, 0, 0],
        &mut total_writes,
        &mut total_bytes,
        &mut total_errors,
    ) {
        Ok(n) => log_info!("\n[test] Финальный стоп 0,0,0,0: записано {n} байт"),
        Err(e) => log_error!("\n[test] Финальный стоп 0,0,0,0: ошибка: {e}"),
    }

    log_info!(
        "[test] ИТОГО: записей {}, записано байт {}, ошибок {}",
        total_writes,
        total_bytes,
        total_errors
    );

    if interrupted {
        log_info!("[test] Прервано пользователем; стоп-пакет отправлен.");
        return Ok(());
    }
    if aborted || total_errors > 0 {
        return Err(format!(
            "--test завершён с ошибками записи ({} ошибок)",
            total_errors
        ));
    }

    log_info!("[test] Готово: все четыре канала проверены.");
    Ok(())
}

// ---------------------------------------------------------------------------
// --dump-udp
// ---------------------------------------------------------------------------

fn fmt4_signed(values: [f32; 4]) -> String {
    format!(
        "[{:+.2},{:+.2},{:+.2},{:+.2}]",
        values[0], values[1], values[2], values[3]
    )
}

fn fmt4(values: [f32; 4]) -> String {
    format!(
        "[{:.2},{:.2},{:.2},{:.2}]",
        values[0], values[1], values[2], values[3]
    )
}

fn fmt4_m(values: [f32; 4]) -> String {
    format!(
        "[{:.4},{:.4},{:.4},{:.4}]",
        values[0], values[1], values[2], values[3]
    )
}

fn hex_preview(data: &[u8]) -> String {
    let shown = data.len().min(24);
    let mut out = String::with_capacity(shown * 3);
    for (i, byte) in data[..shown].iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{byte:02X}"));
    }
    if data.len() > shown {
        out.push_str(" ...");
    }
    out
}

fn raw_byte(normalized: f32) -> u8 {
    (normalized.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn print_dump_packet(
    data: &[u8],
    peer: SocketAddr,
    pps: f64,
    total: u64,
    bad: u64,
    crash_a: f32,
    max_crash_a: f32,
) {
    if data.len() != PACKET_LEN {
        log_info!(
            "[dump] !!! ДЛИНА {} байт (ожидается {}!) от {} | pps={:.0} всего={} неверной_длины={} | hex: {}",
            data.len(),
            PACKET_LEN,
            peer,
            pps,
            total,
            bad,
            hex_preview(data)
        );
        return;
    }

    match parse_fh6_packet(data) {
        Ok(t) => log_info!(
            "[dump] len={} rx={} pps={:.0} | IsRaceOn={} Throttle={:.2}({}) Brake={:.2}({}) Speed={:.2} m/s ({:.1} км/ч) | rpm={:.0} max_rpm={:.0} rpm_ratio={:.3} gear={} | crash_a={:.1} max_crash_a={:.1} | TireSlipRatio={} TireCombinedSlip={} | SurfaceRumble={} SuspensionTravel={} SuspensionTravelM={}",
            data.len(),
            peer,
            pps,
            u8::from(t.is_race_on),
            t.throttle,
            raw_byte(t.throttle),
            t.brake,
            raw_byte(t.brake),
            t.speed_ms,
            t.speed_ms * 3.6,
            t.current_engine_rpm,
            t.engine_max_rpm,
            t.rpm_ratio(),
            t.gear,
            crash_a,
            max_crash_a,
            fmt4_signed(t.tire_slip_ratio),
            fmt4(t.tire_combined_slip),
            fmt4(t.surface_rumble),
            fmt4(t.suspension_travel),
            fmt4_m(t.suspension_travel_m),
        ),
        Err(e) => log_info!("[dump] ошибка разбора 324-байтного пакета: {e}"),
    }
}

fn run_dump_udp() -> Result<(), String> {
    let (config, _watcher) = load_startup_config();
    let (socket, addr) = bind_udp(&config)?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("не удалось перевести UDP-сокет в nonblocking: {e}"))?;

    log_info!(
        "[dump] Слушаю UDP {addr}; ожидаю 324-байтные пакеты FH6 Data Out. Печать ~10 Гц. Ctrl+C — выход."
    );
    log_info!(
        "[dump] Поля: IsRaceOn(0,s32) EngineMaxRpm(8,f32) EngineIdleRpm(12,f32) CurrentEngineRpm(16,f32) AccelerationX/Y/Z(20/24/28,f32) Gear(319,u8) Throttle(315,u8) Brake(316,u8) TireSlipRatio(84..96,f32x4) TireCombinedSlip(180..192,f32x4) SurfaceRumble(148..160,f32x4) SuspensionTravel(68..80,f32x4) Speed(256,f32)."
    );

    let mut buf = [0u8; 600];
    // (raw bytes, peer, received_at, current crash_a, 1-second max crash_a)
    let mut last_data: Option<(Vec<u8>, SocketAddr, Instant, f32, f32)> = None;
    let mut total = 0u64;
    let mut bad = 0u64;
    let mut interval_count = 0u64;
    let mut window_start = Instant::now();
    let mut last_print = Instant::now();
    let mut last_idle_log = Instant::now() - Duration::from_secs(10);
    let mut last_rx_error_log: Option<Instant> = None;
    let mut last_recv_at: Option<Instant> = None;
    let mut crash_estimator = CrashAccelEstimator::default();
    let mut crash_peak = 0.0f32;
    let mut crash_peak_window = Instant::now();

    while !stop_requested() {
        loop {
            match socket.recv_from(&mut buf) {
                Ok((n, peer)) => {
                    total += 1;
                    interval_count += 1;
                    if n != PACKET_LEN {
                        bad += 1;
                    }
                    let recv_at = Instant::now();
                    // After a long gap, forget Ay/speed/timestamp history so the first
                    // packet cannot produce a fake vertical/speed-drop crash spike.
                    if last_recv_at.map_or(false, |prev| {
                        recv_at.duration_since(prev) > Duration::from_millis(250)
                    }) {
                        crash_estimator.reset();
                        crash_peak = 0.0;
                        crash_peak_window = recv_at;
                    }
                    last_recv_at = Some(recv_at);
                    if recv_at.duration_since(crash_peak_window) >= Duration::from_secs(1) {
                        crash_peak = 0.0;
                        crash_peak_window = recv_at;
                    }
                    let mut crash_a = 0.0f32;
                    if n == PACKET_LEN {
                        if let Ok(t) = parse_fh6_packet(&buf[..n]) {
                            crash_a = crash_estimator.update(&t);
                            crash_peak = crash_peak.max(crash_a);
                        }
                    }
                    last_data = Some((buf[..n].to_vec(), peer, recv_at, crash_a, crash_peak));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    let now = Instant::now();
                    if last_rx_error_log
                        .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1))
                    {
                        log_warn!("[dump] временная ошибка приёма UDP: {e}");
                        last_rx_error_log = Some(now);
                    }
                    break;
                }
            }
        }

        let now = Instant::now();
        if now.duration_since(last_print) >= Duration::from_millis(100) {
            last_print = now;
            if interval_count > 0 {
                let elapsed = now.duration_since(window_start).as_secs_f64().max(0.001);
                let pps = interval_count as f64 / elapsed;
                interval_count = 0;
                window_start = now;
                if let Some((data, peer, _at, crash_a, max_crash_a)) = last_data.as_ref() {
                    print_dump_packet(data, *peer, pps, total, bad, *crash_a, *max_crash_a);
                }
            } else if now.duration_since(last_idle_log) >= Duration::from_secs(1) {
                last_idle_log = now;
                window_start = now;
                if now.duration_since(crash_peak_window) >= Duration::from_secs(1) {
                    crash_peak = 0.0;
                    crash_peak_window = now;
                }
                if let Some((_, _, at, _, _)) = last_data.as_ref() {
                    log_info!(
                        "[dump] нет новых пакетов (последний {:.1} с назад; всего {}, неверной длины {})",
                        now.duration_since(*at).as_secs_f64(),
                        total,
                        bad
                    );
                } else {
                    log_info!("[dump] пакетов пока нет — жду FH6 Data Out на {addr}");
                }
            }
        }

        std::thread::sleep(Duration::from_millis(4));
    }

    log_info!("[dump] Выход. Всего пакетов: {total}, неверной длины: {bad}.");
    Ok(())
}

// ---------------------------------------------------------------------------
// --mock-fh6
// ---------------------------------------------------------------------------
#[derive(Default, Clone, Copy)]
struct MockStats {
    samples: u32,
    max: [u8; 4],
    nonzero: [u32; 4],
    errors: u32,
    /// Output ticks where at least one grip was non-zero (for crash envelope timing).
    grip_active_ticks: u32,
    grip_first_tick: Option<u32>,
    grip_last_tick: Option<u32>,
    /// Crash envelopes applied by the engine during this phase.
    crash_triggers: u32,
}

impl MockStats {
    fn observe(&mut self, output: [u8; 4]) {
        let tick = self.samples;
        self.samples += 1;
        for ch in 0..4 {
            self.max[ch] = self.max[ch].max(output[ch]);
            if output[ch] > 0 {
                self.nonzero[ch] += 1;
            }
        }
        if output[CH_LEFT_GRIP] > 0 || output[CH_RIGHT_GRIP] > 0 {
            self.grip_active_ticks += 1;
            self.grip_first_tick.get_or_insert(tick);
            self.grip_last_tick = Some(tick);
        }
    }
}

struct MockCheck {
    passed: bool,
    skipped: bool,
    detail: String,
}

impl MockCheck {
    fn summary(&self) -> String {
        if self.skipped {
            format!("SKIP ({})", self.detail)
        } else if self.passed {
            "OK".to_string()
        } else {
            format!("FAIL ({})", self.detail)
        }
    }
}

fn check_mock_phase(phase: MockPhase, stats: &MockStats, cfg: &Config) -> MockCheck {
    let mut fails: Vec<String> = Vec::new();
    let mut skips: Vec<String> = Vec::new();
    let mut expected_channel_disabled = false;

    // Trigger output for raw = 1.0 is exactly lt_max/rt_max; it can only rise if
    // attack and the per-tick slew limiter are non-zero. Grips have their own ceiling.
    let can_lt = cfg.lt_enabled && cfg.lt_max > 0 && cfg.lt_attack > 0.0 && cfg.lt_slew_up > 0.0;
    let can_rt =
        cfg.rt_slip_enabled && cfg.rt_max > 0 && cfg.rt_attack > 0.0 && cfg.rt_slew_up > 0.0;
    let grips_enabled = cfg.grip_max > 0
        && cfg.grip_gain > 0.0
        && ((cfg.rumble_enabled && cfg.grip_rumble_gain > 0.0)
            || (cfg.impact_enabled && cfg.grip_impact_gain > 0.0));
    let drift_enabled =
        cfg.drift_enabled && cfg.grip_max > 0 && cfg.grip_gain > 0.0 && cfg.grip_slip_gain > 0.0;

    if stats.samples == 0 {
        fails.push("не обработано ни одного тика".to_string());
    }
    if stats.errors > 0 {
        fails.push(format!("потеряно UDP-кадров: {}", stats.errors));
    }
    if phase != MockPhase::Crash && stats.crash_triggers > 0 {
        fails.push(format!(
            "ложный crash вне фазы столкновения: срабатываний {}",
            stats.crash_triggers
        ));
    }

    match phase {
        MockPhase::Steady => {
            if stats.max != [0, 0, 0, 0] {
                fails.push(format!(
                    "на ровной езде должна быть тишина, получено max={:?}",
                    stats.max
                ));
            }
        }
        MockPhase::BrakingAbs => {
            if stats.max[CH_RIGHT_TRIGGER] != 0 {
                fails.push(format!(
                    "RT вибрирует при торможении: {}",
                    stats.max[CH_RIGHT_TRIGGER]
                ));
            }
            // Grips are allowed here: front braking slip above grip_slip_deadzone now
            // feeds the drift/slip mix (the LT channel is checked separately below).
            if stats.max[CH_LEFT_TRIGGER] == 0 {
                if can_lt {
                    fails.push("LT не вибрирует при торможении с ABS".to_string());
                } else {
                    expected_channel_disabled = true;
                    skips.push(
                        "lt_enabled=false, lt_max=0, lt_attack=0 или lt_slew_up=0 по конфигу"
                            .to_string(),
                    );
                }
            }
        }
        MockPhase::Wheelspin => {
            if stats.max[CH_LEFT_TRIGGER] != 0 {
                fails.push(format!(
                    "LT вибрирует при разгоне: {}",
                    stats.max[CH_LEFT_TRIGGER]
                ));
            }
            // Grips are allowed here: spinning rear tyres now feed the slip mix too.
            if stats.max[CH_RIGHT_TRIGGER] == 0 {
                if can_rt {
                    fails.push("RT не вибрирует при пробуксовке".to_string());
                } else {
                    expected_channel_disabled = true;
                    skips.push(
                        "rt_slip_enabled=false, rt_max=0, rt_attack=0 или rt_slew_up=0 по конфигу"
                            .to_string(),
                    );
                }
            }
        }
        MockPhase::Drift => {
            if stats.max[CH_LEFT_TRIGGER] != 0 || stats.max[CH_RIGHT_TRIGGER] != 0 {
                fails.push(format!(
                    "курки вибрируют на дрифте без педалей: LT={} RT={}",
                    stats.max[CH_LEFT_TRIGGER], stats.max[CH_RIGHT_TRIGGER]
                ));
            }
            if stats.max[CH_LEFT_GRIP] == 0 || stats.max[CH_RIGHT_GRIP] == 0 {
                if drift_enabled {
                    fails.push(format!(
                        "рукоятки не реагируют на слип дрифта: L={} R={}",
                        stats.max[CH_LEFT_GRIP], stats.max[CH_RIGHT_GRIP]
                    ));
                } else {
                    expected_channel_disabled = true;
                    skips.push(
                        "drift_enabled=false, grip_max=0, grip_gain=0 или grip_slip_gain=0 по конфигу"
                            .to_string(),
                    );
                }
            }
        }
        MockPhase::Rumble => {
            if stats.max[CH_LEFT_TRIGGER] != 0 || stats.max[CH_RIGHT_TRIGGER] != 0 {
                fails.push(format!(
                    "курки вибрируют на поребриках: LT={} RT={}",
                    stats.max[CH_LEFT_TRIGGER], stats.max[CH_RIGHT_TRIGGER]
                ));
            }
            if stats.max[CH_LEFT_GRIP] == 0 || stats.max[CH_RIGHT_GRIP] == 0 {
                if grips_enabled {
                    fails.push(format!(
                        "рукоятки не вибрируют на поребриках: L={} R={}",
                        stats.max[CH_LEFT_GRIP], stats.max[CH_RIGHT_GRIP]
                    ));
                } else {
                    expected_channel_disabled = true;
                    skips.push(
                        "grip_max = 0, grip_gain = 0 или grip_*_gain = 0 по конфигу".to_string(),
                    );
                }
            }
        }
        MockPhase::Crash => {
            if stats.max[CH_LEFT_TRIGGER] != 0 || stats.max[CH_RIGHT_TRIGGER] != 0 {
                fails.push(format!(
                    "курки вибрируют при столкновении: LT={} RT={}",
                    stats.max[CH_LEFT_TRIGGER], stats.max[CH_RIGHT_TRIGGER]
                ));
            }
            if !cfg.crash_enabled || cfg.crash_grip_max == 0 {
                // Crash overlay explicitly disabled by config.
                if stats.max[CH_LEFT_GRIP] != 0 || stats.max[CH_RIGHT_GRIP] != 0 {
                    fails.push(format!(
                        "crash выключен, но рукоятки вибрируют: L={} R={}",
                        stats.max[CH_LEFT_GRIP], stats.max[CH_RIGHT_GRIP]
                    ));
                }
                expected_channel_disabled = true;
                skips.push("crash_enabled=false или crash_grip_max=0 по конфигу".to_string());
            } else {
                let (hold_ticks, decay_ticks) = crash_envelope_ticks(cfg);
                let expected_ticks = hold_ticks + decay_ticks.saturating_sub(1);
                if stats.crash_triggers == 0 {
                    fails.push("crash не сработал на столкновении".to_string());
                }
                if stats.max[CH_LEFT_GRIP] < cfg.crash_grip_max
                    || stats.max[CH_RIGHT_GRIP] < cfg.crash_grip_max
                {
                    fails.push(format!(
                        "crash не вышел на потолок {}: L={} R={}",
                        cfg.crash_grip_max, stats.max[CH_LEFT_GRIP], stats.max[CH_RIGHT_GRIP]
                    ));
                }
                if stats.grip_active_ticks != expected_ticks {
                    fails.push(format!(
                        "длительность crash не совпадает: активных тиков {}, ожидалось {} (hold {} + decay {} - 1)",
                        stats.grip_active_ticks, expected_ticks, hold_ticks, decay_ticks
                    ));
                }
                let contiguous = match (stats.grip_first_tick, stats.grip_last_tick) {
                    (Some(first), Some(last)) => {
                        last >= first && last - first + 1 == stats.grip_active_ticks
                    }
                    _ => false,
                };
                if !contiguous {
                    fails.push("crash-огибающая не непрерывна".to_string());
                }
            }
        }
        MockPhase::Redline => {
            if stats.max[CH_LEFT_TRIGGER] != 0 {
                fails.push(format!(
                    "LT вибрирует в красной зоне: {}",
                    stats.max[CH_LEFT_TRIGGER]
                ));
            }
            if stats.max[CH_LEFT_GRIP] != 0 || stats.max[CH_RIGHT_GRIP] != 0 {
                fails.push(format!(
                    "рукоятки вибрируют в красной зоне: L={} R={}",
                    stats.max[CH_LEFT_GRIP], stats.max[CH_RIGHT_GRIP]
                ));
            }
            if stats.max[CH_RIGHT_TRIGGER] == 0 {
                let can_redline = cfg.rpm_enabled
                    && cfg.rt_max > 0
                    && cfg.rpm_rt_max > 0
                    && cfg.rt_attack > 0.0
                    && cfg.rt_slew_up > 0.0;
                if can_redline {
                    fails.push("RT не вибрирует в красной зоне на прямой".to_string());
                } else {
                    expected_channel_disabled = true;
                    skips.push(
                        "rpm_enabled=false, rt_max=0, rpm_rt_max=0, rt_attack=0 или rt_slew_up=0 по конфигу"
                            .to_string(),
                    );
                }
            }
        }
        MockPhase::Menu => {
            if stats.max != [0, 0, 0, 0] {
                fails.push(format!(
                    "при IsRaceOn=0 вибрация не сброшена: max={:?}",
                    stats.max
                ));
            }
        }
    }

    if !fails.is_empty() {
        MockCheck {
            passed: false,
            skipped: false,
            detail: fails.join("; "),
        }
    } else if expected_channel_disabled {
        MockCheck {
            passed: true,
            skipped: true,
            detail: skips.join("; "),
        }
    } else {
        MockCheck {
            passed: true,
            skipped: false,
            detail: String::new(),
        }
    }
}

fn run_mock_fh6() -> Result<(), String> {
    let (config, _watcher) = load_startup_config();
    let config = config.sanitized();

    let (recv_socket, bound_addr) = bind_udp(&config)?;
    let target_addr = loopback_target(bound_addr);
    let sender_bind = if target_addr.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let send_socket = UdpSocket::bind(sender_bind).map_err(|e| {
        format!("mock: не удалось создать отправляющий UDP-сокет {sender_bind}: {e}")
    })?;
    recv_socket
        .set_read_timeout(Some(Duration::from_millis(50)))
        .map_err(|e| format!("mock: set_read_timeout: {e}"))?;

    log_info!(
        "[mock] Синтетический FH6 Data Out: приёмник UDP {bound_addr}, отправка на {target_addr}, {} UDP-кадров/с, 324 байта.",
        MOCK_UDP_HZ as u32
    );
    log_info!(
        "[mock] Пайплайн: UDP -> parse_fh6_packet -> HapticsEngine -> HID (если геймпад подключён)."
    );

    let mut hid = HidKeeper::new_with_ids(
        config.vid,
        config.pid,
        config.report_id,
        config.with_checksum,
    );
    hid.ensure_connected(Instant::now());
    if !hid.link.is_connected() {
        log_info!(
            "[mock] Геймпад сейчас не подключён — продолжаю только расчёт и печать (реальная отправка включится, если он появится)."
        );
    }

    let mut engine = HapticsEngine::from_config(&config);
    let mut output = [0u8; 4];
    let mut last_sent: Option<[u8; 4]> = None;
    let mut last_send_at: Option<Instant> = None;
    let keepalive = Duration::from_millis(config.keepalive_ms);
    let tick_dur = Duration::from_secs_f64(1.0 / f64::from(config.send_rate_hz.max(1)));
    let mut next_tick = Instant::now();
    let frame_dur = Duration::from_micros((1_000_000.0 / MOCK_UDP_HZ).round() as u64);
    let mut next_frame = Instant::now();

    let mut frame_index = 0u64;
    let mut buf = [0u8; 600];
    let mut hid_writes = 0u64;
    let mut hid_bytes = 0u64;
    let mut hid_errors = 0u64;
    let mut results: Vec<(MockPhase, MockCheck, MockStats)> = Vec::new();
    let mut script_base = 0.0f32;
    let mut interrupted = false;

    'phases: for &(phase, duration_ms) in MOCK_PHASES.iter() {
        let frames = (((f64::from(duration_ms) * MOCK_UDP_HZ) / 1000.0).round() as u32).max(1);
        log_info!(
            "\n[mock] Фаза {:?}: {} ({} мс, {} кадров)",
            phase,
            phase.label(),
            duration_ms,
            frames
        );

        let mut stats = MockStats::default();
        let crash_before = engine.crash_trigger_count();
        let mut last_print = Instant::now() - Duration::from_millis(250);

        for f in 0..frames {
            if stop_requested() {
                interrupted = true;
                break 'phases;
            }

            // Real-time 60 Hz pacing, like FH6.
            let now = Instant::now();
            if next_frame > now {
                std::thread::sleep(next_frame - now);
            }
            next_frame += frame_dur;
            let after = Instant::now();
            if next_frame < after {
                // Fell behind (e.g. debugger or a slow HID write): do not burst.
                next_frame = after;
            }

            let t = f as f32 / MOCK_UDP_HZ as f32;
            let u = f as f32 / frames.saturating_sub(1).max(1) as f32;
            let telemetry = mock_frame(phase, u, t, frame_index);
            frame_index += 1;
            let packet = telemetry.encode_fh6();

            send_socket
                .send_to(&packet, target_addr)
                .map_err(|e| format!("mock: send_to {target_addr}: {e}"))?;

            // Receive our own packet through the socket, then parse it exactly like live traffic.
            let mut received: Option<usize> = None;
            for _ in 0..3 {
                match recv_socket.recv_from(&mut buf) {
                    Ok((n, _peer)) => {
                        received = Some(n);
                        break;
                    }
                    Err(e)
                        if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut =>
                    {
                        continue;
                    }
                    Err(e) => return Err(format!("mock: recv_from: {e}")),
                }
            }
            let Some(n) = received else {
                stats.errors += 1;
                log_warn!("[mock] UDP-пакет не вернулся за 150 мс — кадр пропущен");
                continue;
            };
            if n != PACKET_LEN {
                stats.errors += 1;
                log_warn!("[mock] неожиданная длина UDP-пакета {n} (ожидается {PACKET_LEN})");
                continue;
            }
            let parsed = parse_fh6_packet(&buf[..n])
                .map_err(|e| format!("mock: ошибка разбора собственного пакета: {e}"))?;
            // Latch crash spikes on every UDP frame (including frames between 30 Hz ticks).
            engine.observe_packet(&parsed);

            let proc_now = Instant::now();
            if !hid.link.is_connected() && hid.ensure_connected(proc_now) {
                // connect() already wrote 0,0,0,0; the next non-zero value goes out immediately.
                last_sent = Some([0, 0, 0, 0]);
                last_send_at = None;
            }

            let mut tick_done = false;
            if parsed.is_race_on {
                if proc_now >= next_tick {
                    next_tick += tick_dur;
                    if next_tick <= proc_now {
                        next_tick = proc_now + tick_dur;
                    }
                    output = engine.tick(&parsed);
                    tick_done = true;
                }
            } else {
                // Menu: reset and send zero on the very first IsRaceOn=0 packet.
                engine.reset();
                output = [0, 0, 0, 0];
                next_tick = proc_now + tick_dur;
                if let Some(res) = maybe_send(
                    &mut hid,
                    output,
                    &mut last_sent,
                    &mut last_send_at,
                    proc_now,
                    keepalive,
                    config.hid_min_delta,
                ) {
                    match res {
                        Ok(n) => {
                            hid_writes += 1;
                            hid_bytes += n as u64;
                        }
                        Err(_) => hid_errors += 1,
                    }
                }
                stats.observe(output);
                tick_done = true;
            }

            if parsed.is_race_on && tick_done {
                if let Some(res) = maybe_send(
                    &mut hid,
                    output,
                    &mut last_sent,
                    &mut last_send_at,
                    proc_now,
                    keepalive,
                    config.hid_min_delta,
                ) {
                    match res {
                        Ok(n) => {
                            hid_writes += 1;
                            hid_bytes += n as u64;
                        }
                        Err(_) => hid_errors += 1,
                    }
                }
                stats.observe(output);
            }

            let print_now = Instant::now();
            if tick_done && print_now.duration_since(last_print) >= Duration::from_millis(200) {
                last_print = print_now;
                let hid_text = if hid.link.is_connected() {
                    format!("hid:ok(записей {hid_writes})")
                } else {
                    "hid:нет".to_string()
                };
                log_info!(
                    "  T+{:4.2}s {:<10} IsRaceOn={} thr={:.2} brk={:.2} slip=[{:+.2},{:+.2},{:+.2},{:+.2}] -> L={:3} R={:3} LT={:3} RT={:3} | {}",
                    script_base + t,
                    phase.short(),
                    u8::from(parsed.is_race_on),
                    parsed.throttle,
                    parsed.brake,
                    parsed.tire_slip_ratio[0],
                    parsed.tire_slip_ratio[1],
                    parsed.tire_slip_ratio[2],
                    parsed.tire_slip_ratio[3],
                    output[CH_LEFT_GRIP],
                    output[CH_RIGHT_GRIP],
                    output[CH_LEFT_TRIGGER],
                    output[CH_RIGHT_TRIGGER],
                    hid_text
                );
            }
        }

        stats.crash_triggers = engine.crash_trigger_count().saturating_sub(crash_before) as u32;
        let check = check_mock_phase(phase, &stats, &config);
        log_info!(
            "[mock] Итог фазы {:<10}: samples={} max=[L={} R={} LT={} RT={}] -> {}",
            phase.short(),
            stats.samples,
            stats.max[CH_LEFT_GRIP],
            stats.max[CH_RIGHT_GRIP],
            stats.max[CH_LEFT_TRIGGER],
            stats.max[CH_RIGHT_TRIGGER],
            check.summary()
        );
        if phase == MockPhase::Crash {
            let (hold_ticks, decay_ticks) = crash_envelope_ticks(&config);
            let active_ms =
                stats.grip_active_ticks as f64 * 1000.0 / f64::from(config.send_rate_hz.max(1));
            log_info!(
                "[mock] crash-огибающая: hold_ticks={} decay_ticks={} активных_тиков={} длительность~{:.0}мс ({}Гц) срабатываний={}",
                hold_ticks,
                decay_ticks,
                stats.grip_active_ticks,
                active_ms,
                config.send_rate_hz,
                stats.crash_triggers
            );
        }
        results.push((phase, check, stats));
        script_base += duration_ms as f32 / 1000.0;
    }

    // Final safety stop, then report.
    match hid.shutdown() {
        Some(Ok(n)) if n > 0 => {
            hid_writes += 1;
            hid_bytes += n as u64;
            log_info!("\n[mock] Финальный стоп 0,0,0,0: записано {n} байт");
        }
        Some(Ok(n)) => {
            hid_writes += 1;
            log_info!("\n[mock] Финальный стоп 0,0,0,0: запись вернула {n} байт");
        }
        Some(Err(e)) => {
            hid_errors += 1;
            log_error!("\n[mock] Финальный стоп 0,0,0,0: ошибка: {e}");
        }
        None => log_info!("\n[mock] HID не был подключён — финальный стоп отправлять некуда."),
    }

    if interrupted {
        log_info!("[mock] Прервано пользователем; стоп отправлен.");
        return Ok(());
    }

    if hid_writes > 0 {
        log_info!(
            "[mock] HID: записей {}, байт {}, ошибок {}.",
            hid_writes,
            hid_bytes,
            hid_errors
        );
    } else {
        log_info!("[mock] HID: реальная отправка не выполнялась (геймпад не подключён).");
    }
    if hid_errors > 0 {
        log_info!("[mock] Внимание: при отправке на геймпад были ошибки записи ({hid_errors}).");
    }

    let failed: Vec<&(MockPhase, MockCheck, MockStats)> = results
        .iter()
        .filter(|(_, check, _)| !check.passed)
        .collect();
    if failed.is_empty() {
        log_info!("[mock] РЕЗУЛЬТАТ: PASS (все проверки пройдены).");
        Ok(())
    } else {
        log_info!("[mock] РЕЗУЛЬТАТ: FAIL (провалено фаз: {}).", failed.len());
        Err("--mock-fh6: проверки не пройдены (подробности выше)".to_string())
    }
}

// ---------------------------------------------------------------------------
fn run_normal() -> Result<(), String> {
    let (mut config, mut watcher) = load_startup_config();
    let (mut socket, mut bound_addr) = bind_udp(&config)?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("не удалось перевести UDP-сокет в nonblocking: {e}"))?;

    log_info!(
        "[udp] Слушаю {bound_addr} (FH6 Data Out, строго 324 байта). Диапазон 5200–5300 не используется."
    );
    log_info!(
        "[run] Обычный режим. Ctrl+C / закрытие консоли — аварийный стоп 0,0,0,0 и выход. Конфиг: {}",
        config_path().display()
    );
    log_info!(
        "[run] Каналы: L/R = поребрики/подвеска + дрифт-слип; LT = торможение+slip; RT = пробуксовка/зацеп + красная зона оборотов. Слип/RPM-каналы активны только при speed_mps > 2.0."
    );

    let mut engine = HapticsEngine::from_config(&config);
    let mut output = [0u8; 4];
    let mut peak_out = [0u8; 4];
    let mut last_sent: Option<[u8; 4]> = None;
    let mut last_send_at: Option<Instant> = None;

    let mut hid = HidKeeper::new_with_ids(
        config.vid,
        config.pid,
        config.report_id,
        config.with_checksum,
    );
    if hid.ensure_connected(Instant::now()) {
        // connect() already wrote 0,0,0,0.
        last_sent = Some([0, 0, 0, 0]);
    }

    let mut latest: Option<Telemetry> = None;
    let mut last_packet_at: Option<Instant> = None;
    let mut race_active = false;
    let mut peaks = StatusPeaks::default();

    let mut tick_len = Duration::from_secs_f64(1.0 / f64::from(config.send_rate_hz.max(1)));
    let mut next_tick = Instant::now();
    let mut buf = [0u8; 600];

    let mut total_packets = 0u64;
    let mut total_bad = 0u64;
    let mut window_packets = 0u64;
    let mut window_start = Instant::now();
    let mut last_status = Instant::now() - Duration::from_secs(10);
    let mut last_bad_log: Option<Instant> = None;
    let mut last_rx_error_log: Option<Instant> = None;

    while !stop_requested() {
        let now = Instant::now();

        // --- Hot reload: at most once per second, only when mtime/size changed.
        if let Some(reload) = watcher.poll() {
            match reload {
                Err(e) => {
                    log_warn!("[config] {e}. Оставляю прежний конфиг.");
                }
                Ok(candidate) => {
                    let candidate = candidate.sanitized();
                    let bind_changed = candidate.bind_addr != config.bind_addr;
                    let mut replacement: Option<(UdpSocket, SocketAddr)> = None;

                    if bind_changed {
                        match bind_udp(&candidate) {
                            Ok((new_socket, new_addr)) => {
                                match new_socket.set_nonblocking(true) {
                                    Ok(()) => replacement = Some((new_socket, new_addr)),
                                    Err(e) => log_warn!(
                                        "[config] не удалось настроить новый UDP-сокет: {e}; изменения отклонены, остаётся {}",
                                        config.bind_addr
                                    ),
                                }
                            }
                            Err(e) => log_warn!(
                                "[config] новый bind_addr '{}' не применён: {e}. Оставляю прежний конфиг ({}).",
                                candidate.bind_addr, bound_addr
                            ),
                        }
                    }

                    if bind_changed && replacement.is_none() {
                        // Keep the complete old config so socket and tuning stay consistent.
                        continue;
                    }

                    if let Some((new_socket, new_addr)) = replacement {
                        socket = new_socket;
                        bound_addr = new_addr;
                        latest = None;
                        last_packet_at = None;
                        peaks.reset_history();
                        log_info!("[config] новый bind_addr: слушаю {bound_addr}");
                    }

                    if candidate.report_id != config.report_id
                        || candidate.with_checksum != config.with_checksum
                        || candidate.vid != config.vid
                        || candidate.pid != config.pid
                    {
                        hid.update_protocol_full(
                            candidate.vid,
                            candidate.pid,
                            candidate.report_id,
                            candidate.with_checksum,
                        );
                        last_sent = None;
                        last_send_at = None;
                    }

                    tick_len =
                        Duration::from_secs_f64(1.0 / f64::from(candidate.send_rate_hz.max(1)));
                    engine.set_config(&candidate);
                    peaks.reset_history();
                    output = [0, 0, 0, 0]; // next tick resends zero via the 0-crossing rule
                    if candidate.log_file != config.log_file {
                        apply_log_file(candidate.log_file);
                    }

                    log_info!(
                        "[config] перечитан: bind={} rate={}Гц | pedals: brake_dz={:.3} throttle_dz={:.3} slip_dz={:.2} | LT: вкл={} max={} full={:.2} min={} gamma={:.2} attack={:.2} release={:.2} slew={:.1} abs_pulse={:.1}Гц | RT: вкл_слип={} max={} full={:.2} min={} gamma={:.2} attack={:.2} release={:.2} slew={:.1} rpm_вкл={} rpm_max={} rpm_start={:.2} rpm_full={:.2} rpm_pulse={:.1}Гц shift={}({}/{}) | top_speed: вкл={} {:.0}..{:.0}км/ч gain={} target={} boost={} | crash: вкл={} a_thr={:.1} a_full={:.1} grip_max={} hold={}мс decay={}мс impact_thr={:.3}м side={:.2} | L/R: max={} min={} gamma={:.2} deadzone={:.3} gain={:.2} rumble={}({:.2}) impact={}({:.2}) full_m={:.4} attack={:.2} release={:.2} drift={} slip_dz={:.2} slip_full={:.2} slip_gain={:.2} side={:.2} min_speed={:.1}км/ч | watchdog={}мс keepalive={}мс hid_min_delta={} log_file={} vid={:04x} pid={:04x} report_id={} checksum={}",
                        candidate.bind_addr,
                        candidate.send_rate_hz,
                        candidate.brake_deadzone,
                        candidate.throttle_deadzone,
                        candidate.slip_deadzone,
                        candidate.lt_enabled,
                        candidate.lt_max,
                        candidate.lt_slip_full,
                        candidate.lt_min_active,
                        candidate.lt_gamma,
                        candidate.lt_attack,
                        candidate.lt_release,
                        candidate.lt_slew_up,
                        candidate.lt_abs_pulse_hz,
                        candidate.rt_slip_enabled,
                        candidate.rt_max,
                        candidate.rt_slip_full,
                        candidate.rt_min_active,
                        candidate.rt_gamma,
                        candidate.rt_attack,
                        candidate.rt_release,
                        candidate.rt_slew_up,
                        candidate.rpm_enabled,
                        candidate.rpm_rt_max,
                        candidate.rpm_start_ratio,
                        candidate.rpm_full_ratio,
                        candidate.rpm_pulse_hz,
                        candidate.shift_pulse_enabled,
                        candidate.shift_pulse_strength,
                        candidate.shift_pulse_ms,
                        candidate.top_speed_enabled,
                        candidate.top_speed_start_kmh,
                        candidate.top_speed_full_kmh,
                        candidate.top_speed_gain,
                        candidate.top_speed_target,
                        candidate.top_speed_limiter_boost,
                        candidate.crash_enabled,
                        candidate.crash_accel_threshold,
                        candidate.crash_accel_full,
                        candidate.crash_grip_max,
                        candidate.crash_hold_ms,
                        candidate.crash_decay_ms,
                        candidate.crash_impact_threshold,
                        candidate.crash_side_balance,
                        candidate.grip_max,
                        candidate.grip_min_active,
                        candidate.grip_gamma,
                        candidate.grip_deadzone,
                        candidate.grip_gain,
                        candidate.rumble_enabled,
                        candidate.grip_rumble_gain,
                        candidate.impact_enabled,
                        candidate.grip_impact_gain,
                        candidate.impact_full_m,
                        candidate.grip_attack,
                        candidate.grip_release,
                        candidate.drift_enabled,
                        candidate.grip_slip_deadzone,
                        candidate.grip_slip_full,
                        candidate.grip_slip_gain,
                        candidate.drift_side_balance,
                        candidate.rumble_min_speed_kmh,
                        candidate.watchdog_ms,
                        candidate.keepalive_ms,
                        candidate.hid_min_delta,
                        candidate.log_file,
                        candidate.vid,
                        candidate.pid,
                        candidate.report_id,
                        candidate.with_checksum
                    );
                    config = candidate;
                }
            }
        }

        // --- HID: initial connect / periodic reconnect after sleep or unplug.
        if hid.ensure_connected(now) {
            // connect() already wrote 0,0,0,0; the next non-zero output goes out
            // immediately via the zero-crossing rule, while zero needs no keepalive.
            last_sent = Some([0, 0, 0, 0]);
            last_send_at = None;
        }

        // --- Drain all pending UDP packets without blocking.
        loop {
            match socket.recv_from(&mut buf) {
                Ok((n, _peer)) => {
                    total_packets += 1;
                    window_packets += 1;

                    if n != PACKET_LEN {
                        total_bad += 1;
                        if last_bad_log
                            .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1))
                        {
                            log_warn!(
                                "[udp] пакет длиной {n} байт (ожидается {PACKET_LEN}) — пропущен; проверьте Data Out и версию игры"
                            );
                            last_bad_log = Some(now);
                        }
                        continue;
                    }

                    match parse_fh6_packet(&buf[..n]) {
                        Ok(t) => {
                            let was_racing = race_active;
                            last_packet_at = Some(now);
                            let is_racing = t.is_race_on;
                            peaks.observe(&t);
                            // Feed every valid UDP frame into the crash detector; tick() consumes
                            // the strongest pending crash candidate even if the spike lasted 1 frame.
                            engine.observe_packet(&t);
                            latest = Some(t);

                            if !is_racing {
                                // IsRaceOn == 0: stop NOW, do not wait for the send tick.
                                engine.reset();
                                peaks.reset_history();
                                output = [0, 0, 0, 0];
                                if let Some(res) = maybe_send(
                                    &mut hid,
                                    output,
                                    &mut last_sent,
                                    &mut last_send_at,
                                    now,
                                    Duration::from_millis(config.keepalive_ms),
                                    config.hid_min_delta,
                                ) {
                                    if let Ok(n) = res {
                                        if was_racing {
                                            log_info!(
                                                "[race] IsRaceOn=0 — вибрация сброшена (0,0,0,0, {n} байт)"
                                            );
                                        }
                                    }
                                }
                                race_active = false;
                            }
                        }
                        Err(e) => {
                            total_bad += 1;
                            if last_bad_log
                                .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1))
                            {
                                log_warn!("[udp] ошибка разбора пакета: {e}");
                                last_bad_log = Some(now);
                            }
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    if last_rx_error_log
                        .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1))
                    {
                        log_warn!("[udp] временная ошибка приёма: {e}");
                        last_rx_error_log = Some(now);
                    }
                    break;
                }
            }
        }

        // --- Fixed-rate output tick: watchdog, smoothing, rate-limited HID write.
        if now >= next_tick {
            let tick_now = Instant::now();
            next_tick += tick_len;
            if next_tick <= tick_now {
                // Fell behind: skip missed ticks instead of bursting HID reports.
                next_tick = tick_now + tick_len;
            }

            let watchdog = Duration::from_millis(config.watchdog_ms);
            let keepalive = Duration::from_millis(config.keepalive_ms);
            let fresh_race = last_packet_at
                .filter(|at| tick_now.duration_since(*at) <= watchdog)
                .and_then(|_| latest.as_ref())
                .filter(|t| t.is_race_on);

            if let Some(t) = fresh_race {
                output = engine.tick(t);
                if !race_active {
                    log_info!("[race] IsRaceOn=1 — телеметрия пошла, каналы активны");
                    race_active = true;
                }
            } else {
                let was_active = race_active;
                engine.reset();
                peaks.reset_history();
                output = [0, 0, 0, 0];
                if was_active {
                    let reason = if last_packet_at.is_none() {
                        "нет телеметрии"
                    } else {
                        "watchdog истёк"
                    };
                    log_info!("[safety] {reason} — отправляю 0,0,0,0");
                }
                race_active = false;
            }

            // Hysteresis: send on >=hid_min_delta changes, immediate 0 <-> >0
            // transitions, and keepalive ONLY while at least one motor is active.
            let _ = maybe_send(
                &mut hid,
                output,
                &mut last_sent,
                &mut last_send_at,
                tick_now,
                keepalive,
                config.hid_min_delta,
            );
        }
        for (peak, &level) in peak_out.iter_mut().zip(&output) {
            *peak = (*peak).max(level);
        }

        // --- Once-per-second status line.
        let status_now = Instant::now();
        if status_now.duration_since(last_status) >= Duration::from_secs(1) {
            let elapsed = status_now
                .duration_since(window_start)
                .as_secs_f64()
                .max(0.001);
            let pps = window_packets as f64 / elapsed;
            window_packets = 0;
            window_start = status_now;
            last_status = status_now;

            let age_text = last_packet_at
                .map(|at| {
                    format!(
                        "{:.0}мс",
                        status_now.duration_since(at).as_secs_f64() * 1000.0
                    )
                })
                .unwrap_or_else(|| "нет".to_string());
            let racing_now = last_packet_at.map_or(false, |at| {
                status_now.duration_since(at) <= Duration::from_millis(config.watchdog_ms)
            }) && latest.as_ref().map_or(false, |t| t.is_race_on);
            let peak = peaks.take();
            let peak_out_snapshot = peak_out;
            peak_out = [0; 4];
            let speed_kmh = current_speed_kmh(latest.as_ref(), racing_now);
            let gear = current_gear(latest.as_ref(), racing_now);
            let (hid_tx, hid_err, max_write_ms) = hid.take_stats();

            log_info!(
                "[status] udp={:.0}/с (всего {}, брак {}) возраст={} race={} | L={} R={} LT={} RT={} (pk {}/{}/{}/{}) | max_slip_f={:.2} max_slip_r={:.2} max_rumble={:.3} max_impact_m={:.4} max_crash_a={:.1} speed_kmh={:.1} max_rpm_r={:.3} g={} | hid={} hid_tx={}/с hid_err={} max_write_ms={:.1} | rate={}Гц",
                pps,
                total_packets,
                total_bad,
                age_text,
                if racing_now { "ON" } else { "OFF" },
                output[CH_LEFT_GRIP],
                output[CH_RIGHT_GRIP],
                output[CH_LEFT_TRIGGER],
                output[CH_RIGHT_TRIGGER],
                peak_out_snapshot[CH_LEFT_GRIP],
                peak_out_snapshot[CH_RIGHT_GRIP],
                peak_out_snapshot[CH_LEFT_TRIGGER],
                peak_out_snapshot[CH_RIGHT_TRIGGER],
                peak.max_slip_f,
                peak.max_slip_r,
                peak.max_rumble,
                peak.max_impact_m,
                peak.max_crash_a,
                speed_kmh,
                peak.max_rpm_r,
                gear,
                if hid.link.is_connected() {
                    "connected"
                } else {
                    "waiting"
                },
                hid_tx,
                hid_err,
                max_write_ms,
                config.send_rate_hz
            );
        }

        // Short sleep until the next tick (or at most 5 ms, so Ctrl+C is handled fast).
        let until_tick = next_tick.saturating_duration_since(Instant::now());
        let nap = until_tick.min(Duration::from_millis(5));
        if !nap.is_zero() {
            std::thread::sleep(nap);
        }
    }

    // --- Shutdown path: stop the engine, write zero using the current protocol,
    // close the handle (disconnect and Drop write backup zeros).
    engine.reset();
    match hid.shutdown() {
        Some(Ok(n)) => log_info!("[exit] Аварийный стоп 0,0,0,0 отправлен ({n} байт). Выход."),
        Some(Err(e)) => log_error!(
            "[exit] Не удалось записать 0,0,0,0 при выходе: {e}. Устройство закрывается; при отключении питания моторы остановятся."
        ),
        None => log_info!("[exit] HID не был подключён; аварийный стоп не требуется."),
    }

    Ok(())
}

/// Loads `config.json` for `--test` without creating it or panicking on broken
/// JSON; missing/unreadable files fall back to `Config::default()`.
fn load_test_config() -> Config {
    let path = config_path();
    if !path.exists() {
        return Config::default();
    }
    config::load(&path).unwrap_or_else(|_| Config::default())
}

/// Explicit CLI flags override `config.json`; unset flags inherit video/pid protocol.
fn resolve_test_options(
    cfg: &Config,
    report_id: Option<u8>,
    with_checksum: Option<bool>,
) -> (u8, bool) {
    (
        report_id.unwrap_or(cfg.report_id),
        with_checksum.unwrap_or(cfg.with_checksum),
    )
}

fn run(mode: Mode) -> Result<(), String> {
    match mode {
        Mode::Help => {
            print_help();
            Ok(())
        }
        Mode::Test {
            report_id,
            with_checksum,
        } => {
            let cfg = load_test_config();
            let (report_id, with_checksum) = resolve_test_options(&cfg, report_id, with_checksum);
            run_test(&cfg, report_id, with_checksum)
        }
        Mode::DumpUdp => run_dump_udp(),
        Mode::MockFh6 => run_mock_fh6(),
        Mode::Normal => run_normal(),
    }
}

/// Console entry point. Shared by `vader5-fh6-cli` and the GUI binary's legacy flags.
pub fn main_entry(args: Vec<String>) -> ExitCode {
    platform::init_console();

    let mode = match parse_cli(args) {
        Ok(Mode::Help) => {
            // Help is plain text, not a timestamped log stream.
            print_help();
            return ExitCode::SUCCESS;
        }
        Ok(mode) => mode,
        Err(e) => {
            init_logging();
            platform::install_ctrl_handler();
            log_error!("[cli] {e}");
            return ExitCode::FAILURE;
        }
    };

    init_logging();
    platform::install_ctrl_handler();

    match run(mode) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log_error!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keeper::should_send_hid;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn cli_defaults_to_normal_mode() {
        assert_eq!(parse_cli(args(&[])).unwrap(), Mode::Normal);
    }

    #[test]
    fn cli_parses_test_options() {
        assert_eq!(
            parse_cli(args(&["--test"])).unwrap(),
            Mode::Test {
                report_id: None,
                with_checksum: None
            }
        );
        assert_eq!(
            parse_cli(args(&["--test", "--checksum", "--report-id", "3"])).unwrap(),
            Mode::Test {
                report_id: Some(3),
                with_checksum: Some(true)
            }
        );
        assert_eq!(
            parse_cli(args(&["--test", "--report-id=0x0A"])).unwrap(),
            Mode::Test {
                report_id: Some(10),
                with_checksum: None
            }
        );
    }

    #[test]
    fn test_mode_inherits_config_ids_and_protocol_unless_cli_overrides() {
        let mut cfg = Config::default();
        cfg.vid = 0x1234;
        cfg.pid = 0x5678;
        cfg.report_id = 3;
        cfg.with_checksum = true;
        assert_eq!(resolve_test_options(&cfg, None, None), (3, true));
        assert_eq!(resolve_test_options(&cfg, Some(0), Some(false)), (0, false));
        assert_eq!(resolve_test_options(&cfg, Some(7), None), (7, true));
        assert_eq!(resolve_test_options(&cfg, None, Some(false)), (3, false));
    }

    #[test]
    fn cli_rejects_invalid_combinations() {
        assert!(parse_cli(args(&["--test", "--dump-udp"])).is_err());
        assert!(parse_cli(args(&["--checksum"])).is_err());
        assert!(parse_cli(args(&["--report-id", "3"])).is_err());
        assert!(parse_cli(args(&["--test", "--report-id", "256"])).is_err());
        assert!(parse_cli(args(&["--test", "--report-id"])).is_err());
        assert!(parse_cli(args(&["--nope"])).is_err());
    }

    #[test]
    fn status_peaks_track_raw_maxima_and_reset_per_window() {
        let mut p = StatusPeaks::default();

        let mut a = Telemetry::default();
        a.is_race_on = true;
        a.tire_slip_ratio = [-1.5, 0.8, 3.3, -0.5];
        a.tire_combined_slip = [2.2, 0.1, 3.4, 1.0];
        a.surface_rumble = [0.2, 0.7, 0.1, 0.0];
        a.wheel_on_rumble_strip = [0.0, 0.1, 0.9, 0.0];
        a.suspension_travel_m = [0.055, 0.060, 0.050, 0.055];
        a.engine_max_rpm = 10_000.0;
        a.current_engine_rpm = 9_200.0;
        p.observe(&a);

        let mut b = a.clone();
        b.tire_slip_ratio = [0.5, 0.4, 3.5, 0.2];
        b.tire_combined_slip = [0.3, 0.6, 0.2, 2.8];
        b.surface_rumble = [0.4, 0.1, 0.95, 0.0];
        b.wheel_on_rumble_strip = [0.0, 0.0, 0.0, 0.8];
        b.suspension_travel_m = [0.065, 0.050, 0.060, 0.045];
        b.current_engine_rpm = 9_800.0;
        p.observe(&b);

        let s = p.take();
        assert!(
            (s.max_slip_f - 2.2).abs() < 1e-5,
            "front slip {}",
            s.max_slip_f
        );
        assert!(
            (s.max_slip_r - 3.5).abs() < 1e-5,
            "rear slip {}",
            s.max_slip_r
        );
        assert!(
            (s.max_rumble - 0.95).abs() < 1e-5,
            "rumble {}",
            s.max_rumble
        );
        assert!(
            (s.max_impact_m - 0.010).abs() < 1e-5,
            "impact {}",
            s.max_impact_m
        );
        assert!(
            (s.max_rpm_r - 0.98).abs() < 1e-5,
            "rpm ratio {}",
            s.max_rpm_r
        );

        // take() starts a new peak window but keeps the previous suspension sample:
        // the same suspension height must not create an impact delta in the next window.
        assert_eq!(p.take(), PeakSnapshot::default());
        let mut c = Telemetry::default();
        c.is_race_on = true;
        c.suspension_travel_m = b.suspension_travel_m;
        p.observe(&c);
        assert_eq!(p.take(), PeakSnapshot::default());

        // IsRaceOn == 0 clears suspension history: resuming at another height is not an impact.
        p.observe(&b);
        p.observe(&Telemetry::default());
        let mut after_menu = b.clone();
        after_menu.suspension_travel_m = [0.090, 0.050, 0.060, 0.045];
        p.observe(&after_menu);
        let s = p.take();
        assert_eq!(s.max_impact_m, 0.0);
    }

    #[test]
    fn status_peaks_ignore_non_finite_values_and_reset_history() {
        let mut p = StatusPeaks::default();
        let mut a = Telemetry::default();
        a.is_race_on = true;
        a.tire_slip_ratio = [f32::NAN, f32::INFINITY, -f32::INFINITY, 2.5];
        a.tire_combined_slip = [f32::NAN; 4];
        a.surface_rumble = [f32::INFINITY, 0.25, f32::NAN, -1.0];
        a.wheel_on_rumble_strip = [0.0; 4];
        a.suspension_travel_m = [0.055; 4];
        a.engine_max_rpm = 10_000.0;
        a.current_engine_rpm = f32::NAN;
        p.observe(&a);
        let s = p.take();
        assert_eq!(s.max_slip_f, 0.0);
        assert_eq!(s.max_slip_r, 2.5);
        assert_eq!(s.max_rumble, 0.25);
        assert_eq!(s.max_impact_m, 0.0);
        assert_eq!(s.max_rpm_r, 0.0);

        // A corrupt suspension frame clears history; the next good frame is not a jolt.
        p.observe(&a);
        let mut bad = a.clone();
        bad.suspension_travel_m = [f32::NAN; 4];
        p.observe(&bad);
        let mut good = a.clone();
        good.tire_slip_ratio = [0.1; 4];
        good.tire_combined_slip = [0.1; 4];
        good.surface_rumble = [0.1; 4];
        good.suspension_travel_m = [0.090; 4];
        p.observe(&good);
        let s = p.take();
        assert_eq!(s.max_impact_m, 0.0);

        // Explicit history reset behaves the same way.
        p.observe(&good);
        p.reset_history();
        good.suspension_travel_m = [0.030; 4];
        p.observe(&good);
        assert_eq!(p.take().max_impact_m, 0.0);
    }

    #[test]
    fn status_speed_kmh_is_zero_when_not_racing_and_converts_mps() {
        let mut t = Telemetry::default();
        t.speed_ms = 10.0;
        assert_eq!(current_speed_kmh(None, true), 0.0);
        assert_eq!(current_speed_kmh(Some(&t), false), 0.0);
        assert!((current_speed_kmh(Some(&t), true) - 36.0).abs() < 1e-9);
        t.speed_ms = f32::NAN;
        assert_eq!(current_speed_kmh(Some(&t), true), 0.0);
        t.speed_ms = -5.0;
        assert_eq!(current_speed_kmh(Some(&t), true), 0.0);
    }

    #[test]
    fn status_gear_is_zero_when_not_racing_and_reads_packet_gear() {
        let mut t = Telemetry::default();
        t.gear = 2;
        assert_eq!(current_gear(None, true), 0);
        assert_eq!(current_gear(Some(&t), false), 0);
        assert_eq!(current_gear(Some(&t), true), 2);
    }

    #[test]
    fn hid_min_delta_hysteresis_and_immediate_zero_crossings() {
        let last = Some([50u8, 50, 10, 10]);

        // Non-zero -> non-zero with max delta 2 (< 3): suppressed without keepalive.
        assert!(!should_send_hid(last, [52, 50, 11, 10], 3, false));
        // Exactly min_delta=3: sent.
        assert!(should_send_hid(last, [53, 50, 11, 10], 3, false));
        // Any smaller change is still suppressed while all motors stay non-zero.
        assert!(!should_send_hid(last, [50, 49, 10, 8], 3, false));

        // Strict zero transition is always immediate, even if delta were below min_delta
        // or min_delta is huge.
        assert!(should_send_hid(
            Some([1, 0, 0, 0]),
            [0, 0, 0, 0],
            255,
            false
        ));
        assert!(should_send_hid(
            Some([1, 1, 1, 1]),
            [0, 0, 0, 0],
            255,
            false
        ));
        // Leaving zero is always immediate, even for a 1-unit motor start.
        assert!(should_send_hid(
            Some([0, 0, 0, 0]),
            [1, 0, 0, 0],
            255,
            false
        ));
        assert!(should_send_hid(
            Some([0, 0, 0, 0]),
            [0, 0, 0, 3],
            255,
            false
        ));
        // A single motor stopping (others stay non-zero) is immediate too.
        assert!(should_send_hid(
            Some([50, 50, 1, 10]),
            [50, 50, 0, 10],
            255,
            false
        ));
        // A single motor starting is immediate too.
        assert!(should_send_hid(
            Some([50, 50, 0, 10]),
            [50, 50, 1, 10],
            255,
            false
        ));

        // Unknown previous state always sends once.
        assert!(should_send_hid(None, [0, 0, 0, 0], 3, false));

        // Same non-zero output: only keepalive sends it.
        assert!(!should_send_hid(
            Some([50, 50, 10, 10]),
            [50, 50, 10, 10],
            3,
            false
        ));
        assert!(should_send_hid(
            Some([50, 50, 10, 10]),
            [50, 50, 10, 10],
            3,
            true
        ));

        // Small drift is refreshed by keepalive when active, not before it is due.
        assert!(!should_send_hid(last, [51, 50, 10, 10], 3, false));
        assert!(should_send_hid(last, [51, 50, 10, 10], 3, true));
    }

    #[test]
    fn hid_keepalive_is_only_sent_while_at_least_one_motor_is_active() {
        // Idle zero: never keepalive, even when the interval is due.
        assert!(!should_send_hid(Some([0, 0, 0, 0]), [0, 0, 0, 0], 3, true));
        // Leaving zero is immediate even for a value below min_delta.
        assert!(should_send_hid(Some([0, 0, 0, 0]), [2, 0, 0, 0], 3, false));
        // Once active, unchanged non-zero output is refreshed when keepalive is due.
        assert!(should_send_hid(Some([0, 0, 0, 1]), [0, 0, 0, 1], 3, true));
        assert!(should_send_hid(
            Some([210, 0, 0, 0]),
            [210, 0, 0, 0],
            3,
            true
        ));
        // Zero transition is sent once immediately (not a keepalive)...
        assert!(should_send_hid(
            Some([210, 0, 0, 0]),
            [0, 0, 0, 0],
            3,
            false
        ));
        // ...and after that, idle zero stays silent forever.
        assert!(!should_send_hid(Some([0, 0, 0, 0]), [0, 0, 0, 0], 3, true));
    }

    #[test]
    fn write_stats_window_tracks_tx_errors_and_max_then_resets() {
        let mut stats = WriteStatsWindow::default();
        stats.observe(true, 4.2);
        stats.observe(true, 21.5);
        stats.observe(false, 7.25);
        let (tx, err, max_ms) = stats.take();
        assert_eq!(tx, 3);
        assert_eq!(err, 1);
        assert!((max_ms - 21.5).abs() < 1e-9);
        assert_eq!(stats.take(), (0, 0, 0.0));
        // Non-finite timing must not poison the maximum.
        stats.observe(true, f64::NAN);
        assert_eq!(stats.take(), (1, 0, 0.0));
    }

    #[test]
    fn status_peaks_track_max_crash_accel_and_reset_history() {
        let mut p = StatusPeaks::default();
        let mut a = Telemetry::default();
        a.is_race_on = true;
        a.timestamp_ms = 1_000;
        a.speed_ms = 20.75; // 74.7 km/h
        a.acceleration = [30.0, 9.8, 20.0]; // hypot = 36.06 m/s²
        p.observe(&a);
        assert!((p.take().max_crash_a - 36.0555).abs() < 0.01);

        // One-frame 74.7 -> 9.5 km/h collision: 18.11 m/s drop over 16 ms = ~1132 m/s².
        let mut b = a.clone();
        b.timestamp_ms = 1_016;
        b.speed_ms = 2.64; // 9.5 km/h
        b.acceleration = [0.0, 9.8, 0.0];
        p.observe(&b);
        let peak = p.take().max_crash_a;
        assert!(peak > 1_000.0, "crash peak {peak}");

        // reset_history forgets speed/Ay history: the same drop cannot fake a spike.
        p.observe(&a);
        let _ = p.take(); // clear peak window, keep history from `a`
        p.reset_history();
        p.observe(&b);
        let quiet = p.take().max_crash_a;
        assert!(quiet < 1.0, "after reset history crash peak {quiet}");
    }

    #[test]
    fn reserved_port_range_is_rejected_before_binding() {
        for port in [5200u16, 5250, 5300] {
            let cfg = Config {
                bind_addr: format!("127.0.0.1:{port}"),
                ..Config::default()
            };
            let err = bind_udp(&cfg).unwrap_err();
            assert!(err.contains("5200–5300"), "{err}");
        }
        assert!(bind_udp(&Config {
            bind_addr: "not-an-address".into(),
            ..Config::default()
        })
        .is_err());
        assert!(bind_udp(&Config {
            bind_addr: "127.0.0.1:0".into(),
            ..Config::default()
        })
        .is_err());
    }
}
