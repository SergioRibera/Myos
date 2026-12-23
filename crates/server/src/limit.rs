//! Request rate limits: token buckets per client address and per account.
//!
//! In memory and per instance: behind a load balancer each instance
//! enforces its share. Buckets that refilled completely are dropped when
//! the table grows, so the table stays bounded under address churn.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// Most keys kept before full buckets are dropped.
const MAX_KEYS: usize = 100_000;

/// Size and refill of a bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rate {
    /// Requests allowed in a burst.
    pub burst: u32,
    /// Requests regained per minute.
    pub per_minute: u32,
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    /// Thousandths of a request available.
    milli: u64,
    last: Instant,
}

/// Token buckets keyed by `K`.
#[derive(Debug)]
pub struct Limiter<K> {
    rate: Rate,
    buckets: Mutex<HashMap<K, Bucket>>,
}

impl<K: Hash + Eq + Copy> Limiter<K> {
    /// Limiter at `rate`.
    #[must_use]
    pub fn new(rate: Rate) -> Self {
        Self {
            rate,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn capacity(&self) -> u64 {
        u64::from(self.rate.burst) * 1000
    }

    fn refill(&self, bucket: &mut Bucket, now: Instant) {
        let elapsed_ms = u64::try_from(now.saturating_duration_since(bucket.last).as_millis())
            .unwrap_or(u64::MAX);
        // per_minute requests per 60 000 ms = per_minute / 60 milli-requests per ms.
        let gained = elapsed_ms.saturating_mul(u64::from(self.rate.per_minute)) / 60;
        bucket.milli = bucket.milli.saturating_add(gained).min(self.capacity());
        bucket.last = now;
    }

    /// Take one request for `key`; `false` when its bucket is empty.
    pub fn allow(&self, key: K) -> bool {
        let now = Instant::now();
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if buckets.len() >= MAX_KEYS && !buckets.contains_key(&key) {
            let capacity = self.capacity();
            buckets.retain(|_, bucket| {
                self.refill(bucket, now);
                bucket.milli < capacity
            });
            if buckets.len() >= MAX_KEYS {
                // Under a flood of distinct keys, refuse new ones rather
                // than grow without bound.
                return false;
            }
        }
        let capacity = self.capacity();
        let bucket = buckets.entry(key).or_insert(Bucket {
            milli: capacity,
            last: now,
        });
        self.refill(bucket, now);
        let allowed = bucket.milli >= 1000;
        if allowed {
            bucket.milli -= 1000;
        }
        drop(buckets);
        allowed
    }
}

/// Rates of every limiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rates {
    /// Any request, per client address.
    pub address: Rate,
    /// Sign-in, refresh and anonymous share previews, per client address.
    pub sensitive: Rate,
    /// Authenticated requests, per account.
    pub account: Rate,
    /// Invitation codes typed, per account (a short code must not be
    /// guessed by trying many).
    pub codes: Rate,
}

impl Default for Rates {
    fn default() -> Self {
        Self {
            address: Rate {
                burst: 240,
                per_minute: 600,
            },
            sensitive: Rate {
                burst: 20,
                per_minute: 10,
            },
            account: Rate {
                burst: 300,
                per_minute: 600,
            },
            codes: Rate {
                burst: 10,
                per_minute: 5,
            },
        }
    }
}

/// Every limiter of the server.
#[derive(Debug)]
pub struct Limits {
    /// Any request, per client address.
    pub address: Limiter<IpAddr>,
    /// Sign-in, refresh and anonymous share previews, per client address.
    pub sensitive: Limiter<IpAddr>,
    /// Authenticated requests, per account.
    pub account: Limiter<uuid::Uuid>,
    /// Invitation codes typed, per account.
    pub codes: Limiter<uuid::Uuid>,
}

impl From<Rates> for Limits {
    fn from(rates: Rates) -> Self {
        Self {
            address: Limiter::new(rates.address),
            sensitive: Limiter::new(rates.sensitive),
            account: Limiter::new(rates.account),
            codes: Limiter::new(rates.codes),
        }
    }
}

/// The client address of a request: the peer, or, when the peer is a
/// trusted proxy, the last address of `X-Forwarded-For` it appended.
#[must_use]
pub fn client_address(peer: IpAddr, forwarded: Option<&str>, trusted: &[IpAddr]) -> IpAddr {
    if !trusted.contains(&peer) {
        return peer;
    }
    forwarded
        .and_then(|header| header.rsplit(',').next())
        .and_then(|last| last.trim().parse().ok())
        .unwrap_or(peer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_then_refuses_per_key() {
        let limiter = Limiter::new(Rate {
            burst: 3,
            per_minute: 1,
        });
        assert!((0..3).all(|_| limiter.allow(1_u8)));
        assert!(!limiter.allow(1));
        assert!(limiter.allow(2), "other keys keep their own bucket");
    }

    #[test]
    fn forwarded_address_only_from_trusted_proxies() {
        let proxy: IpAddr = "10.0.0.1".parse().expect("address");
        let client: IpAddr = "203.0.113.9".parse().expect("address");
        let header = Some("198.51.100.1, 203.0.113.9");
        assert_eq!(client_address(proxy, header, &[proxy]), client);
        assert_eq!(client_address(client, header, &[proxy]), client);
        assert_eq!(client_address(proxy, Some("garbage"), &[proxy]), proxy);
    }
}
