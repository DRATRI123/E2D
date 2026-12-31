//! Limits how often one address may ask, so nobody can try passwords or codes in bulk.
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// Addresses that are remembered at one time.
const REMEMBER: usize = 50_000;

pub struct Limiter {
    /// Requests in one go, and how many come back in a second.
    burst: f64,
    per_second: f64,
    seen: Mutex<HashMap<IpAddr, (f64, Instant)>>,
}

/// IPv6 callers own a whole /64, so that counts as one.
fn group(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let mut s = v6.segments();
            s[4..].fill(0);
            IpAddr::from(s)
        }
        v4 => v4,
    }
}

impl Limiter {
    pub fn new(burst: u32, per_minute: u32) -> Self {
        Self {
            burst: burst.into(),
            per_second: f64::from(per_minute) / 60.0,
            seen: Mutex::default(),
        }
    }

    pub fn allows(&self, ip: IpAddr) -> bool {
        self.allows_at(ip, Instant::now())
    }

    fn allows_at(&self, ip: IpAddr, now: Instant) -> bool {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let left = |(left, at): (f64, Instant)| {
            (left + now.duration_since(at).as_secs_f64() * self.per_second).min(self.burst)
        };
        if seen.len() >= REMEMBER {
            seen.retain(|_, v| left(*v) < self.burst);
        }
        let entry = seen.entry(group(ip)).or_insert((self.burst, now));
        let have = left(*entry);
        let ok = have >= 1.0;
        *entry = (if ok { have - 1.0 } else { have }, now);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_burst_then_slowly() {
        let (l, start) = (Limiter::new(3, 6), Instant::now());
        let (a, b): (IpAddr, IpAddr) = ("10.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap());
        assert_eq!(
            [0; 4].map(|_| l.allows_at(a, start)),
            [true, true, true, false]
        );
        assert!(l.allows_at(b, start));
        assert!(!l.allows_at(a, start + Duration::from_secs(9)));
        assert!(l.allows_at(a, start + Duration::from_secs(10)));
        let (x, y) = (
            "2001:db8::1".parse().unwrap(),
            "2001:db8::ffff".parse().unwrap(),
        );
        assert!([x, y, x].into_iter().all(|ip| l.allows_at(ip, start)));
        assert!(!l.allows_at(y, start));
    }
}
