
# Vader5Pro Haptic Manager for FH6

**Beta 0.2 (v0.2.0-beta)** | MIT License | Windows 10/11 (64-bit) | [Releases](https://github.com/anquopen/vader5pro-fh6-haptics/releases) | [Changelog](CHANGELOG.md)

A lightweight desktop utility that converts Forza Horizon 6 "Data Out" UDP telemetry into independent 4-channel haptic feedback on the Flydigi Vader 5 Pro controller: left/right grips, left trigger (ABS and braking), and right trigger (wheelspin, redline, upshift kick, top speed limiter).

Written in Rust with eframe/egui. Single portable executable with zero network calls at runtime and no external dependencies.

## Screenshots / Скриншоты

![Main tab / Основная вкладка](docs/screenshots/screen1.png)

![Debug Log / Дебаг-лог](docs/screenshots/screen2.png)

![Settings / Настройки](docs/screenshots/screen3.png)

---

## English

### Why this tool?

Stock Forza vibration mixes every effect into a single crude rumble stream: the whole gamepad buzzes simultaneously, thresholds cannot be customized, and triggers do not provide clear feedback for wheel lock or slip. This manager taps directly into the game's official Data Out UDP feed and sends native 4-motor HID packets to the Vader 5 Pro:

- No kernel drivers, no DLL injection, no memory hooks. The app does not access game processes, files, or memory — it only listens on the official local UDP Data Out stream and writes standard HID output reports to the gamepad.
- Independent channels for L, R, LT, and RT. Each motor has its own ceiling, curve, activation threshold, and smoothing filters. You can soften ABS on LT without making RT or the grips mushy.
- Informative physical telemetry: ABS pulses on LT, tyre slip on RT, rev-limiter alerts, upshift kicks, top-speed pushback, road texture and kerb rumble, suspension impacts, left/right drift balance, and distinct collision shocks.
- Clean default baseline: filters out engine idling noise and asphalt flutter, keeps RT attack instant with a shaped/pulsing redline and upshift kick, gives LT a readable 7.5 Hz ABS pulse, and makes road rumble clearly noticeable.
- Safety safeguards: instant motor cutoff when paused or in menus (`IsRaceOn = 0`), telemetry watchdog, keepalive only when motors run, dedicated HID writer thread, and guaranteed zeroing on exit.
- Fully offline: embedded Google Sans and JetBrains Mono fonts, zero web requests at runtime.

### Requirements

- Flydigi Vader 5 Pro gamepad on firmware 7.1.5.4 (other versions might work, but tuning was done against 7.1.5.4).
- Connection: USB cable or 2.4 GHz wireless dongle (Bluetooth mode does not expose this vendor HID interface).
- Mode switch: Xbox / XInput mode.
- Flydigi Space Station setting: "Allow third-party apps to take over" must be set to ON.
- Windows 10 or 11 (64-bit). No installer, admin rights, or extra runtimes required.
- Forza Horizon 6 on PC with Data Out enabled.

### Quick Start

1. Download `Vader5Pro-Haptic-Manager-FH6-v0.2.0-beta-win64.zip` from the [Releases](https://github.com/anquopen/vader5pro-fh6-haptics/releases) tab and extract it.
2. Connect the controller via USB or 2.4G dongle, ensure XInput mode is active, and enable third-party takeover in Flydigi Space Station.
3. Launch `vader5-fh6-haptics.exe`. If `config.json` is missing, it will be generated with default values.
4. Configure FH6 and Steam as described below. Use the "FH6 Simulator" button in the Debug Log tab to test motors without launching the game.

### Forza Horizon 6 Setup

1. Open **Settings -> HUD and Gameplay -> Data Out**.
2. Configure:
   - **Data Out** = On
   - **Data Out IP Address** = `127.0.0.1`
   - **Data Out IP Port** = `20440` (default in `config.json`)
   - **Data Out Packet Format** = Dash (324 bytes), 60 Hz if available
   - **Vibration Scale** = 0 (essential: prevents the game from sending duplicate stock rumble over our custom stream)
3. Do not use ports 5200-5300: Forza Horizon 6 binds outbound sockets in this range, so the utility explicitly rejects them.

### Steam Setup (Important)

- In **Steam -> Library -> right-click Forza Horizon 6 -> Properties -> Controller**:
  - Keep **Steam Input enabled**.
  - Disable **Rumble / Vibration** specifically for FH6 in its Steam controller properties.
  - Notice: Completely disabling Steam Input will cause the game to lose controller input when third-party takeover is enabled on the gamepad.
- Global setting (if needed): Steam -> Settings -> Controller -> disable global rumble.

### UI Overview

The interface contains three tabs:

- **Main / Основа**
  - Status bar: controller status (`Interface #1 · 0.0 ms`), telemetry state (`In race / In menu / Waiting for FH6`), current speed, gear, and RPM ratio.
  - Motors Now: 4 live animated bars (L, R, LT, RT in % and 0..255), motor test buttons (`Test all`, `L`, `R`, `LT`, `RT`, `Stop (0)`), and preset buttons.
  - Ten collapsible configuration cards: power limits and response curves; independent LT/RT/Grip smoothing; braking and ABS; wheelspin; RPM redline and shift kick; top speed wall; road and kerbs; suspension bumps; drift balance; collisions and crashes. Clicking any numerical badge lets you enter a value manually.
- **Debug Log / Дебаг-лог**
  - Realtime telemetry metrics (packet rate, packet age, tyre slip, rumble value, suspension travel, crash G-forces, speed, RPM, gear, HID packet rate, write latency).
  - Monospace log with a 2000-line buffer. Idle status lines are throttled (logged once on idle entry and every 15 seconds afterwards). Config change logging is grouped with a 250 ms debounce, while slider edits apply immediately. Includes filters, clipboard export, and the built-in "FH6 Simulator".
- **Settings / Настройки**
  - About (collapsible): app name, version, author, license, embedded font notices, clickable GitHub repository link.
  - Theme: Dark / Light monochrome, font picker (`Google Sans` + `JetBrains Mono` for logs, full `JetBrains Mono`, or system `Segoe UI` + `Consolas`), UI scaling (85% to 130%), smooth animations toggle.
  - Telemetry & Gamepad: port validation, watchdog timer, VID/PID, send rate (15-60 Hz), hysteresis threshold, keepalive interval.
  - Config management: save/reload, program directory shortcut, reset to defaults.

Use the **RU | EN** toggle in the top-right corner to switch languages instantly.

### Presets

| Preset | Details |
|---|---|
| **Default / Основной** | Balanced baseline: early ABS-capable LT with a readable 7.5 Hz pulse (`lt_slip_full=4.0`, `lt_abs_pulse_hz=7.5`, `lt_abs_pulse_depth=0.35`, `lt_release=0.8`), stronger RT with shaped/pulsing redline and upshift kick (`rt_max=140`, `rt_min_active=16`, `rt_gamma=1.6`, `rt_release=0.8`, `rt_slip_full=18.0`, `rpm_start_ratio=0.92`, `rpm_full_ratio=0.97`, `rpm_rt_max=75`, `rpm_pulse_hz=7.5`, `shift_pulse_strength=140`, `shift_pulse_ms=65`), audible road rumble (`grip_rumble_gain=0.5`) and smooth grip response (`grip_attack=0.36`, `grip_release=0.18`). |
| **Dry Track / Сухой спорт** | Raw track response without software smoothing (`attack/release=1.0`, `slew=255`, ABS pulse off), crisp rev-limiter pulse at 6.5 Hz, higher caps (`lt_max=110`, `rt_max=90`), sharper wheelspin (`rt_slip_full=6.0`) and firmer impacts. |
| **Drift & Gravel / Дрифт и гравий** | Long slides and loose surfaces: strong side-to-side split (`drift_side_balance=0.90`), wide slip range (`grip_slip_full=35`, `rt_slip_full=30`, `rt_max=120`), raised grip ceiling (`grip_max=225`) and firmer shift kick. |
| **Smooth Comfort / Мягкий комфорт** | Relaxed cruising profile: lower output caps (`lt_max=65`, `rt_max=55`, `grip_max=140`), redline and shift kick disabled, soft LT envelope (`lt_attack=0.5`, `lt_release=0.22`, `lt_slew_up=28`), softer impacts (`crash_grip_max=170`) and moderate road rumble (`grip_rumble_gain=0.4`). |
| **Reset / Сбросить** | Reverts all tuning options back to **Default** without wiping network or UI preferences. |
| **Undo / Отменить** | Restores the tuning from before the last preset or reset. The previous config is also backed up to `config.json.bak` next to `config.json`. |

### Pulse shaping (ABS on LT and redline on RT)

Both pulses (`lt_abs_pulse_hz` and `rpm_pulse_hz`) share the same waveform controls:

- `*_pulse_shape`: `"sine"` (Smooth) or `"square"` (Punch).
- `*_pulse_depth` (0.0–1.0): `0.0` gives steady vibration, `0.35` is the default soft modulation (65%..100%), `1.0` drops fully to 0% between hits.
- `*_pulse_duty` (0.10–0.90, square only): share of each period when the motor is on. At 30 Hz the clearest knock is around 3–7.5 Hz (for example 7.5 Hz with duty 0.50 gives `[on, on, off, off]`); for the sharpest punch use release `0.8–1.0`.

`shift_pulse_strength` (0–255) is applied as an overlay after the normal RT mix and smoothing, so it is **not capped by `rt_max`**: you can keep `rt_max=80` and still get a 220 upshift kick without polluting the smoothed RT level.

### CLI Utility

`vader5-fh6-cli.exe` is the console companion for testing and automation:

```powershell
# Headless mode (listens to UDP, writes to HID, hot-reloads config.json)
.\vader5-fh6-cli.exe

# Sequential motor test: L -> R -> LT -> RT
.\vader5-fh6-cli.exe --test

# Stream incoming telemetry values to stdout
.\vader5-fh6-cli.exe --dump-udp

# Run built-in self-test without launching the game
.\vader5-fh6-cli.exe --mock-fh6

.\vader5-fh6-cli.exe --help
```

### Configuration Details

`config.json` is stored alongside the executable.
- Backward compatibility: deprecated keys are ignored, missing keys receive defaults, legacy `trigger_*` settings map to split `lt_*` / `rt_*` fields.
- Values are clamped to safe ranges on startup.
- Telemetry logs are written to `vader5-fh6.log` when `log_file = true` (auto-rotated at 5 MB).
- UI settings (`ui_theme`, `ui_font`, `ui_lang`, `ui_scale_percent`, `ui_animations`) are saved in the same JSON.
- `config.json` is written atomically; on exit, a file that exists but cannot be parsed is left untouched so hand-edit mistakes are not overwritten.
- Preset/reset changes keep the previous tuning in `config.json.bak`; external file edits are picked up live by the GUI.

### HID Protocol Notes

The utility writes a single 33-byte report to the vendor collection (`usage_page = 0xFFA0`):

```
[0]     report_id (0x00)
[1..4]  5A A5 12 06
[5..8]  L grip, R grip, LT, RT
[9]     checksum (0x00 or sum(buf[3..9]) & 0xFF)
[10..32] zero padding
```

Only command `0x12` (vibration) is used. No firmware modifications or profile writes are performed.

### Building from Source

Prerequisites: Rust toolchain (Cargo) on Windows (MSVC or GNU).

```powershell
cargo fmt --check
cargo test
cargo build --release
```

Binaries are produced in `target\release\`:
- `vader5-fh6-haptics.exe` - GUI executable
- `vader5-fh6-cli.exe` - CLI companion

### Troubleshooting

- **Controller not detected:** Verify the controller is wired or connected via 2.4G dongle, switched to Xbox/XInput, and third-party takeover is turned on in Space Station. Click "Reconnect controller" in Settings.
- **Waiting for FH6 / No packets:** Check Data Out is enabled in game, IP is `127.0.0.1`, port matches `config.json` (default `20440`), and firewall is not blocking loopback UDP.
- **Windows SmartScreen prompt:** Release binaries are not signed with an expensive certificate. Click **More info -> Run anyway**, or compile from source.
- **Steering glitch (LB steers left, etc.):** Do not disable Steam Input. Only disable rumble inside Steam controller settings. If the game mixes up inputs, refocus the game window or reconnect the controller.

### Credits & Acknowledgments

- **Author & Maintainer:** [@anquopen](https://github.com/anquopen)
- **Protocol Reference:** [libsdl-org/SDL](https://github.com/libsdl-org/SDL) (`SDL_hidapi_flydigi.c`, zlib license) for the vendor HID haptic packet structure.
- **Telemetry Reference:** [ForzaTuningAdvisor](https://github.com/Tautellini/ForzaTuningAdvisor) for FH6 Data Out packet offsets.
- **Typography:** [Google Sans](https://github.com/googlefonts/googlesans) and [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) licensed under SIL OFL 1.1.
- Complete license details: [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

### Disclaimer

This is an independent community project not affiliated with Flydigi, Valve, Microsoft, or Playground Games. All product names, logos, and brands are property of their respective owners. Provided "as is" under the MIT License.

---

## Русский

### Зачем нужна эта программа?

Штатная вибрация Forza через XInput смешивает все эффекты в один общий гул: геймпад просто вибрирует целиком, настроить пороги нельзя, а курки слабо передают блокировку колес или пробуксовку. Этот менеджер подключается напрямую к официальному потоку телеметрии Data Out по UDP и отправляет прямые 4-канальные HID-команды на моторы Vader 5 Pro:

- Без драйверов ядра и DLL-инъекций. Программа не вмешивается в процессы, файлы или память игры — она только слушает официальный локальный UDP-поток Data Out и отправляет стандартные HID-пакеты в контроллер.
- Раздельные каналы для левой и правой рукояток, LT и RT. У каждого мотора свои потолки силы, кривые отклика, пороги срабатывания и фильтры сглаживания. Можно сделать мягкий ABS на LT, не замыливая при этом RT и рукоятки.
- Информативная физическая отдача: импульсы ABS на торможении (LT), пробуксовка на разгоне (RT), предупреждение об отсечке, толчок при переключении передачи, отдача упора в максимальную скорость, текстура асфальта и поребриков, удары подвески, раздельный снос шин при дрифте по бортам и плотные удары при столкновениях.
- Профиль по умолчанию: отсекает фоновый гул на холостом ходу и мелкую рябь асфальта, держит мгновенный вход RT с настраиваемой пульсацией отсечки и толчком переключения, даёт читаемый ABS-пульс на LT (7.5 Гц) и делает вибрацию покрытия заметной.
- Встроенные механизмы защиты: мгновенное отключение вибрации при паузе или в меню (`IsRaceOn = 0`), сторожевой таймер телеметрии, отправка keepalive только при активных моторах, выделенный поток записи в HID и гарантированный сброс моторов в ноль при закрытии.
- Полная автономность: шрифты Google Sans и JetBrains Mono вшиты в exe-файл, программа не делает никаких сетевых запросов в интернет.

### Системные требования

- Геймпад Flydigi Vader 5 Pro с прошивкой 7.1.5.4 (другие версии могут работать, но калибровка проводилась на 7.1.5.4).
- Подключение: USB-кабель или комплектный 2.4G-донгл (режим Bluetooth не поддерживает этот вендорный HID-интерфейс).
- Режим контроллера: Xbox / XInput.
- В приложении Flydigi Space Station: переключатель "Allow third-party apps to take over" (Перехват управления) должен быть включен (ON).
- Windows 10 или 11 (64-бит). Установка, права администратора и сторонние библиотеки не требуются.
- Установленная Forza Horizon 6 на ПК с включенной телеметрией Data Out.

### Быстрый старт

1. Скачайте архив `Vader5Pro-Haptic-Manager-FH6-v0.2.0-beta-win64.zip` со вкладки [Releases](https://github.com/anquopen/vader5pro-fh6-haptics/releases) и распакуйте в любую папку.
2. Подключите геймпад по USB или через 2.4G-донгл, проверьте режим XInput и включите перехват управления в Space Station.
3. Запустите `vader5-fh6-haptics.exe`. Если файла `config.json` рядом нет, он создастся автоматически со стандартными настройками.
4. Настройте игру и Steam по инструкции ниже. Работу моторов можно проверить кнопкой "Симулятор FH6" во вкладке Дебаг-лог без запуска игры.

### Настройка Forza Horizon 6

1. Откройте **Настройки -> HUD и геймплей -> Телеметрия (Data Out)**.
2. Выставите значения:
   - **Data Out** = Вкл (On)
   - **Data Out IP Address** = `127.0.0.1`
   - **Data Out IP Port** = `20440` (порт по умолчанию в `config.json`)
   - **Формат пакетов** = Dash (324 байта), 60 Гц (если есть выбор)
   - **Vibration Scale (Уровень вибрации)** = 0 (важно: это отключает штатную вибрацию игры, чтобы она не накладывалась поверх нашей)
3. Не используйте порты из диапазона 5200-5300: Forza Horizon 6 занимает эти порты под свои сетевые задачи, программа намеренно отклоняет их ввод.

### Настройка Steam (Важно)

- В **Steam -> Библиотека -> ПКМ по Forza Horizon 6 -> Свойства -> Контроллер**:
  - **Систему ввода Steam (Steam Input) оставьте включенной**.
  - Отключите только **вибрацию / Rumble** в настройках контроллера для этой игры.
  - Внимание: если отключить Steam Input полностью, игра перестанет видеть геймпад Flydigi при включенном стороннем перехвате управления.
- Глобальное отключение (при необходимости): Steam -> Настройки -> Контроллер -> выключить вибрацию.

### Обзор интерфейса

Окно разделено на три вкладки:

- **Основа / Main**
  - Шапка статуса: состояние контроллера (`Интерфейс #1 · 0.0 мс`), статус игры (`В заезде / В меню / Ожидание FH6`), текущая скорость, передача и шкала оборотов.
  - Моторы сейчас: 4 анимированные полосы (L, R, LT, RT в % и 0..255), ряд кнопок проверки (`Тест всех`, `L`, `R`, `LT`, `RT`, `Стоп (0)`) и кнопки пресетов.
  - 10 раскрывающихся карточек: общая мощность и кривые; раздельное сглаживание LT/RT/рукояток; торможение и ABS; пробуксовка; красная зона и толчок передачи; упор в максимальную скорость; дорожное покрытие и поребрики; удары подвески; дрифт; столкновения и аварии. Клик по числу на слайдере открывает поле точного ввода.
- **Дебаг-лог / Debug Log**
  - Показатели телеметрии в реальном времени (частота UDP, возраст пакета, скольжение шин, уровень румбла, ход подвески, перегрузка удара, скорость, RPM, передача, статистика отправки HID).
  - Моноширинный лог с кольцевым буфером на 2000 строк. Статусы в простое не спамят экран (пишутся один раз при остановке и раз в 15 секунд далее). Запись изменений конфига в лог группируется с задержкой 250 мс, а сами слайдеры применяются сразу. Есть фильтры, экспорт в буфер и встроенный "Симулятор FH6".
- **Настройки / Settings**
  - О программе: название, версия, автор, лицензия, отметки о шрифтах, ссылка на репозиторий GitHub.
  - Оформление: темная и светлая монохромная темы, выбор шрифта (`Google Sans` + `JetBrains Mono` для логов, полный `JetBrains Mono`, системные `Segoe UI` + `Consolas`), масштаб интерфейса (85%-130%), анимации.
  - Телеметрия и контроллер: смена портов, таймер сброса, VID/PID, частота пакетов (15-60 Гц), порог гистерезиса, keepalive.
  - Файлы: запись лога в файл, сохранение и перезагрузка `config.json`, открытие рабочей папки, сброс к базовому пресету.

Кнопка **RU | EN** в правом верхнем углу переключает язык интерфейса на лету.

### Пресеты

| Пресет | Описание |
|---|---|
| **Основной / Default** | Сбалансированный базовый профиль: ранний ABS на LT с читаемой пульсацией 7.5 Гц (`lt_slip_full=4.0`, `lt_abs_pulse_hz=7.5`, `lt_abs_pulse_depth=0.35`, `lt_release=0.8`), усиленный RT с настраиваемой пульсацией отсечки и толчком переключения (`rt_max=140`, `rt_min_active=16`, `rt_gamma=1.6`, `rt_release=0.8`, `rt_slip_full=18.0`, `rpm_start_ratio=0.92`, `rpm_full_ratio=0.97`, `rpm_rt_max=75`, `rpm_pulse_hz=7.5`, `shift_pulse_strength=140`, `shift_pulse_ms=65`), заметная вибрация покрытия (`grip_rumble_gain=0.5`) и плавный отклик рукояток (`grip_attack=0.36`, `grip_release=0.18`). |
| **Сухой спорт / Dry Track** | Прямая передача сигнала без программного сглаживания (`attack/release=1.0`, `slew=255`, ABS-пульс выключен), пульсация отсечки на 6.5 Гц, повышенные потолки (`lt_max=110`, `rt_max=90`), резкая пробуксовка (`rt_slip_full=6.0`) и жёсткие удары. |
| **Дрифт и гравий / Drift & Gravel** | Длинные заносы и сыпучие покрытия: сильное разделение по бортам (`drift_side_balance=0.90`), широкий диапазон слипа (`grip_slip_full=35`, `rt_slip_full=30`, `rt_max=120`), выше потолок рукояток (`grip_max=225`) и сильнее толчок переключения. |
| **Мягкий комфорт / Smooth Comfort** | Профиль для спокойной езды: сниженные потолки (`lt_max=65`, `rt_max=55`, `grip_max=140`), отсечка и толчок переключения выключены, мягкий LT (`lt_attack=0.5`, `lt_release=0.22`, `lt_slew_up=28`), мягкие удары (`crash_grip_max=170`) и умеренный румбл (`grip_rumble_gain=0.4`). |
| **Сбросить / Reset** | Возвращает все настройки к пресету **Основной**, не затрагивая сетевые параметры и тему оформления. |
| **Отменить / Undo** | Возвращает настройки, которые были до последнего применения пресета или сброса. Предыдущий конфиг также сохраняется в `config.json.bak` рядом с `config.json`. |

### Форма пульсации («отбойный молоток»): ABS на LT и отсечка на RT

У обеих пульсаций (`lt_abs_pulse_hz` и `rpm_pulse_hz`) общие настройки формы:

- `*_pulse_shape`: `"sine"` (Плавная) или `"square"` (Удар).
- `*_pulse_depth` (0.0–1.0): `0.0` — ровная вибрация, `0.35` — мягкая модуляция по умолчанию (65%..100%), `1.0` — полный сброс в 0% между ударами.
- `*_pulse_duty` (0.10–0.90, только для «Удар»): доля периода, когда мотор включён. При 30 Гц самый чёткий стук получается на 3–7.5 Гц (например, 7.5 Гц при скважности 0.50 даёт `[вкл, вкл, выкл, выкл]`); для резкого удара лучше release `0.8–1.0`.

`shift_pulse_strength` (0–255) накладывается поверх обычного RT-микса и сглаживания и **не ограничивается `rt_max`**: можно оставить `rt_max=80` и получить толчок 220 при переключении, не загрязняя сглаженное состояние RT.

### Консольная утилита (CLI)

`vader5-fh6-cli.exe` поставляется рядом для скриптов и быстрой проверки без GUI:

```powershell
# Консольный режим (слушает UDP, управляет HID, перечитывает config.json)
.\vader5-fh6-cli.exe

# Тест каналов по очереди: L -> R -> LT -> RT
.\vader5-fh6-cli.exe --test

# Вывод входящей телеметрии в консоль
.\vader5-fh6-cli.exe --dump-udp

# Встроенный тест физики без запуска игры
.\vader5-fh6-cli.exe --mock-fh6

.\vader5-fh6-cli.exe --help
```

### Файлы конфигурации

Файл `config.json` создается рядом с исполняемым файлом.
- Обратная совместимость: старые ключи игнорируются, недостающие поля заполняются дефолтами, устаревшие поля `trigger_*` автоматически разносятся на `lt_*` и `rt_*`.
- Все диапазоны проверяются и ограничиваются безопасными рамками при старте.
- Лог сессии сохраняется в `vader5-fh6.log` при `log_file = true` (ротация по достижении 5 МБ).
- Пользовательские параметры UI сохраняются в этом же JSON.
- `config.json` записывается атомарно; при выходе файл, который существует, но не читается как JSON, не перезаписывается — ошибку ручной правки не потерять.
- Перед сменой пресета или сбросом предыдущие настройки сохраняются в `config.json.bak`; внешние правки файла подхватываются GUI на лету.

### Формат HID-пакетов

Программа отправляет 33-байтный отчет вибрации в вендорную коллекцию контроллера (`usage_page = 0xFFA0`):

```
[0]     report_id (0x00)
[1..4]  5A A5 12 06
[5..8]  L рукоятка, R рукоятка, LT, RT
[9]     контрольная сумма (0x00 или sum(buf[3..9]) & 0xFF)
[10..32] нули
```

Используется исключительно команда `0x12` (вибрация). Перепрошивка контроллера или изменение внутренних профилей не производятся.

### Сборка из исходников

Требования: компилятор Rust и Cargo на Windows (MSVC или GNU).

```powershell
cargo fmt --check
cargo test
cargo build --release
```

Файлы сборки находятся в папке `target\release\`:
- `vader5-fh6-haptics.exe` - основное приложение с графическим интерфейсом
- `vader5-fh6-cli.exe` - консольная утилита

### Решение проблем

- **Контроллер не найден:** Убедитесь, что геймпад подключен по проводу или через 2.4G-донгл, переведен в режим Xbox/XInput, и в Space Station включен перехват управления сторонними программами. Нажмите "Переподключить контроллер" в Настройках.
- **Ожидание FH6 / нет пакетов:** Проверьте, что в игре включена передача Data Out, IP выставлен в `127.0.0.1`, порт совпадает с `config.json` (по умолчанию `20440`), и брандмауэр Windows не блокирует входящий UDP.
- **Предупреждение Windows SmartScreen:** Исполняемые файлы в бета-версиях не имеют платной цифровой подписи. Нажмите **Подробнее -> Выполнить в любом случае**, либо соберите проект самостоятельно из исходников.
- **Сбилось управление в игре (LB рулит влево и т.п.):** Не отключайте Steam Input в свойствах игры целиком. Отключайте только пункт вибрации. Если игра перепутала оси, переключите окно игры или переподключите геймпад.

### Лицензия и благодарности

- **Автор и мейнтейнер:** [@anquopen](https://github.com/anquopen)
- **Формат команд HID:** [libsdl-org/SDL](https://github.com/libsdl-org/SDL) (`SDL_hidapi_flydigi.c`, лицензия zlib) за справочную структуру пакетов вибрации Flydigi.
- **Формат телеметрии:** [ForzaTuningAdvisor](https://github.com/Tautellini/ForzaTuningAdvisor) за таблицу смещений пакета Data Out в FH6.
- **Шрифты:** [Google Sans](https://github.com/googlefonts/googlesans) и [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) под лицензией SIL OFL 1.1.
- Полные тексты лицензий сторонних компонентов: [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

### Дисклеймер

Это независимый проект сообщества, не связанный с Flydigi, Valve, Microsoft или Playground Games. Все торговые марки принадлежат их владельцам. Программное обеспечение предоставляется по лицензии MIT "как есть".