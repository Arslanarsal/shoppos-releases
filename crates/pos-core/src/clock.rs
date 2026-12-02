use std::net::UdpSocket;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const NTP_TO_UNIX: f64 = 2_208_988_800.0;

pub fn parse_ntp_reply(buf: &[u8]) -> Option<f64> {
    if buf.len() < 48 {
        return None;
    }
    let secs = u32::from_be_bytes([buf[40], buf[41], buf[42], buf[43]]) as f64;
    let frac = u32::from_be_bytes([buf[44], buf[45], buf[46], buf[47]]) as f64 / 4_294_967_296.0;
    if secs == 0.0 {
        return None;
    }
    Some(secs + frac - NTP_TO_UNIX)
}

fn now_unix() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn ask(server: &str) -> Option<f64> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    sock.set_write_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut req = [0u8; 48];
    req[0] = 0x1B;
    let sent_at = now_unix();
    sock.send_to(&req, (server, 123)).ok()?;
    let mut buf = [0u8; 64];
    let (n, _) = sock.recv_from(&mut buf).ok()?;
    let got_at = now_unix();
    let server_time = parse_ntp_reply(&buf[..n])?;
    Some(server_time - (sent_at + got_at) / 2.0)
}

pub fn internet_offset_seconds() -> Option<i64> {
    for s in ["time.windows.com", "time.google.com", "pool.ntp.org", "time.cloudflare.com"] {
        if let Some(off) = ask(s) {
            return Some(off.round() as i64);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_time_from_an_ntp_reply() {
        let mut b = [0u8; 48];
        let unix: u64 = 1_796_000_000;
        let ntp = unix + 2_208_988_800;
        b[40..44].copy_from_slice(&(ntp as u32).to_be_bytes());
        b[44..48].copy_from_slice(&(1u32 << 31).to_be_bytes());
        let t = parse_ntp_reply(&b).unwrap();
        assert!((t - (unix as f64 + 0.5)).abs() < 1e-6);
        assert!(parse_ntp_reply(&[0u8; 20]).is_none());
        assert!(parse_ntp_reply(&[0u8; 48]).is_none());
    }

    #[test]
    #[ignore]
    fn live_offset() {
        println!("OFFSET={:?}", internet_offset_seconds());
    }
}
