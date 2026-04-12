/// Minimal TCP health probe for use inside distroless container images.
///
/// Reads HEALTH_PROBE_HOST (default 127.0.0.1) and BACKEND_STATS_PORT
/// (default 46815) from the environment and attempts a TCP connection.
/// Exits 0 on success, 1 on failure.
/// Deliberately uses only std — no crate dependencies.
use std::net::TcpStream;
use std::time::Duration;

fn main() {
    let host = std::env::var("HEALTH_PROBE_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());

    let port: u16 = std::env::var("BACKEND_STATS_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(46815);

    let addr = format!("{host}:{port}");
    let timeout = Duration::from_secs(2);

    let ok =
        TcpStream::connect_timeout(&addr.parse().expect("valid socket address"), timeout).is_ok();

    std::process::exit(if ok { 0 } else { 1 });
}
