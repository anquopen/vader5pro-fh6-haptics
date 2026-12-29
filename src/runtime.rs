//! Realtime background worker: UDP receive, physics ticks, HID writes, mock
//! sender, test overrides and a lock-light snapshot for the desktop GUI.
//!
//! Threading contract:
//! * This worker is the ONLY owner of `HidKeeper` / `HidLink` after start.
//! * The snapshot mutex is held only for a tiny struct copy/update.
//! * `HidDevice::write` never runs while any mutex is locked.
//! * Dropping `RuntimeHandle` (or closing the GUI window) stops the worker,
//!   writes `0,0,0,0`, closes HID (RAII stop in `HidLink::drop` as backup) and
//!   saves `config.json`.

use crate::config::{self, Config, ConfigWatcher};
use crate::haptics::{
    HapticsEngine, CH_LEFT_GRIP, CH_LEFT_TRIGGER, CH_RIGHT_GRIP, CH_RIGHT_TRIGGER,
};
use crate::keeper::{maybe_send, HidKeeper};
use crate::logging;
use crate::metrics::{axle_slip_max, rumble_max, StatusPeaks};
use crate::mock::{frames_for_ms, mock_frame, scenario_duration_ms, MOCK_PHASES, MOCK_UDP_HZ};
use crate::net::{bind_udp, loopback_target};
use crate::telemetry::{parse_fh6_packet, Telemetry, PACKET_LEN};
use crate::{config_path, log_error, log_info, log_path, log_warn};
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long a one-click motor test keeps the selected channel(s) active.
pub const TEST_MOTOR_DURATION_MS: u64 = 800;
/// How long the "Stop (0)" button holds all channels at zero even during a race.
pub const STOP_HOLD_MS: u64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameState {
    Waiting,
    InRace,
    InMenu,
}

impl GameState {
    pub fn label_ru(self) -> &'static str {
        match self {
            GameState::Waiting => "Ожидание FH6",
            GameState::InRace => "В заезде",
            GameState::InMenu => "В меню",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotorTest {
    All,
    LeftGrip,
    RightGrip,
    LeftTrigger,
    RightTrigger,
    Stop,
}

impl MotorTest {
    pub fn levels(self) -> [u8; 4] {
        match self {
            MotorTest::All => [255, 255, 255, 255],
            MotorTest::LeftGrip => [255, 0, 0, 0],
            MotorTest::RightGrip => [0, 255, 0, 0],
            MotorTest::LeftTrigger => [0, 0, 255, 0],
            MotorTest::RightTrigger => [0, 0, 0, 255],
            MotorTest::Stop => [0, 0, 0, 0],
        }
    }
}

#[derive(Debug, Clone)]
pub enum RuntimeCommand {
    UpdateConfig(Config),
    /// The GUI explicitly saved `config.json`; sync the watcher before applying.
    ConfigSaved(Config),
    TestMotor(MotorTest),
    StopMotors,
    ReconnectHid,
    StartMock,
    StopMock,
}

/// Tiny copy of the realtime state for the GUI. Updated ~30-60 times per second
/// on the worker thread and read with a very short mutex lock.
#[derive(Debug, Clone)]
pub struct RuntimeSnapshot {
    pub hid_connected: bool,
    pub hid_interface: String,
    pub hid_tx_per_s: u32,
    pub hid_err_per_s: u32,
    pub hid_max_write_ms: f64,
    pub hid_last_write_ms: f64,

    pub game_state: GameState,
    pub packets_per_s: f64,
    pub packets_total: u64,
    pub packets_bad: u64,
    pub packet_age_ms: Option<f64>,

    pub speed_kmh: f32,
    pub gear: u8,
    pub rpm_ratio: f32,

    pub levels: [u8; 4],
    pub slip_f: f32,
    pub slip_r: f32,
    pub rumble: f32,
    pub impact_m: f32,
    pub crash_accel: f32,

    pub mock_active: bool,
    pub test_active: bool,

    pub bind_addr: String,
    pub bound_addr: Option<String>,
    pub bind_error: Option<String>,
    pub last_error: Option<String>,

    /// Bumped only when the worker re-read `config.json` from disk via the watcher.
    pub config_rev: u64,
    /// Latest config read from disk by the watcher (for GUI synchronization).
    pub synced_config: Option<Config>,
}

impl Default for RuntimeSnapshot {
    fn default() -> Self {
        Self {
            hid_connected: false,
            hid_interface: "—".to_string(),
            hid_tx_per_s: 0,
            hid_err_per_s: 0,
            hid_max_write_ms: 0.0,
            hid_last_write_ms: 0.0,
            game_state: GameState::Waiting,
            packets_per_s: 0.0,
            packets_total: 0,
            packets_bad: 0,
            packet_age_ms: None,
            speed_kmh: 0.0,
            gear: 0,
            rpm_ratio: 0.0,
            levels: [0; 4],
            slip_f: 0.0,
            slip_r: 0.0,
            rumble: 0.0,
            impact_m: 0.0,
            crash_accel: 0.0,
            mock_active: false,
            test_active: false,
            bind_addr: "127.0.0.1:20440".to_string(),
            bound_addr: None,
            bind_error: None,
            last_error: None,
            config_rev: 0,
            synced_config: None,
        }
    }
}

struct SharedState {
    snapshot: Mutex<RuntimeSnapshot>,
}

impl SharedState {
    fn publish<F: FnOnce(&mut RuntimeSnapshot)>(&self, edit: F) {
        if let Ok(mut snap) = self.snapshot.lock() {
            edit(&mut snap);
        }
    }
}

/// Handle owned by the GUI. Dropping it guarantees worker stop, HID zero report
/// and config save via the worker's shutdown path.
pub struct RuntimeHandle {
    shared: Arc<SharedState>,
    tx: Sender<RuntimeCommand>,
    stop: Arc<AtomicBool>,
    mock_stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl RuntimeHandle {
    /// Starts the realtime worker using `config.json` next to the executable.
    pub fn spawn() -> Self {
        init_runtime_logging();
        let path = config_path();
        let (config, watcher) = load_startup_config(&path);
        let shared = Arc::new(SharedState {
            snapshot: Mutex::new(RuntimeSnapshot {
                bind_addr: config.bind_addr.clone(),
                ..RuntimeSnapshot::default()
            }),
        });
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let mock_stop = Arc::new(AtomicBool::new(false));
        let worker = Worker::new(path, config, watcher, shared.clone(), mock_stop.clone());
        let thread_stop = stop.clone();
        let join = thread::Builder::new()
            .name("vader5-haptics-rt".to_string())
            .spawn(move || worker.run(rx, thread_stop))
            .ok();
        Self {
            shared,
            tx,
            stop,
            mock_stop,
            join,
        }
    }

    pub fn snapshot(&self) -> RuntimeSnapshot {
        self.shared
            .snapshot
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn send(&self, command: RuntimeCommand) -> bool {
        self.tx.send(command).is_ok()
    }

    pub fn apply_config(&self, config: Config) -> bool {
        self.send(RuntimeCommand::UpdateConfig(config))
    }

    /// Notifies the worker that the GUI has just written `config.json`.
    pub fn config_saved(&self, config: Config) -> bool {
        self.send(RuntimeCommand::ConfigSaved(config))
    }

    pub fn test_motor(&self, motor: MotorTest) -> bool {
        self.send(RuntimeCommand::TestMotor(motor))
    }

    pub fn stop_motors(&self) -> bool {
        self.send(RuntimeCommand::StopMotors)
    }

    pub fn reconnect_hid(&self) -> bool {
        self.send(RuntimeCommand::ReconnectHid)
    }

    pub fn start_mock(&self) -> bool {
        self.send(RuntimeCommand::StartMock)
    }

    pub fn stop_mock(&self) -> bool {
        self.send(RuntimeCommand::StopMock)
    }

    /// Stops the worker and waits for its final 0,0,0,0 + config save.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.mock_stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for RuntimeHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Initializes `[HH:MM:SS]` logging to `vader5-fh6.log` next to the exe.
/// Enabling/disabling by `log_file` happens right after config load.
pub fn init_runtime_logging() {
    logging::init(Some(log_path()));
    let path = config_path();
    let log_enabled = if path.exists() {
        config::load(&path).map(|c| c.log_file).unwrap_or(true)
    } else {
        true
    };
    if let Some(err) = logging::set_file_enabled(log_enabled) {
        log_warn!(
            "[log] не удалось открыть {}: {err}; пишу только в консоль/в память",
            log_path().display()
        );
    }
}

fn apply_log_file(enabled: bool) {
    if let Some(err) = logging::set_file_enabled(enabled) {
        log_warn!(
            "[log] не удалось открыть {}: {err}; пишу только в консоль/в память",
            log_path().display()
        );
    }
}

fn load_startup_config(path: &PathBuf) -> (Config, ConfigWatcher) {
    match config::write_default_if_missing(path) {
        Ok(true) => log_info!("[config] создан файл по умолчанию: {}", path.display()),
        Ok(false) => {}
        Err(e) => log_warn!("[config] {e}. Работаю на значениях по умолчанию."),
    }

    let config = match config::load(path) {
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
    let watcher = ConfigWatcher::new(path.clone());
    (config, watcher)
}

#[derive(Default, Clone, Copy)]
struct LiveMetrics {
    slip_f: f32,
    slip_r: f32,
    rumble: f32,
    impact_m: f32,
    crash_accel: f32,
    prev_susp_m: Option<[f32; 4]>,
}

impl LiveMetrics {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn observe(&mut self, t: &Telemetry, crash_a: f32) {
        if !t.is_race_on {
            self.reset();
            return;
        }
        self.slip_f = axle_slip_max(t, true);
        self.slip_r = axle_slip_max(t, false);
        self.rumble = rumble_max(t);
        self.crash_accel = crash_a;
        let susp = t.suspension_travel_m;
        if susp.iter().all(|v| v.is_finite()) {
            if let Some(prev) = self.prev_susp_m {
                let mut delta = 0.0f32;
                for w in 0..4 {
                    delta = delta.max((susp[w] - prev[w]).abs());
                }
                self.impact_m = delta;
            } else {
                self.impact_m = 0.0;
            }
            self.prev_susp_m = Some(susp);
        } else {
            self.prev_susp_m = None;
            self.impact_m = 0.0;
        }
    }
}

fn runtime_relevant(config: &Config) -> Config {
    let mut c = config.clone();
    c.ui_theme.clear();
    c.ui_font.clear();
    c.ui_lang.clear();
    c.ui_scale_percent = 0;
    c.ui_animations = false;
    c
}

struct TestOverride {
    levels: [u8; 4],
    until: Instant,
}

struct Worker {
    shared: Arc<SharedState>,
    config_path: PathBuf,
    config: Config,
    watcher: ConfigWatcher,
    socket: Option<UdpSocket>,
    bound_addr: Option<SocketAddr>,
    hid: HidKeeper,
    engine: HapticsEngine,
    output: [u8; 4],
    /// Per-channel output maxima since the previous `[status]` line.
    peak_out: [u8; 4],
    last_sent: Option<[u8; 4]>,
    last_send_at: Option<Instant>,
    latest: Option<Telemetry>,
    last_packet_at: Option<Instant>,
    race_active: bool,
    peaks: StatusPeaks,
    live: LiveMetrics,
    buf: [u8; 600],

    total_packets: u64,
    total_bad: u64,
    window_packets: u64,
    window_start: Instant,
    last_status: Instant,
    last_status_log_at: Instant,
    last_status_logged_idle: bool,
    config_log_due: Option<Instant>,
    config_log_source: &'static str,
    last_bad_log: Option<Instant>,
    last_rx_error_log: Option<Instant>,

    tick_len: Duration,
    next_tick: Instant,

    test_override: Option<TestOverride>,
    /// While set, the "Stop (0)" button keeps all channels at zero (even in a race).
    stop_hold_until: Option<Instant>,
    mock_stop: Arc<AtomicBool>,
    mock_join: Option<JoinHandle<()>>,
    mock_active: bool,
}

impl Worker {
    fn new(
        config_path: PathBuf,
        config: Config,
        watcher: ConfigWatcher,
        shared: Arc<SharedState>,
        mock_stop: Arc<AtomicBool>,
    ) -> Self {
        let mut snap = RuntimeSnapshot::default();
        snap.bind_addr = config.bind_addr.clone();
        shared.publish(|s| *s = snap);

        let (socket, bound_addr, bind_error) = match bind_udp(&config) {
            Ok((socket, addr)) => match socket.set_nonblocking(true) {
                Ok(()) => {
                    log_info!(
                        "[udp] Слушаю {addr} (FH6 Data Out, строго 324 байта). Диапазон 5200–5300 не используется."
                    );
                    (Some(socket), Some(addr), None)
                }
                Err(e) => {
                    let msg = format!("не удалось перевести UDP-сокет в nonblocking: {e}");
                    log_error!("[udp] {msg}");
                    (None, None, Some(msg))
                }
            },
            Err(e) => {
                log_error!("[udp] {e}");
                (None, None, Some(e))
            }
        };
        if let Some(err) = &bind_error {
            shared.publish(|s| s.bind_error = Some(err.clone()));
        }
        if let Some(addr) = bound_addr {
            shared.publish(|s| s.bound_addr = Some(addr.to_string()));
        }

        let mut hid = HidKeeper::new_with_ids(
            config.vid,
            config.pid,
            config.report_id,
            config.with_checksum,
        );
        let now = Instant::now();
        let mut last_sent = None;
        if hid.ensure_connected(now) {
            last_sent = Some([0, 0, 0, 0]);
        }

        let tick_len = Duration::from_secs_f64(1.0 / f64::from(config.send_rate_hz.max(1)));
        let engine = HapticsEngine::from_config(&config);
        let shared_iface = shared.clone();
        let hid_iface = hid.link.open_info().map(|i| {
            format!(
                "if={} · usage_page=0x{:04X}",
                i.interface_number, i.usage_page
            )
        });
        shared_iface.publish(|s| {
            s.hid_connected = hid.link.is_connected();
            if let Some(text) = hid_iface {
                s.hid_interface = text;
            }
        });

        Self {
            shared,
            config_path,
            config,
            watcher,
            socket,
            bound_addr,
            hid,
            engine,
            output: [0; 4],
            peak_out: [0; 4],
            last_sent,
            last_send_at: None,
            latest: None,
            last_packet_at: None,
            race_active: false,
            peaks: StatusPeaks::default(),
            live: LiveMetrics::default(),
            buf: [0u8; 600],
            total_packets: 0,
            total_bad: 0,
            window_packets: 0,
            window_start: now,
            last_status: now - Duration::from_secs(10),
            last_status_log_at: now - Duration::from_secs(30),
            last_status_logged_idle: false,
            config_log_due: None,
            config_log_source: "из GUI",
            last_bad_log: None,
            last_rx_error_log: None,
            tick_len,
            next_tick: now,
            test_override: None,
            stop_hold_until: None,
            mock_stop,
            mock_join: None,
            mock_active: false,
        }
    }

    fn run(mut self, rx: Receiver<RuntimeCommand>, stop: Arc<AtomicBool>) {
        log_info!(
            "[run] Фоновый поток управления запущен. Файл конфига: {}",
            self.config_path.display()
        );
        while !stop.load(Ordering::SeqCst) {
            let mut dirty = false;
            while let Ok(command) = rx.try_recv() {
                self.handle_command(command);
                dirty = true;
            }

            let now = Instant::now();

            // --- Hot reload: at most once per second, only when mtime/size changed.
            if let Some(reload) = self.watcher.poll() {
                match reload {
                    Err(e) => {
                        log_warn!("[config] {e}. Оставляю прежний конфиг.");
                        self.shared.publish(|s| s.last_error = Some(e));
                    }
                    Ok(candidate) => {
                        // The file was really re-read from disk: let the GUI adopt it.
                        self.shared.publish(|s| {
                            s.config_rev = s.config_rev.wrapping_add(1);
                            s.synced_config = Some(candidate.clone());
                        });
                        dirty = true;
                        if candidate != self.config {
                            self.apply_config(candidate, "горячая перезагрузка", now);
                        }
                    }
                }
            }

            // --- Finish a completed embedded mock scenario.
            if self.mock_active {
                let finished = self
                    .mock_join
                    .as_ref()
                    .map_or(true, |handle| handle.is_finished());
                if finished {
                    if let Some(handle) = self.mock_join.take() {
                        let _ = handle.join();
                    }
                    self.mock_active = false;
                    log_info!("[mock] Встроенный тест FH6 завершён.");
                }
            }

            // --- HID: initial connect / periodic reconnect after sleep or unplug.
            if self.hid.ensure_connected(now) {
                // connect() already wrote 0,0,0,0; the next non-zero output goes out
                // immediately via the zero-crossing rule, while zero needs no keepalive.
                self.last_sent = Some([0, 0, 0, 0]);
                self.last_send_at = None;
                dirty = true;
            }

            // --- Drain all pending UDP packets without blocking.
            if self.drain_udp(now) {
                dirty = true;
            }

            // --- Fixed-rate output tick: watchdog, smoothing, rate-limited HID write.
            let now = Instant::now();
            if now >= self.next_tick {
                self.run_tick(now);
                dirty = true;
            }

            // --- Debounced `[config]` log line (~250 ms after the last live edit).
            if let Some(due) = self.config_log_due {
                if Instant::now() >= due {
                    self.config_log_due = None;
                    self.log_config_summary();
                }
            }

            // --- Once-per-second status line + HID stats snapshot.
            let status_now = Instant::now();
            if status_now.duration_since(self.last_status) >= Duration::from_secs(1) {
                self.emit_status(status_now);
                dirty = true;
            }

            if dirty {
                self.publish_snapshot(Instant::now());
            }

            // Short sleep until the next tick (or at most 5 ms, so commands/Ctrl+C are fast).
            let until_tick = self.next_tick.saturating_duration_since(Instant::now());
            let nap = until_tick.min(Duration::from_millis(5));
            if !nap.is_zero() {
                thread::sleep(nap);
            }
        }

        self.shutdown();
    }

    fn handle_command(&mut self, command: RuntimeCommand) {
        let now = Instant::now();
        match command {
            RuntimeCommand::UpdateConfig(candidate) => {
                self.apply_config(candidate, "из GUI", now);
            }
            RuntimeCommand::ConfigSaved(candidate) => {
                self.watcher.mark_saved();
                self.apply_config(candidate, "из GUI (сохранено)", now);
            }
            RuntimeCommand::TestMotor(motor) => {
                self.start_test_motor(motor, now);
            }
            RuntimeCommand::StopMotors => {
                self.stop_motors(now);
            }
            RuntimeCommand::ReconnectHid => {
                self.hid.request_reconnect();
                self.last_sent = None;
                self.last_send_at = None;
                log_info!("[hid] Переподключение контроллера по запросу.");
                if self.hid.ensure_connected(now) {
                    self.last_sent = Some([0, 0, 0, 0]);
                }
            }
            RuntimeCommand::StartMock => {
                self.start_mock();
            }
            RuntimeCommand::StopMock => {
                self.stop_mock("остановлен пользователем");
            }
        }
    }

    /// Applies a candidate config. If a requested `bind_addr` change fails, the
    /// old socket and old address stay active while all other changed fields are
    /// still applied. `bind_error` is never cleared while no socket is bound.
    fn apply_config(&mut self, candidate: Config, source: &'static str, now: Instant) {
        let mut effective = candidate.sanitized();
        if effective == self.config {
            if self.socket.is_some() {
                self.shared.publish(|s| s.bind_error = None);
            }
            return;
        }
        // GUI-only preferences (theme/scale/animations) must not reset the engine
        // or spam the log; just remember them for the shutdown config save.
        if runtime_relevant(&effective) == runtime_relevant(&self.config) {
            self.config = effective;
            return;
        }
        let bind_changed = effective.bind_addr != self.config.bind_addr;
        let mut bind_failed = false;
        if bind_changed {
            match bind_udp(&effective) {
                Ok((new_socket, new_addr)) => match new_socket.set_nonblocking(true) {
                    Ok(()) => {
                        self.stop_mock("смена bind_addr");
                        self.socket = Some(new_socket);
                        self.bound_addr = Some(new_addr);
                        self.latest = None;
                        self.last_packet_at = None;
                        self.race_active = false;
                        self.peaks.reset_history();
                        self.live.reset();
                        log_info!("[config] новый bind_addr: слушаю {new_addr}");
                        self.shared.publish(|s| {
                            s.bind_error = None;
                            s.bound_addr = Some(new_addr.to_string());
                        });
                    }
                    Err(e) => {
                        let msg = format!(
                            "не удалось настроить новый UDP-сокет: {e}; адрес не изменён, остаётся {}",
                            self.config.bind_addr
                        );
                        log_warn!("[config] {msg}");
                        effective.bind_addr = self.config.bind_addr.clone();
                        bind_failed = true;
                        self.shared.publish(|s| {
                            s.bind_error = Some(msg.clone());
                            s.last_error = Some(msg);
                        });
                    }
                },
                Err(e) => {
                    let msg = format!(
                        "новый bind_addr '{}' не применён: {e}. Остаётся прежний адрес ({}).",
                        effective.bind_addr, self.config.bind_addr
                    );
                    log_warn!("[config] {msg}");
                    effective.bind_addr = self.config.bind_addr.clone();
                    bind_failed = true;
                    self.shared.publish(|s| {
                        s.bind_error = Some(e.clone());
                        s.last_error = Some(msg);
                    });
                }
            }
        }

        if effective.report_id != self.config.report_id
            || effective.with_checksum != self.config.with_checksum
            || effective.vid != self.config.vid
            || effective.pid != self.config.pid
        {
            let ids_changed = effective.vid != self.config.vid || effective.pid != self.config.pid;
            self.hid.update_protocol_full(
                effective.vid,
                effective.pid,
                effective.report_id,
                effective.with_checksum,
            );
            self.last_sent = None;
            self.last_send_at = None;
            if ids_changed && self.hid.ensure_connected(now) {
                self.last_sent = Some([0, 0, 0, 0]);
            }
        }

        self.tick_len = Duration::from_secs_f64(1.0 / f64::from(effective.send_rate_hz.max(1)));
        self.engine.set_config(&effective);
        self.peaks.reset_history();
        self.output = [0, 0, 0, 0];
        // If the socket is still down (initial bind failed) and the address was not
        // just changed, retry it. A failure updates bind_error instead of clearing it.
        if self.socket.is_none() && !bind_changed {
            self.retry_bind_if_needed();
        }
        if effective.log_file != self.config.log_file {
            apply_log_file(effective.log_file);
        }

        self.config = effective;
        // Log after ~250 ms of quiet: live slider drags apply instantly but write
        // a single compact `[config]` line once the user settles.
        self.config_log_source = source;
        self.config_log_due = Some(now + Duration::from_millis(250));
        let keep_error = bind_failed || self.socket.is_none();
        self.shared.publish(|s| {
            s.bind_addr = self.config.bind_addr.clone();
            if !keep_error {
                s.bind_error = None;
                s.last_error = None;
            }
        });
    }

    /// Retries binding `config.bind_addr` while no socket is open. Failures
    /// refresh `bind_error`/`last_error`; a success clears them.
    fn retry_bind_if_needed(&mut self) {
        if self.socket.is_some() {
            return;
        }
        match bind_udp(&self.config) {
            Ok((new_socket, new_addr)) => match new_socket.set_nonblocking(true) {
                Ok(()) => {
                    self.socket = Some(new_socket);
                    self.bound_addr = Some(new_addr);
                    self.latest = None;
                    self.last_packet_at = None;
                    self.peaks.reset_history();
                    log_info!("[config] UDP-сокет свободен: слушаю {new_addr}");
                    self.shared.publish(|s| {
                        s.bind_error = None;
                        s.bound_addr = Some(new_addr.to_string());
                    });
                }
                Err(e) => {
                    let msg = format!("не удалось перевести UDP-сокет в nonblocking: {e}");
                    self.shared.publish(|s| {
                        s.bind_error = Some(msg.clone());
                        s.last_error = Some(msg);
                    });
                }
            },
            Err(e) => {
                self.shared.publish(|s| {
                    s.bind_error = Some(e.clone());
                    s.last_error = Some(e);
                });
            }
        }
    }

    fn log_config_summary(&self) {
        let c = &self.config;
        log_info!(
            "[config] применены настройки ({}): bind={} rate={}Hz | LT: on={} max={} min={} gamma={:.2} attack={:.2} release={:.2} slew={:.1} abs_pulse={:.1}Hz | RT: slip={} max={} min={} gamma={:.2} attack={:.2} release={:.2} slew={:.1} rpm={} rpm_max={} shift={}({}/{}) | top_speed: on={} {:.0}..{:.0}km/h gain={} target={} boost={} | L/R: max={} min={} gamma={:.2} attack={:.2} release={:.2} rumble={}({:.2}) impact={}({:.2}) drift={} drift_balance={:.2} | crash: on={} a_thr={:.1} a_full={:.1} grip_max={} side={:.2} | log_file={}",
            self.config_log_source,
            c.bind_addr,
            c.send_rate_hz,
            c.lt_enabled,
            c.lt_max,
            c.lt_min_active,
            c.lt_gamma,
            c.lt_attack,
            c.lt_release,
            c.lt_slew_up,
            c.lt_abs_pulse_hz,
            c.rt_slip_enabled,
            c.rt_max,
            c.rt_min_active,
            c.rt_gamma,
            c.rt_attack,
            c.rt_release,
            c.rt_slew_up,
            c.rpm_enabled,
            c.rpm_rt_max,
            c.shift_pulse_enabled,
            c.shift_pulse_strength,
            c.shift_pulse_ms,
            c.top_speed_enabled,
            c.top_speed_start_kmh,
            c.top_speed_full_kmh,
            c.top_speed_gain,
            c.top_speed_target,
            c.top_speed_limiter_boost,
            c.grip_max,
            c.grip_min_active,
            c.grip_gamma,
            c.grip_attack,
            c.grip_release,
            c.rumble_enabled,
            c.grip_rumble_gain,
            c.impact_enabled,
            c.grip_impact_gain,
            c.drift_enabled,
            c.drift_side_balance,
            c.crash_enabled,
            c.crash_accel_threshold,
            c.crash_accel_full,
            c.crash_grip_max,
            c.crash_side_balance,
            c.log_file
        );
    }

    fn start_test_motor(&mut self, motor: MotorTest, now: Instant) {
        if motor == MotorTest::Stop {
            self.stop_motors(now);
            return;
        }
        self.stop_hold_until = None;
        let levels = motor.levels();
        self.test_override = Some(TestOverride {
            levels,
            until: now + Duration::from_millis(TEST_MOTOR_DURATION_MS),
        });
        log_info!(
            "[test] Тест мотора {:?}: {:?} на {} мс",
            motor,
            levels,
            TEST_MOTOR_DURATION_MS
        );
        // Send immediately so the button feels instant; the 30 Hz tick keeps it alive.
        let keepalive = Duration::from_millis(self.config.keepalive_ms);
        let _ = maybe_send(
            &mut self.hid,
            levels,
            &mut self.last_sent,
            &mut self.last_send_at,
            now,
            keepalive,
            self.config.hid_min_delta,
        );
        self.output = levels;
    }

    fn stop_motors(&mut self, now: Instant) {
        self.test_override = None;
        self.stop_hold_until = Some(now + Duration::from_millis(STOP_HOLD_MS));
        self.engine.reset();
        self.output = [0, 0, 0, 0];
        if self.hid.link.is_connected() {
            match self.hid.send([0, 0, 0, 0], now) {
                Ok(n) => {
                    self.last_sent = Some([0, 0, 0, 0]);
                    self.last_send_at = Some(now);
                    log_info!("[test] Стоп (0): отправлено 0,0,0,0 ({n} байт)");
                }
                Err(_) => {
                    self.last_sent = None;
                    self.last_send_at = None;
                }
            }
        } else {
            log_info!("[test] Стоп (0): HID не подключён, каналы сброшены в 0");
        }
        self.shared.publish(|s| {
            s.levels = [0, 0, 0, 0];
            s.test_active = false;
        });
    }

    fn start_mock(&mut self) {
        if self.mock_active {
            log_info!("[mock] Встроенный тест FH6 уже запущен.");
            return;
        }
        if self.socket.is_none() {
            // Try to bind one more time (e.g. port became free).
            self.retry_bind_if_needed();
        }
        let Some(addr) = self.bound_addr else {
            log_error!(
                "[mock] Не удалось запустить встроенный тест FH6: UDP-порт {} не занят ({})",
                self.config.bind_addr,
                self.shared
                    .snapshot
                    .lock()
                    .ok()
                    .and_then(|s| s.bind_error.clone())
                    .unwrap_or_else(|| "нет сокета".to_string())
            );
            return;
        };
        if self.mock_join.is_some() {
            if let Some(handle) = self.mock_join.take() {
                let _ = handle.join();
            }
        }
        let target = loopback_target(addr);
        let stop = self.mock_stop.clone();
        stop.store(false, Ordering::SeqCst);
        let handle = thread::Builder::new()
            .name("vader5-mock-fh6".to_string())
            .spawn(move || run_mock_sender(target, stop));
        match handle {
            Ok(handle) => {
                self.mock_join = Some(handle);
                self.mock_active = true;
                log_info!(
                    "[mock] Запущен встроенный тест FH6: {} мс, {:.1} с, пакеты на {target}. Шкалы моторов должны ожить без запуска игры.",
                    scenario_duration_ms(),
                    scenario_duration_ms() as f64 / 1000.0
                );
            }
            Err(e) => log_error!("[mock] Не удалось создать поток симулятора: {e}"),
        }
    }

    fn stop_mock(&mut self, reason: &str) {
        self.mock_stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.mock_join.take() {
            let _ = handle.join();
            log_info!("[mock] Встроенный тест FH6 остановлен ({reason}).");
        }
        self.mock_active = false;
    }

    /// Drains UDP packets. Returns true when something visible changed.
    fn drain_udp(&mut self, now: Instant) -> bool {
        let Some(socket) = self.socket.as_ref() else {
            return false;
        };
        let mut dirty = false;
        loop {
            match socket.recv_from(&mut self.buf) {
                Ok((n, _peer)) => {
                    dirty = true;
                    self.total_packets += 1;
                    self.window_packets += 1;

                    if n != PACKET_LEN {
                        self.total_bad += 1;
                        if self
                            .last_bad_log
                            .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1))
                        {
                            log_warn!(
                                "[udp] пакет длиной {n} байт (ожидается {PACKET_LEN}) — пропущен; проверьте Data Out и версию игры"
                            );
                            self.last_bad_log = Some(now);
                        }
                        continue;
                    }

                    match parse_fh6_packet(&self.buf[..n]) {
                        Ok(t) => {
                            let was_racing = self.race_active;
                            self.last_packet_at = Some(now);
                            let is_racing = t.is_race_on;
                            let crash_a = self.peaks.observe(&t);
                            self.live.observe(&t, crash_a);
                            // Feed every valid UDP frame into the crash detector; tick() consumes
                            // the strongest pending crash candidate even if the spike lasted 1 frame.
                            self.engine.observe_packet(&t);
                            self.latest = Some(t);

                            if !is_racing {
                                // IsRaceOn == 0: stop NOW, do not wait for the send tick.
                                self.engine.reset();
                                self.peaks.reset_history();
                                self.live.reset();
                                self.output = [0, 0, 0, 0];
                                if let Some(res) = maybe_send(
                                    &mut self.hid,
                                    self.output,
                                    &mut self.last_sent,
                                    &mut self.last_send_at,
                                    now,
                                    Duration::from_millis(self.config.keepalive_ms),
                                    self.config.hid_min_delta,
                                ) {
                                    if let Ok(n) = res {
                                        if was_racing {
                                            log_info!(
                                                "[race] IsRaceOn=0 — вибрация сброшена (0,0,0,0, {n} байт)"
                                            );
                                        }
                                    }
                                }
                                self.race_active = false;
                            }
                        }
                        Err(e) => {
                            self.total_bad += 1;
                            if self
                                .last_bad_log
                                .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1))
                            {
                                log_warn!("[udp] ошибка разбора пакета: {e}");
                                self.last_bad_log = Some(now);
                            }
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    if self
                        .last_rx_error_log
                        .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(1))
                    {
                        log_warn!("[udp] временная ошибка приёма: {e}");
                        self.last_rx_error_log = Some(now);
                    }
                    break;
                }
            }
        }
        dirty
    }

    fn run_tick(&mut self, tick_now: Instant) {
        self.next_tick += self.tick_len;
        if self.next_tick <= tick_now {
            // Fell behind: skip missed ticks instead of bursting HID reports.
            self.next_tick = tick_now + self.tick_len;
        }

        // Expire a one-click motor test.
        let mut test_just_ended = false;
        if let Some(ov) = &self.test_override {
            if tick_now >= ov.until {
                self.test_override = None;
                test_just_ended = true;
            }
        }
        // Expire the "Stop (0)" hold window.
        if self.stop_hold_until.is_some_and(|until| tick_now >= until) {
            self.stop_hold_until = None;
        }
        let stop_holding = self.stop_hold_until.is_some();

        let watchdog = Duration::from_millis(self.config.watchdog_ms);
        let keepalive = if self.test_override.is_some() {
            // Keep a one-click motor test alive reliably even if reports can be lost;
            // the test is still short, so ~6 reports/s is negligible HID load.
            Duration::from_millis(150)
        } else {
            Duration::from_millis(self.config.keepalive_ms)
        };
        let fresh_race = self
            .last_packet_at
            .filter(|at| tick_now.duration_since(*at) <= watchdog)
            .and_then(|_| self.latest.as_ref())
            .filter(|t| t.is_race_on);

        let engine_output;
        if stop_holding {
            // "Stop (0)" keeps all motors at zero for STOP_HOLD_MS even in a race.
            self.engine.reset();
            engine_output = [0, 0, 0, 0];
        } else if let Some(t) = fresh_race {
            engine_output = self.engine.tick(t);
            if !self.race_active {
                log_info!("[race] IsRaceOn=1 — телеметрия пошла, каналы активны");
                self.race_active = true;
            }
        } else {
            let was_active = self.race_active;
            self.engine.reset();
            self.peaks.reset_history();
            self.live.reset();
            engine_output = [0, 0, 0, 0];
            if was_active {
                let reason = if self.last_packet_at.is_none() {
                    "нет телеметрии"
                } else {
                    "watchdog истёк"
                };
                log_info!("[safety] {reason} — отправляю 0,0,0,0");
            }
            self.race_active = false;
        }
        if test_just_ended {
            log_info!("[test] Тест мотора завершён, возвращаю обычный режим.");
        }

        let effective = match &self.test_override {
            Some(ov) => ov.levels,
            None => engine_output,
        };
        self.output = effective;
        for (peak, &level) in self.peak_out.iter_mut().zip(&self.output) {
            *peak = (*peak).max(level);
        }

        // Hysteresis: send on >=hid_min_delta changes, immediate 0 <-> >0
        // transitions, and keepalive ONLY while at least one motor is active.
        let _ = maybe_send(
            &mut self.hid,
            self.output,
            &mut self.last_sent,
            &mut self.last_send_at,
            tick_now,
            keepalive,
            self.config.hid_min_delta,
        );
    }

    fn emit_status(&mut self, status_now: Instant) {
        let elapsed = status_now
            .duration_since(self.window_start)
            .as_secs_f64()
            .max(0.001);
        let pps = self.window_packets as f64 / elapsed;
        self.window_packets = 0;
        self.window_start = status_now;
        self.last_status = status_now;

        let age_text = self
            .last_packet_at
            .map(|at| {
                format!(
                    "{:.0}ms",
                    status_now.duration_since(at).as_secs_f64() * 1000.0
                )
            })
            .unwrap_or_else(|| "-".to_string());
        let racing_now = self.last_packet_at.map_or(false, |at| {
            status_now.duration_since(at) <= Duration::from_millis(self.config.watchdog_ms)
        }) && self.latest.as_ref().map_or(false, |t| t.is_race_on);
        let peak = self.peaks.take();
        let peak_out = self.peak_out;
        self.peak_out = [0; 4];
        let speed_kmh = crate::metrics::current_speed_kmh(self.latest.as_ref(), racing_now);
        let gear = crate::metrics::current_gear(self.latest.as_ref(), racing_now);
        let (hid_tx, hid_err, max_write_ms) = self.hid.take_stats();
        let hid_status = if self.hid.link.is_connected() {
            "ok"
        } else {
            "wait"
        };

        // Idle telemetry would otherwise print the same zero line every second:
        // log it rarely (once on entering idle, then every 15 s). Live metrics stay
        // visible in the GUI cards above.
        let is_idle = !racing_now && pps < 0.5;
        let should_log = if is_idle {
            !self.last_status_logged_idle
                || status_now.duration_since(self.last_status_log_at) >= Duration::from_secs(15)
        } else {
            true
        };
        if should_log {
            self.last_status_log_at = status_now;
            self.last_status_logged_idle = is_idle;
            if is_idle {
                log_info!(
                    "[status] udp=0/s br={} age={} OFF | idle | hid {} tx{} err{} max{:.1}ms | {}Hz",
                    self.total_bad,
                    age_text,
                    hid_status,
                    hid_tx,
                    hid_err,
                    max_write_ms,
                    self.config.send_rate_hz
                );
            } else {
                let _ = peak.max_crash_a;
                log_info!(
                    "[status] udp={:.0}/s br={} {} {} | L/R/LT/RT {}/{}/{}/{} (pk {}/{}/{}/{}) | slip {:.2}/{:.2} rum {:.3} imp {:.4} | {:.1}km/h rpm {:.3} g{} | hid {} tx{} err{} {:.1}ms",
                    pps,
                    self.total_bad,
                    age_text,
                    if racing_now { "ON" } else { "OFF" },
                    self.output[CH_LEFT_GRIP],
                    self.output[CH_RIGHT_GRIP],
                    self.output[CH_LEFT_TRIGGER],
                    self.output[CH_RIGHT_TRIGGER],
                    peak_out[CH_LEFT_GRIP],
                    peak_out[CH_RIGHT_GRIP],
                    peak_out[CH_LEFT_TRIGGER],
                    peak_out[CH_RIGHT_TRIGGER],
                    peak.max_slip_f,
                    peak.max_slip_r,
                    peak.max_rumble,
                    peak.max_impact_m,
                    speed_kmh,
                    peak.max_rpm_r,
                    gear,
                    hid_status,
                    hid_tx,
                    hid_err,
                    max_write_ms
                );
            }
        }

        let total_packets = self.total_packets;
        let total_bad = self.total_bad;
        let state = self.game_state_at(status_now);
        let pps_snapshot = pps;
        self.shared.publish(|s| {
            s.packets_per_s = pps_snapshot;
            s.packets_total = total_packets;
            s.packets_bad = total_bad;
            s.hid_tx_per_s = hid_tx;
            s.hid_err_per_s = hid_err;
            s.hid_max_write_ms = max_write_ms;
            s.hid_last_write_ms = max_write_ms;
            s.game_state = state;
        });
    }

    fn game_state_at(&self, now: Instant) -> GameState {
        let fresh = self
            .last_packet_at
            .filter(|at| now.duration_since(*at) <= Duration::from_millis(self.config.watchdog_ms));
        match (fresh, self.latest.as_ref()) {
            (None, _) => GameState::Waiting,
            (Some(_), Some(t)) if t.is_race_on => GameState::InRace,
            (Some(_), Some(_)) => GameState::InMenu,
            _ => GameState::Waiting,
        }
    }

    fn publish_snapshot(&self, now: Instant) {
        let state = self.game_state_at(now);
        let age_ms = self
            .last_packet_at
            .map(|at| now.duration_since(at).as_secs_f64() * 1000.0);
        let hid_connected = self.hid.link.is_connected();
        let hid_interface = self
            .hid
            .link
            .open_info()
            .map(|i| {
                format!(
                    "if={} · usage_page=0x{:04X}",
                    i.interface_number, i.usage_page
                )
            })
            .unwrap_or_else(|| "—".to_string());
        let (speed_kmh, gear, rpm_ratio, live) = if state == GameState::InRace {
            let speed = self
                .latest
                .as_ref()
                .map(|t| t.speed_kmh().min(9999.0))
                .unwrap_or(0.0);
            let gear = self.latest.as_ref().map_or(0, |t| t.gear);
            let rpm = self.latest.as_ref().map_or(0.0, |t| t.rpm_ratio());
            (speed, gear, rpm, self.live)
        } else {
            (0.0, 0, 0.0, LiveMetrics::default())
        };
        let levels = self.output;
        let mock_active = self.mock_active;
        let test_active = self.test_override.is_some();
        let bound_addr = self.bound_addr.map(|a| a.to_string());
        self.shared.publish(|s| {
            s.hid_connected = hid_connected;
            s.hid_interface = hid_interface;
            s.game_state = state;
            s.packet_age_ms = age_ms;
            s.speed_kmh = speed_kmh;
            s.gear = gear;
            s.rpm_ratio = rpm_ratio;
            s.levels = levels;
            s.slip_f = live.slip_f;
            s.slip_r = live.slip_r;
            s.rumble = live.rumble;
            s.impact_m = live.impact_m;
            s.crash_accel = live.crash_accel;
            s.mock_active = mock_active;
            s.test_active = test_active;
            s.bound_addr = bound_addr;
        });
    }

    fn shutdown(mut self) {
        self.stop_mock("выход");
        self.engine.reset();
        self.output = [0; 4];
        match self.hid.shutdown() {
            Some(Ok(n)) => {
                log_info!("[exit] Аварийный стоп 0,0,0,0 отправлен ({n} байт). Выход.")
            }
            Some(Err(e)) => log_error!(
                "[exit] Не удалось записать 0,0,0,0 при выходе: {e}. Устройство закрывается; при отключении питания моторы остановятся."
            ),
            None => log_info!("[exit] HID не был подключён; аварийный стоп не требуется."),
        }
        match config::save_on_exit(&self.config_path, &self.config) {
            Ok(true) => log_info!(
                "[exit] config.json сохранён: {}",
                self.config_path.display()
            ),
            Ok(false) => log_warn!(
                "[exit] {} не читается (ошибка в JSON?), файл не перезаписан",
                self.config_path.display()
            ),
            Err(e) => log_error!("[exit] Не удалось сохранить config.json: {e}"),
        }
        self.shared.publish(|s| {
            s.levels = [0; 4];
            s.hid_connected = false;
            s.test_active = false;
            s.mock_active = false;
            s.game_state = GameState::Waiting;
        });
    }
}

/// Sends the mock scenario to the worker's UDP socket at 60 Hz. Runs on its own
/// thread so the GUI stays responsive; stops early when `stop` is set.
fn run_mock_sender(target: SocketAddr, stop: Arc<AtomicBool>) {
    let bind = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let sender = match UdpSocket::bind(bind) {
        Ok(socket) => socket,
        Err(e) => {
            log_error!("[mock] Не удалось создать UDP-сокет {bind}: {e}");
            return;
        }
    };
    let frame_dur = Duration::from_micros((1_000_000.0 / MOCK_UDP_HZ).round() as u64);
    let mut next_frame = Instant::now();
    let mut frame_index = 0u64;
    let mut script_base = 0.0f32;

    for &(phase, duration_ms) in MOCK_PHASES.iter() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        log_info!(
            "[mock] Фаза {:?}: {} ({} мс)",
            phase,
            phase.label(),
            duration_ms
        );
        let frames = frames_for_ms(duration_ms);
        for f in 0..frames {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let now = Instant::now();
            if next_frame > now {
                thread::sleep(next_frame - now);
            }
            next_frame += frame_dur;
            let after = Instant::now();
            if next_frame < after {
                next_frame = after;
            }
            let t = f as f32 / MOCK_UDP_HZ as f32;
            let u = f as f32 / frames.saturating_sub(1).max(1) as f32;
            let telemetry = mock_frame(phase, u, t, frame_index);
            frame_index += 1;
            let packet = telemetry.encode_fh6();
            if let Err(e) = sender.send_to(&packet, target) {
                log_warn!("[mock] send_to {target}: {e}");
                thread::sleep(Duration::from_millis(20));
            }
        }
        script_base += duration_ms as f32 / 1000.0;
    }
    log_info!(
        "[mock] Сценарий отправлен полностью (T+{:.1} с).",
        script_base
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motor_test_levels_select_exact_channels() {
        assert_eq!(MotorTest::All.levels(), [255, 255, 255, 255]);
        assert_eq!(MotorTest::LeftGrip.levels(), [255, 0, 0, 0]);
        assert_eq!(MotorTest::RightGrip.levels(), [0, 255, 0, 0]);
        assert_eq!(MotorTest::LeftTrigger.levels(), [0, 0, 255, 0]);
        assert_eq!(MotorTest::RightTrigger.levels(), [0, 0, 0, 255]);
        assert_eq!(MotorTest::Stop.levels(), [0, 0, 0, 0]);
    }

    #[test]
    fn runtime_relevant_ignores_only_gui_preferences() {
        let base = Config::default();
        let mut ui_only = base.clone();
        ui_only.ui_theme = "light".into();
        ui_only.ui_font = "jetbrains_mono".into();
        ui_only.ui_lang = "en".into();
        ui_only.ui_scale_percent = 125;
        ui_only.ui_animations = false;
        assert_eq!(runtime_relevant(&base), runtime_relevant(&ui_only));
        assert_ne!(base, ui_only);

        let mut tuning = base.clone();
        tuning.lt_attack = 0.85;
        assert_ne!(runtime_relevant(&base), runtime_relevant(&tuning));

        let mut transport = base.clone();
        transport.send_rate_hz = 45;
        assert_ne!(runtime_relevant(&base), runtime_relevant(&transport));
    }

    #[test]
    fn game_state_labels_are_russian() {
        assert_eq!(GameState::Waiting.label_ru(), "Ожидание FH6");
        assert_eq!(GameState::InRace.label_ru(), "В заезде");
        assert_eq!(GameState::InMenu.label_ru(), "В меню");
    }

    #[test]
    fn default_snapshot_is_idle_and_zeroed() {
        let s = RuntimeSnapshot::default();
        assert_eq!(s.levels, [0; 4]);
        assert_eq!(s.game_state, GameState::Waiting);
        assert!(!s.hid_connected);
        assert!(!s.mock_active);
        assert!(!s.test_active);
        assert_eq!(s.packet_age_ms, None);
    }
}
