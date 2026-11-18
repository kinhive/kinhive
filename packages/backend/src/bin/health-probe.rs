//! Minimal TCP health probe for use inside distroless container images.
//!
//! Reads `HEALTH_PROBE_HOST` (default `127.0.0.1`) and `BACKEND_STATS_PORT`
//! (default `46815`) from the environment and attempts a TCP connection.
//! Exits `0` on success, `1` on failure.
//! Deliberately uses only `std` — no crate dependencies.

use std::env::VarError;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

const DEFAULT_HOST: &str = "127.0.0.1";
const DEFAULT_PORT: u16 = 46815;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeError {
    InvalidEnvEncoding,
    EmptyHost,
    InvalidBracketedHost,
    InvalidPort,
    ResolveFailed,
    ConnectFailed,
}

fn read_env_var(name: &str) -> Result<Option<String>, ProbeError> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(VarError::NotUnicode(_)) => Err(ProbeError::InvalidEnvEncoding),
    }
}

fn parse_port(raw: Option<&str>) -> Result<u16, ProbeError> {
    let Some(trimmed) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(DEFAULT_PORT);
    };
    if !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ProbeError::InvalidPort);
    }
    let port = trimmed
        .parse::<u16>()
        .map_err(|_| ProbeError::InvalidPort)?;
    if port == 0 {
        return Err(ProbeError::InvalidPort);
    }
    Ok(port)
}

fn resolve_host_port(raw_host: Option<&str>, port: u16) -> Result<Vec<SocketAddr>, ProbeError> {
    let host = match raw_host {
        None => DEFAULT_HOST,
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Err(ProbeError::EmptyHost);
            }
            trimmed
        }
    };

    if host.starts_with('[') || host.ends_with(']') {
        let inner = host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .ok_or(ProbeError::InvalidBracketedHost)?;
        if let Ok(ip) = inner.parse::<Ipv6Addr>() {
            return Ok(vec![SocketAddr::new(IpAddr::V6(ip), port)]);
        }
        if let Ok(v6) = format!("[{inner}]:{port}").parse::<SocketAddrV6>() {
            return Ok(vec![SocketAddr::V6(v6)]);
        }
        return Err(ProbeError::InvalidBracketedHost);
    }

    if host.contains(['[', ']']) {
        return Err(ProbeError::InvalidBracketedHost);
    }

    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|_| ProbeError::ResolveFailed)?
        .collect();
    if addrs.is_empty() {
        return Err(ProbeError::ResolveFailed);
    }
    Ok(addrs)
}

fn probe_addrs(addrs: &[SocketAddr], total_budget: Duration) -> Result<(), ProbeError> {
    if addrs.is_empty() || total_budget.is_zero() {
        return Err(ProbeError::ConnectFailed);
    }
    let deadline = Instant::now().checked_add(total_budget);
    for addr in addrs {
        let remaining = match deadline {
            Some(dl) => dl.saturating_duration_since(Instant::now()),
            None => total_budget,
        };
        if remaining.is_zero() {
            return Err(ProbeError::ConnectFailed);
        }
        if TcpStream::connect_timeout(addr, remaining).is_ok() {
            return Ok(());
        }
    }
    Err(ProbeError::ConnectFailed)
}

fn probe_from_inputs(
    raw_host: Result<Option<String>, ProbeError>,
    raw_port: Result<Option<String>, ProbeError>,
    total_budget: Duration,
) -> Result<(), ProbeError> {
    let host = raw_host?;
    let port = parse_port(raw_port?.as_deref())?;
    let addrs = resolve_host_port(host.as_deref(), port)?;
    probe_addrs(&addrs, total_budget)
}

fn main() {
    let ok = probe_from_inputs(
        read_env_var("HEALTH_PROBE_HOST"),
        read_env_var("BACKEND_STATS_PORT"),
        CONNECT_TIMEOUT,
    )
    .is_ok();

    std::process::exit(if ok { 0 } else { 1 });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};

    #[test]
    fn parse_port_defaults_when_unset_or_blank() {
        assert_eq!(parse_port(None), Ok(DEFAULT_PORT));
        assert_eq!(parse_port(Some("")), Ok(DEFAULT_PORT));
        assert_eq!(parse_port(Some("   \t ")), Ok(DEFAULT_PORT));
    }

    #[test]
    fn parse_port_accepts_valid_values() {
        assert_eq!(parse_port(Some("1")), Ok(1));
        assert_eq!(parse_port(Some("46815")), Ok(46815));
        assert_eq!(parse_port(Some(" 8080 ")), Ok(8080));
        assert_eq!(parse_port(Some("65535")), Ok(65535));
    }

    #[test]
    fn parse_port_rejects_zero_non_numeric_signed_and_out_of_range() {
        for invalid in ["0", "0000", "-1", "+46815", "abc", "65536", "99999999999"] {
            assert_eq!(
                parse_port(Some(invalid)),
                Err(ProbeError::InvalidPort),
                "expected InvalidPort for {invalid:?}"
            );
        }
    }

    #[test]
    fn resolve_host_port_defaults_to_ipv4_loopback() {
        let addrs = resolve_host_port(None, 46815).expect("default host resolves");
        assert_eq!(
            addrs,
            vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 46815)]
        );
    }

    #[test]
    fn resolve_host_port_accepts_ipv4_and_unbracketed_ipv6() {
        assert_eq!(
            resolve_host_port(Some("127.0.0.1"), 46815),
            Ok(vec![SocketAddr::new(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                46815
            )])
        );
        assert_eq!(
            resolve_host_port(Some("::1"), 46815),
            Ok(vec![SocketAddr::new(
                IpAddr::V6(Ipv6Addr::LOCALHOST),
                46815
            )])
        );
        assert_eq!(
            resolve_host_port(Some(" ::1 "), 46815),
            Ok(vec![SocketAddr::new(
                IpAddr::V6(Ipv6Addr::LOCALHOST),
                46815
            )])
        );
        assert_eq!(
            resolve_host_port(Some("2001:db8::1"), 46815),
            Ok(vec![SocketAddr::new(
                IpAddr::V6("2001:db8::1".parse().expect("valid v6 literal")),
                46815
            )])
        );
    }

    #[test]
    fn resolve_host_port_accepts_prebracketed_ipv6_and_zone_id() {
        assert_eq!(
            resolve_host_port(Some("[::1]"), 46815),
            Ok(vec![SocketAddr::new(
                IpAddr::V6(Ipv6Addr::LOCALHOST),
                46815
            )])
        );
        assert_eq!(
            resolve_host_port(Some(" [2001:db8::1] "), 46815),
            Ok(vec![SocketAddr::new(
                IpAddr::V6("2001:db8::1".parse().expect("valid v6 literal")),
                46815
            )])
        );
        assert_eq!(
            resolve_host_port(Some("[fe80::1%1]"), 46815),
            Ok(vec![SocketAddr::V6(
                "[fe80::1%1]:46815".parse().expect("valid scoped v6")
            )])
        );
    }

    #[test]
    fn resolve_host_port_rejects_empty_and_malformed_hosts() {
        for empty in ["", "   \n\t "] {
            assert_eq!(
                resolve_host_port(Some(empty), 46815),
                Err(ProbeError::EmptyHost),
                "expected EmptyHost for {empty:?}"
            );
        }

        for malformed in [
            "[]",
            "[::1",
            "::1]",
            "[127.0.0.1]",
            "[localhost]",
            "[::1]:46815",
            "host[0]",
        ] {
            assert_eq!(
                resolve_host_port(Some(malformed), 46815),
                Err(ProbeError::InvalidBracketedHost),
                "expected InvalidBracketedHost for {malformed:?}"
            );
        }

        assert_eq!(
            resolve_host_port(Some("127.0.0.1:46815"), 46815),
            Err(ProbeError::ResolveFailed)
        );
    }

    #[test]
    fn resolve_host_port_resolves_localhost_loopback_addrs() {
        let addrs = resolve_host_port(Some("localhost"), 46815).expect("localhost resolves");
        assert!(!addrs.is_empty());
        assert!(addrs.iter().all(|addr| addr.port() == 46815));
        assert!(addrs.iter().all(|addr| addr.ip().is_loopback()));
    }

    #[test]
    fn resolve_host_port_rejects_unresolvable_hostname_without_panicking() {
        assert_eq!(
            resolve_host_port(Some("nonexistent.invalid"), 46815),
            Err(ProbeError::ResolveFailed)
        );
    }

    #[test]
    fn probe_addrs_handles_empty_zero_budget_closed_and_listening_sockets() {
        assert_eq!(
            probe_addrs(&[], Duration::from_secs(1)),
            Err(ProbeError::ConnectFailed)
        );

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind ephemeral port");
        let live_addr = listener.local_addr().expect("listener local_addr");

        assert_eq!(
            probe_addrs(&[live_addr], Duration::ZERO),
            Err(ProbeError::ConnectFailed)
        );
        assert_eq!(probe_addrs(&[live_addr], Duration::from_secs(1)), Ok(()));

        let closed_listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind ephemeral port");
        let closed_addr = closed_listener.local_addr().expect("closed local_addr");
        drop(closed_listener);

        assert_eq!(
            probe_addrs(&[closed_addr], Duration::from_secs(1)),
            Err(ProbeError::ConnectFailed)
        );
    }

    #[test]
    fn probe_addrs_falls_back_across_multiple_addresses() {
        let closed_listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind closed candidate");
        let closed_addr = closed_listener.local_addr().expect("closed local_addr");
        drop(closed_listener);

        let live_listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind live candidate");
        let live_addr = live_listener.local_addr().expect("live local_addr");

        assert_eq!(
            probe_addrs(&[closed_addr, live_addr], Duration::from_secs(1)),
            Ok(())
        );
    }

    #[test]
    fn probe_from_inputs_end_to_end_and_env_errors() {
        assert_eq!(
            probe_from_inputs(
                Err(ProbeError::InvalidEnvEncoding),
                Ok(None),
                Duration::from_secs(1)
            ),
            Err(ProbeError::InvalidEnvEncoding)
        );
        assert_eq!(
            probe_from_inputs(
                Ok(None),
                Err(ProbeError::InvalidEnvEncoding),
                Duration::from_secs(1)
            ),
            Err(ProbeError::InvalidEnvEncoding)
        );
        assert_eq!(
            probe_from_inputs(
                Ok(None),
                Ok(Some("not-a-port".to_string())),
                Duration::from_secs(1)
            ),
            Err(ProbeError::InvalidPort)
        );

        let listener_v4 =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind IPv4 loopback listener");
        let port_v4 = listener_v4
            .local_addr()
            .expect("v4 local_addr")
            .port()
            .to_string();

        assert_eq!(
            probe_from_inputs(Ok(None), Ok(Some(port_v4.clone())), Duration::from_secs(1)),
            Ok(())
        );
        assert_eq!(
            probe_from_inputs(
                Ok(Some("localhost".to_string())),
                Ok(Some(port_v4)),
                Duration::from_secs(1)
            ),
            Ok(())
        );

        if let Ok(listener_v6) = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)) {
            let port_v6 = listener_v6
                .local_addr()
                .expect("v6 local_addr")
                .port()
                .to_string();
            assert_eq!(
                probe_from_inputs(
                    Ok(Some("::1".to_string())),
                    Ok(Some(port_v6.clone())),
                    Duration::from_secs(1)
                ),
                Ok(())
            );
            assert_eq!(
                probe_from_inputs(
                    Ok(Some("[::1]".to_string())),
                    Ok(Some(port_v6)),
                    Duration::from_secs(1)
                ),
                Ok(())
            );
        }
    }
}
