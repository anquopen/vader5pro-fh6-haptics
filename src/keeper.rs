//! HID keep-alive / hysteresis / reconnect helper shared by the CLI and GUI runtime.

use crate::hid::{HidLink, VADER_PID, VADER_VID};
use crate::{log_info, log_warn};
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct WriteStatsWindow {
    pub tx: u32,
    pub err: u32,
    pub max_ms: f64,
}

impl WriteStatsWindow {
    pub fn observe(&mut self, ok: bool, elapsed_ms: f64) {
        self.tx = self.tx.saturating_add(1);
        if !ok {
            self.err = self.err.saturating_add(1);
        }
        if elapsed_ms.is_finite() {
            self.max_ms = self.max_ms.max(elapsed_ms.max(0.0));
        }
    }

    pub fn take(&mut self) -> (u32, u32, f64) {
        let out = (self.tx, self.err, self.max_ms);
        *self = Self::default();
        out
    }
}

/// Owns the HID link and handles reconnect backoff + per-second write stats.
/// Never wrap this in a mutex shared with the UI: HID writes happen on the
/// realtime worker thread only.
pub struct HidKeeper {
    pub link: HidLink,
    next_attempt: Instant,
    last_connect_log: Option<Instant>,
    stats: WriteStatsWindow,
}

impl HidKeeper {
    pub fn new(report_id: u8, with_checksum: bool) -> Self {
        Self::new_with_ids(VADER_VID, VADER_PID, report_id, with_checksum)
    }

    pub fn new_with_ids(vid: u16, pid: u16, report_id: u8, with_checksum: bool) -> Self {
        Self {
            link: HidLink::new_with_ids(vid, pid, report_id, with_checksum),
            next_attempt: Instant::now(),
            last_connect_log: None,
            stats: WriteStatsWindow::default(),
        }
    }

    /// Tries to connect when disconnected. Returns true when a new connection
    /// was just opened. The open itself writes 0,0,0,0, so callers set
    /// `last_sent = Some([0,0,0,0])`.
    pub fn ensure_connected(&mut self, now: Instant) -> bool {
        if self.link.is_connected() || now < self.next_attempt {
            return false;
        }
        match self.link.connect() {
            Ok(info) => {
                log_info!("[hid] подключён: {info}");
                self.next_attempt = now;
                self.last_connect_log = None;
                true
            }
            Err(e) => {
                if self
                    .last_connect_log
                    .map_or(true, |t| now.duration_since(t) >= Duration::from_secs(5))
                {
                    log_warn!("[hid] геймпад не готов: {e}. Повторяю подключение...");
                    self.last_connect_log = Some(now);
                }
                self.next_attempt = now + Duration::from_secs(2);
                false
            }
        }
    }

    /// Sends a vibration report and records per-second statistics. On a write
    /// error the handle is closed and the reconnect timer is armed.
    pub fn send(&mut self, levels: [u8; 4], now: Instant) -> Result<usize, String> {
        if !self.link.is_connected() {
            return Err("HID-устройство не подключено".to_string());
        }
        let started = Instant::now();
        let result = self.link.send(levels);
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        match result {
            Ok(bytes) => {
                self.stats.observe(true, elapsed_ms);
                Ok(bytes)
            }
            Err(e) => {
                self.stats.observe(false, elapsed_ms);
                // hid.rs already logged the exact write error, interface and timing.
                log_warn!(
                    "[hid] переоткрываю устройство после ошибки записи (write_ms={elapsed_ms:.1})"
                );
                self.link.disconnect_with_reason("write_error");
                self.next_attempt = now + Duration::from_secs(1);
                Err(e)
            }
        }
    }

    pub fn take_stats(&mut self) -> (u32, u32, f64) {
        self.stats.take()
    }

    /// Switches report_id/checksum. Stops the motors with the OLD protocol first
    /// so a bad new report id cannot leave the previous vibration running.
    pub fn update_protocol(&mut self, report_id: u8, with_checksum: bool) {
        let (vid, pid) = self.link.ids();
        self.update_protocol_full(vid, pid, report_id, with_checksum);
    }

    /// Applies VID/PID/report_id/checksum changes. Any protocol change first stops
    /// the motors using the old protocol; ID changes also close the handle so the
    /// next tick re-enumerates the bus with the new IDs.
    pub fn update_protocol_full(&mut self, vid: u16, pid: u16, report_id: u8, with_checksum: bool) {
        let (old_vid, old_pid) = self.link.ids();
        let ids_changed = old_vid != vid || old_pid != pid;
        let proto_changed =
            self.link.report_id() != report_id || self.link.with_checksum() != with_checksum;
        if !ids_changed && !proto_changed {
            return;
        }
        if self.link.is_connected() {
            match self.link.stop_now() {
                Ok(n) => log_info!("[hid] смена протокола: старый стоп 0,0,0,0 записан ({n} байт)"),
                Err(e) => {
                    log_warn!("[hid] смена протокола: не удалось записать старый стоп 0,0,0,0: {e}")
                }
            }
        }
        if ids_changed {
            self.link.disconnect_with_reason("reopen");
            self.link.set_ids(vid, pid);
            self.next_attempt = Instant::now();
        }
        self.link.set_protocol(report_id, with_checksum);
    }

    /// User-requested reconnect: closes the handle (with a final stop) and lets
    /// the next worker tick reconnect immediately.
    pub fn request_reconnect(&mut self) {
        self.link.disconnect_with_reason("reopen");
        self.next_attempt = Instant::now();
        self.last_connect_log = None;
    }

    /// Final safety stop. Returns None when no HID was connected.
    pub fn shutdown(&mut self) -> Option<Result<usize, String>> {
        if !self.link.is_connected() {
            self.link.disconnect_with_reason("shutdown");
            return None;
        }
        let result = self.link.stop_now();
        // disconnect_with_reason() writes one more zero as a best-effort backup
        // and logs the exact interface + reason; HidLink::drop is the final RAII layer.
        self.link.disconnect_with_reason("shutdown");
        Some(result)
    }
}

/// HID send hysteresis.
///
/// * Any motor crossing 0 <-> non-zero (including strict all-zero transitions)
///   is sent immediately, regardless of `min_delta`.
/// * Two non-zero reports are sent only if some motor changed by at least
///   `min_delta` 0..255 units.
/// * Keepalive is allowed ONLY when the output has at least one motor > 0, so an
///   idle controller is never spammed with 0,0,0,0 packets.
pub fn should_send_hid(
    last_sent: Option<[u8; 4]>,
    output: [u8; 4],
    min_delta: u8,
    keepalive_due: bool,
) -> bool {
    let Some(last) = last_sent else {
        return true;
    };

    let any_active = output.iter().any(|&level| level > 0);
    if last == output {
        return keepalive_due && any_active;
    }

    // Strict-zero exit/entry and any single motor starting or stopping go out at once.
    if (0..4).any(|ch| (last[ch] == 0) != (output[ch] == 0)) {
        return true;
    }

    let max_delta = (0..4)
        .map(|ch| last[ch].abs_diff(output[ch]))
        .max()
        .unwrap_or(0);
    if max_delta >= min_delta {
        return true;
    }

    keepalive_due && any_active
}

/// Sends only when hysteresis allows it (delta / zero crossing / active keepalive).
/// Returns Some(..) if an actual write was attempted.
pub fn maybe_send(
    hid: &mut HidKeeper,
    output: [u8; 4],
    last_sent: &mut Option<[u8; 4]>,
    last_send_at: &mut Option<Instant>,
    now: Instant,
    keepalive: Duration,
    min_delta: u8,
) -> Option<Result<usize, String>> {
    if !hid.link.is_connected() {
        return None;
    }
    let keepalive_due = last_send_at.map_or(true, |at| now.duration_since(at) >= keepalive);
    if !should_send_hid(*last_sent, output, min_delta, keepalive_due) {
        return None;
    }
    match hid.send(output, now) {
        Ok(bytes) => {
            *last_sent = Some(output);
            *last_send_at = Some(now);
            Some(Ok(bytes))
        }
        Err(e) => {
            *last_sent = None;
            *last_send_at = None;
            Some(Err(e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
