/// Minimal TCP health probe for use inside distroless container images.
///
/// Reads BACKEND_STATS_PORT from the environment (default 46815) and attempts
/// a TCP connection to 127.0.0.1:<port>.  Exits 0 on success, 1 on failure.
/// Deliberately uses only std — no crate dependencies.
use std::net::TcpStream;
use std::time::Duration;

fn main() {
    let port: u16 = std::env::var("BACKEND_STATS_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(46815);

    let addr = format!("127.0.0.1:{port}");
    let timeout = Duration::from_secs(2);

    let ok =
        TcpStream::connect_timeout(&addr.parse().expect("valid socket address"), timeout).is_ok();

    std::process::exit(if ok { 0 } else { 1 });
}
