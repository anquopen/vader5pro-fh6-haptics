//! Flydigi Vader 5 Pro HID transport (VID 0x37D7, PID 0x2401).
//!
//! Protocol reference: SDL `src/joystick/hidapi/SDL_hidapi_flydigi.c`.
//! SDL builds a 10-byte V2 rumble command `03 5A A5 12 06 L R LT RT 00`, then
//! zeroes byte 0 for Vader 5 because it uses unnumbered output reports:
//! `00 5A A5 12 06 L R LT RT 00` followed by zero padding.
//!
//! On Windows `hidapi::write` sends the report ID in byte 0. Unnumbered reports
//! therefore need 33 bytes: 0x00 report ID + 32 bytes of payload. The same
//! layout is used here with configuration overrides for report_id / checksum.
//!
//! The Windows backend in `hidapi` opens devices with FILE_SHARE_READ |
//! FILE_SHARE_WRITE (shared mode), so Steam may keep the device open as well.

use crate::{log_error, log_info, log_warn};
use hidapi::{HidApi, HidDevice};
use std::ffi::CString;
use std::fmt;
use std::time::Instant;

/// Writes slower than this are reported as `[warn] [hid] медленная запись`.
pub const SLOW_WRITE_MS: f64 = 20.0;

pub const VADER_VID: u16 = 0x37D7;
pub const VADER_PID: u16 = 0x2401;
pub const VENDOR_USAGE_PAGE: u16 = 0xFFA0;
pub const FALLBACK_INTERFACE: i32 = 1;

pub const PAYLOAD_LEN: usize = 32;
/// Report ID byte (0x00 for unnumbered reports) + 32 payload bytes.
pub const WRITE_LEN: usize = 1 + PAYLOAD_LEN;

const MAGIC1: u8 = 0x5A;
const MAGIC2: u8 = 0xA5;
const CMD_HAPTIC: u8 = 0x12;
/// SDL calls this payload length byte `6`; kept verbatim at buf[4].
const HAPTIC_LEN: u8 = 0x06;

/// Builds the exact 33-byte buffer passed to `hidapi::write`.
///
/// Layout (matches SDL after the Vader 5 report-ID fix):
/// `[0] report_id`, `[1] 0x5A`, `[2] 0xA5`, `[3] 0x12`, `[4] 0x06`,
/// `[5] left grip`, `[6] right grip`, `[7] left trigger`, `[8] right trigger`,
/// `[9] checksum or 0`, `[10..33] zero padding`.
pub fn build_haptic_report(report_id: u8, with_checksum: bool, levels: [u8; 4]) -> [u8; WRITE_LEN] {
    let mut buf = [0u8; WRITE_LEN];
    buf[0] = report_id;
    buf[1] = MAGIC1;
    buf[2] = MAGIC2;
    buf[3] = CMD_HAPTIC;
    buf[4] = HAPTIC_LEN;
    buf[5] = levels[0]; // left grip
    buf[6] = levels[1]; // right grip
    buf[7] = levels[2]; // left trigger (LT)
    buf[8] = levels[3]; // right trigger (RT)
    buf[9] = if with_checksum {
        // sum(buf[3..9]) & 0xFF: command, length, and four motor bytes
        buf[3..9]
            .iter()
            .fold(0u8, |acc, &byte| acc.wrapping_add(byte))
    } else {
        0
    };
    buf
}

#[derive(Debug, Clone)]
pub struct HidInterface {
    pub index: usize,
    pub path: CString,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: i32,
    pub product: Option<String>,
    pub serial: Option<String>,
}

impl HidInterface {
    pub fn match_reason(&self) -> Option<&'static str> {
        if self.usage_page == VENDOR_USAGE_PAGE {
            Some("usage_page=0xFFA0")
        } else if self.interface_number == FALLBACK_INTERFACE {
            Some("interface_number=1 (fallback)")
        } else {
            None
        }
    }

    pub fn path_string(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

impl fmt::Display for HidInterface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = self.match_reason().unwrap_or("-");
        write!(
            f,
            "#{} {:04x}:{:04x} usage_page=0x{:04X} usage=0x{:04X} iface={} product={:?} serial={:?} path=\"{}\" [{}]",
            self.index,
            self.vid,
            self.pid,
            self.usage_page,
            self.usage,
            self.interface_number,
            self.product.as_deref().unwrap_or("?"),
            self.serial.as_deref().unwrap_or("?"),
            self.path_string(),
            reason
        )
    }
}

/// Target selection: vendor HID collection first, interface 1 only as fallback.
pub fn choose_target(list: &[HidInterface]) -> Option<(&HidInterface, &'static str)> {
    if let Some(info) = list.iter().find(|d| d.usage_page == VENDOR_USAGE_PAGE) {
        return Some((info, "usage_page=0xFFA0"));
    }
    if let Some(info) = list
        .iter()
        .find(|d| d.interface_number == FALLBACK_INTERFACE)
    {
        return Some((info, "interface_number=1 (fallback)"));
    }
    None
}

/// Refreshes hidapi's device list and returns only interfaces matching `vid:pid`.
pub fn enumerate_hid(api: &mut HidApi, vid: u16, pid: u16) -> Result<Vec<HidInterface>, String> {
    api.refresh_devices()
        .map_err(|e| format!("не удалось перечислить HID-устройства: {e}"))?;

    let mut out = Vec::new();
    for info in api
        .device_list()
        .filter(|d| d.vendor_id() == vid && d.product_id() == pid)
    {
        out.push(HidInterface {
            index: out.len(),
            path: info.path().to_owned(),
            vid: info.vendor_id(),
            pid: info.product_id(),
            usage_page: info.usage_page(),
            usage: info.usage(),
            interface_number: info.interface_number(),
            product: info.product_string().map(str::to_owned),
            serial: info.serial_number().map(str::to_owned),
        });
    }
    Ok(out)
}

/// Refreshes hidapi's device list and returns only 37d7:2401 interfaces.
pub fn enumerate_vader(api: &mut HidApi) -> Result<Vec<HidInterface>, String> {
    enumerate_hid(api, VADER_VID, VADER_PID)
}

#[derive(Debug, Clone)]
pub struct OpenInfo {
    pub index: usize,
    pub path: String,
    pub product: Option<String>,
    pub usage_page: u16,
    pub usage: u16,
    pub interface_number: i32,
    pub matched: &'static str,
    /// Bytes reported by the initial 0,0,0,0 write (normally 33).
    pub zero_bytes: usize,
}

impl fmt::Display for OpenInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "интерфейс #{} if={} usage_page=0x{:04X} usage=0x{:04X} path=\"{}\" product={:?} match={}; стартовый стоп 0,0,0,0: {} байт",
            self.index,
            self.interface_number,
            self.usage_page,
            self.usage,
            self.path,
            self.product.as_deref().unwrap_or("?"),
            self.matched,
            self.zero_bytes
        )
    }
}

/// Compact interface description used in HID diagnostics:
/// `if=<n> usage_page=0x.... usage=0x.... path="..."`.
#[derive(Clone, Copy)]
struct IfaceLog<'a> {
    interface_number: i32,
    usage_page: u16,
    usage: u16,
    path: &'a str,
}

impl fmt::Display for IfaceLog<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "if={} usage_page=0x{:04X} usage=0x{:04X} path=\"{}\"",
            self.interface_number, self.usage_page, self.usage, self.path
        )
    }
}

fn iface_log(info: &OpenInfo) -> IfaceLog<'_> {
    IfaceLog {
        interface_number: info.interface_number,
        usage_page: info.usage_page,
        usage: info.usage,
        path: &info.path,
    }
}

fn describe_open_info(info: &OpenInfo) -> String {
    iface_log(info).to_string()
}

/// Single low-level write helper. The only bytes ever sent are the 33-byte
/// haptic command built by `build_haptic_report` (opcode 0x12 at buf[3]).
/// Logs every failed write and every slow write (`write_ms > 20`).
fn write_report_logged(
    dev: &HidDevice,
    report_id: u8,
    with_checksum: bool,
    levels: [u8; 4],
    context: &str,
    iface: Option<IfaceLog<'_>>,
) -> Result<usize, String> {
    let buf = build_haptic_report(report_id, with_checksum, levels);
    let started = Instant::now();
    let result = dev.write(&buf);
    let write_ms = started.elapsed().as_secs_f64() * 1000.0;
    let iface_text = iface
        .map(|i| i.to_string())
        .unwrap_or_else(|| "iface=?".to_string());

    if write_ms > SLOW_WRITE_MS {
        log_warn!(
            "[hid] медленная запись: write_ms={write_ms:.1} context={context} {iface_text} out={levels:?}"
        );
    }

    match result {
        Ok(bytes) => Ok(bytes),
        Err(e) => {
            let msg = format!("write HID ({context}): {e}");
            log_error!(
                "[hid] ошибка write: {msg} write_ms={write_ms:.1} {iface_text} out={levels:?}"
            );
            Err(msg)
        }
    }
}

/// Owns the hidapi context and at most one open device. It never panics on
/// missing/unplugged hardware; the caller decides when to retry `connect`.
pub struct HidLink {
    api: Option<HidApi>,
    device: Option<HidDevice>,
    vid: u16,
    pid: u16,
    report_id: u8,
    with_checksum: bool,
    open_info: Option<OpenInfo>,
}

impl HidLink {
    pub fn new(report_id: u8, with_checksum: bool) -> Self {
        Self::new_with_ids(VADER_VID, VADER_PID, report_id, with_checksum)
    }

    pub fn new_with_ids(vid: u16, pid: u16, report_id: u8, with_checksum: bool) -> Self {
        Self {
            api: None,
            device: None,
            vid,
            pid,
            report_id,
            with_checksum,
            open_info: None,
        }
    }

    pub fn ids(&self) -> (u16, u16) {
        (self.vid, self.pid)
    }

    pub fn set_ids(&mut self, vid: u16, pid: u16) {
        self.vid = vid;
        self.pid = pid;
    }

    /// Used by `--test` so the interfaces listed once are opened from the same hidapi context.
    pub fn adopt_api(&mut self, api: HidApi) {
        self.api = Some(api);
    }

    pub fn report_id(&self) -> u8 {
        self.report_id
    }

    pub fn with_checksum(&self) -> bool {
        self.with_checksum
    }

    pub fn set_protocol(&mut self, report_id: u8, with_checksum: bool) {
        self.report_id = report_id;
        self.with_checksum = with_checksum;
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_some()
    }

    /// Information about the currently open HID interface (None when disconnected).
    pub fn open_info(&self) -> Option<&OpenInfo> {
        self.open_info.as_ref()
    }

    /// Re-enumerates and opens the best matching interface. Sends 0,0,0,0
    /// immediately so a reconnect can never inherit a stale running motor.
    pub fn connect(&mut self) -> Result<OpenInfo, String> {
        if self.device.is_some() {
            if let Some(info) = &self.open_info {
                return Ok(info.clone());
            }
        }

        if self.api.is_none() {
            let api = HidApi::new().map_err(|e| format!("HidApi::new: {e}"))?;
            self.api = Some(api);
        }

        let (target, reason) = {
            let api = self
                .api
                .as_mut()
                .ok_or_else(|| "HID API не инициализирован".to_string())?;
            let list = enumerate_hid(api, self.vid, self.pid)?;
            if list.is_empty() {
                return Err(format!(
                    "Flydigi Vader 5 Pro ({:04x}:{:04x}) не найден; проверьте USB-кабель или 2.4G-донгл",
                    self.vid, self.pid
                ));
            }
            match choose_target(&list) {
                Some((info, reason)) => (info.clone(), reason),
                None => {
                    return Err(format!(
                        "найдено интерфейсов {:04x}:{:04x}: {}, но ни один не подходит (нет usage_page=0xFFA0 и нет interface_number=1)",
                        self.vid,
                        self.pid,
                        list.len()
                    ));
                }
            }
        };

        self.open_interface_with_reason(&target, reason)
    }

    /// Opens a specific enumerated interface (used by `--test`).
    pub fn open_interface(&mut self, target: &HidInterface) -> Result<OpenInfo, String> {
        let reason = target.match_reason().unwrap_or("выбран вручную");
        self.open_interface_with_reason(target, reason)
    }

    fn open_interface_with_reason(
        &mut self,
        target: &HidInterface,
        matched: &'static str,
    ) -> Result<OpenInfo, String> {
        if self.device.is_some() {
            self.disconnect_with_reason("reopen");
        }

        let api = self
            .api
            .as_ref()
            .ok_or_else(|| "HID API не инициализирован".to_string())?;
        let dev = api.open_path(target.path.as_c_str()).map_err(|e| {
            format!(
                "не удалось открыть интерфейс #{} ({}): {e}. Убедитесь, что геймпад не занят эксклюзивно и в Flydigi Space Station включено 'Allow third-party apps to take over'",
                target.index,
                target.path_string()
            )
        })?;

        let path_string = target.path_string();
        let iface = IfaceLog {
            interface_number: target.interface_number,
            usage_page: target.usage_page,
            usage: target.usage,
            path: &path_string,
        };

        // Validate that the handle is actually writable and leave the motors stopped.
        // Only the haptic 0x12 report is ever written to the device.
        let zero_bytes = write_report_logged(
            &dev,
            self.report_id,
            self.with_checksum,
            [0, 0, 0, 0],
            "initial_stop",
            Some(iface),
        )
        .map_err(|e| {
            format!(
                "интерфейс #{} открыт, но стартовый стоп 0,0,0,0 не записан: {e}. Проверьте 'Allow third-party apps to take over' и что другое приложение не держит устройство эксклюзивно",
                target.index
            )
        })?;

        let info = OpenInfo {
            index: target.index,
            path: path_string,
            product: target.product.clone(),
            usage_page: target.usage_page,
            usage: target.usage,
            interface_number: target.interface_number,
            matched,
            zero_bytes,
        };
        self.device = Some(dev);
        self.open_info = Some(info.clone());
        Ok(info)
    }

    fn send_with_context(&mut self, levels: [u8; 4], context: &str) -> Result<usize, String> {
        let dev = self
            .device
            .as_ref()
            .ok_or_else(|| "HID-устройство не подключено".to_string())?;
        let iface = self.open_info.as_ref().map(iface_log);
        write_report_logged(
            dev,
            self.report_id,
            self.with_checksum,
            levels,
            context,
            iface,
        )
    }

    /// Writes one 4-channel haptic report. Does not retry or disconnect by itself.
    pub fn send(&mut self, levels: [u8; 4]) -> Result<usize, String> {
        self.send_with_context(levels, "send")
    }

    /// Sends 0,0,0,0 without dropping the handle.
    pub fn stop_now(&mut self) -> Result<usize, String> {
        self.send_with_context([0, 0, 0, 0], "stop")
    }

    /// Closes the handle after one last best-effort stop report and logs the
    /// exact interface plus the disconnect reason.
    pub fn disconnect_with_reason(&mut self, reason: &str) {
        let info = self.open_info.take();
        if let Some(dev) = self.device.take() {
            let iface = info.as_ref().map(iface_log);
            let stop = write_report_logged(
                &dev,
                self.report_id,
                self.with_checksum,
                [0, 0, 0, 0],
                "disconnect_stop",
                iface,
            );
            let iface_text = info
                .as_ref()
                .map(describe_open_info)
                .unwrap_or_else(|| "iface=?".to_string());
            match stop {
                Ok(bytes) => {
                    log_info!("[hid] disconnected: {iface_text} reason={reason} stop_bytes={bytes}")
                }
                Err(_) => {
                    log_warn!("[hid] disconnected: {iface_text} reason={reason} stop_failed=true")
                }
            }
        }
    }
}

impl Drop for HidLink {
    fn drop(&mut self) {
        // RAII safety net for every return path (including `?` and panics).
        if let Some(dev) = self.device.as_ref() {
            let info = self.open_info.as_ref();
            let iface = info.map(iface_log);
            let stop = write_report_logged(
                dev,
                self.report_id,
                self.with_checksum,
                [0, 0, 0, 0],
                "drop_stop",
                iface,
            );
            let iface_text = info
                .map(describe_open_info)
                .unwrap_or_else(|| "iface=?".to_string());
            match stop {
                Ok(bytes) => {
                    log_info!("[hid] disconnected: {iface_text} reason=drop stop_bytes={bytes}")
                }
                Err(_) => {
                    log_warn!("[hid] disconnected: {iface_text} reason=drop stop_failed=true")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_layout_matches_sdl_vader5_command() {
        let buf = build_haptic_report(0, false, [10, 20, 30, 40]);
        assert_eq!(buf.len(), 33);
        assert_eq!(
            &buf[..10],
            &[0x00, 0x5A, 0xA5, 0x12, 0x06, 10, 20, 30, 40, 0x00]
        );
        assert!(buf[10..].iter().all(|&b| b == 0));
    }

    #[test]
    fn every_report_is_only_haptic_0x12_with_zero_padding() {
        // Audit guard: no mode/profile/acquire commands, no non-zero bytes 10..32.
        for report_id in [0u8, 3, 255] {
            for with_checksum in [false, true] {
                for levels in [[0u8; 4], [1, 0, 0, 0], [210, 210, 95, 80], [255; 4]] {
                    let buf = build_haptic_report(report_id, with_checksum, levels);
                    assert_eq!(buf.len(), 33);
                    assert_eq!(buf[0], report_id);
                    assert_eq!(&buf[1..4], &[0x5A, 0xA5, 0x12]);
                    assert_eq!(buf[3], CMD_HAPTIC);
                    assert_eq!(buf[4], HAPTIC_LEN);
                    assert_eq!(&buf[5..9], &levels);
                    assert!(buf[10..].iter().all(|&b| b == 0));
                }
            }
        }
    }

    #[test]
    fn channel_order_is_left_grip_right_grip_left_trigger_right_trigger() {
        let buf = build_haptic_report(0, false, [1, 2, 3, 4]);
        assert_eq!(buf[5], 1, "left grip");
        assert_eq!(buf[6], 2, "right grip");
        assert_eq!(buf[7], 3, "left trigger");
        assert_eq!(buf[8], 4, "right trigger");
    }

    #[test]
    fn report_id_and_checksum_are_configurable() {
        let levels = [255, 0, 127, 1];
        let plain = build_haptic_report(3, false, levels);
        assert_eq!(plain[0], 3);
        assert_eq!(plain[9], 0);

        let checked = build_haptic_report(0, true, levels);
        let expected = (0x12u16 + 0x06 + 255 + 0 + 127 + 1) as u8; // wrapping sum & 0xFF
        assert_eq!(checked[9], expected);
        assert_eq!(
            checked[9],
            0x12u8
                .wrapping_add(0x06)
                .wrapping_add(255)
                .wrapping_add(0)
                .wrapping_add(127)
                .wrapping_add(1)
        );
        assert_eq!(checked[0], 0);
        assert_eq!(&checked[1..9], &[0x5A, 0xA5, 0x12, 0x06, 255, 0, 127, 1]);
    }

    #[test]
    fn checksum_wraps_at_8_bits() {
        let buf = build_haptic_report(0, true, [255, 255, 255, 255]);
        let sum = 0x12u16 + 0x06 + 255 * 4;
        assert_eq!(buf[9], (sum & 0xFF) as u8);
    }

    fn iface(index: usize, usage_page: u16, interface_number: i32) -> HidInterface {
        HidInterface {
            index,
            path: CString::new(format!("path-{index}")).unwrap(),
            vid: VADER_VID,
            pid: VADER_PID,
            usage_page,
            usage: 1,
            interface_number,
            product: None,
            serial: None,
        }
    }

    #[test]
    fn target_selection_prefers_vendor_usage_page_then_interface_1() {
        // Vendor collection wins even if it appears later and on interface 2.
        let list = vec![
            iface(0, 0x0001, 1),
            iface(1, 0x000C, 2),
            iface(2, VENDOR_USAGE_PAGE, 2),
        ];
        let (chosen, reason) = choose_target(&list).unwrap();
        assert_eq!(chosen.index, 2);
        assert_eq!(reason, "usage_page=0xFFA0");

        // Without 0xFFA0, interface 1 is the fallback.
        let list = vec![iface(0, 0x0001, 0), iface(1, 0x000C, 1)];
        let (chosen, reason) = choose_target(&list).unwrap();
        assert_eq!(chosen.index, 1);
        assert_eq!(reason, "interface_number=1 (fallback)");

        // No matching collection at all.
        let list = vec![iface(0, 0x0001, 0), iface(1, 0x000C, 2)];
        assert!(choose_target(&list).is_none());
        assert!(choose_target(&[]).is_none());
    }
}
