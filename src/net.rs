//! UDP binding helpers shared by the runtime, GUI mock and CLI modes.

use crate::config::Config;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

pub const RESERVED_PORT_START: u16 = 5200;
pub const RESERVED_PORT_END: u16 = 5300;

/// Binds the configured FH6 Data Out UDP address. Ports 5200–5300 and port 0
/// are rejected because FH6 reserves that range for its own sockets.
pub fn bind_udp(config: &Config) -> Result<(UdpSocket, SocketAddr), String> {
    let addr: SocketAddr = config.bind_addr.trim().parse().map_err(|e| {
        format!(
            "некорректный bind_addr '{}': {e} (нужен IP:порт)",
            config.bind_addr
        )
    })?;

    if addr.port() == 0 {
        return Err("bind_addr: порт 0 не подходит, укажите например 127.0.0.1:20440".to_string());
    }
    if (RESERVED_PORT_START..=RESERVED_PORT_END).contains(&addr.port()) {
        return Err(format!(
            "порт {} находится в диапазоне 5200–5300, который FH6 занимает своим исходящим сокетом; выберите 127.0.0.1:20440",
            addr.port()
        ));
    }

    let socket = UdpSocket::bind(addr).map_err(|e| {
        format!("не удалось занять UDP {addr}: {e}. Возможно, порт уже занят другим экземпляром утилиты")
    })?;
    Ok((socket, addr))
}

/// Loopback address used by the mock sender when the bind address is 0.0.0.0 / ::.
pub fn loopback_target(addr: SocketAddr) -> SocketAddr {
    match addr {
        SocketAddr::V4(v4) if v4.ip().is_unspecified() => {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port())
        }
        SocketAddr::V6(v6) if v6.ip().is_unspecified() => {
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), addr.port())
        }
        _ => addr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn loopback_target_maps_unspecified_addresses_to_localhost() {
        let v4: SocketAddr = "0.0.0.0:20440".parse().unwrap();
        assert_eq!(loopback_target(v4), "127.0.0.1:20440".parse().unwrap());
        let v6: SocketAddr = "[::]:20440".parse().unwrap();
        assert_eq!(loopback_target(v6), "[::1]:20440".parse().unwrap());
        let explicit: SocketAddr = "127.0.0.1:20440".parse().unwrap();
        assert_eq!(loopback_target(explicit), explicit);
    }
}
