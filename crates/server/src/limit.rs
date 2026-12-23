//! Request rate limits: token buckets per client address and per account.
//!
//! In memory and per instance: behind a load balancer each instance
//! enforces its share (the deployment runs one instance, see
//! `docs/deploy.md`). The table stays bounded under address churn: when it
//! is full, buckets that refilled completely go first, then the least
//! recently used ones, so a flood of new addresses never locks out the
//! addresses already known.
//!
//! IPv6 clients are keyed by their `/64`: one subscriber usually holds a
//! whole `/64`, so keying by full address would hand an attacker 2^64
//! fresh buckets.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::str::FromStr;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// Most keys kept; at this size the table is trimmed.
const MAX_KEYS: usize = 100_000;
/// Share of the table freed by one trim, so trims stay rare under churn.
const EVICT_DIVISOR: usize = 10;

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
    max_keys: usize,
    buckets: Mutex<HashMap<K, Bucket>>,
}

impl<K: Hash + Eq + Copy> Limiter<K> {
    /// Limiter at `rate`.
    #[must_use]
    pub fn new(rate: Rate) -> Self {
        Self::with_capacity(rate, MAX_KEYS)
    }

    /// Limiter at `rate` keeping at most `max_keys` keys (at least 10).
    #[must_use]
    pub fn with_capacity(rate: Rate, max_keys: usize) -> Self {
        Self {
            rate,
            max_keys: max_keys.max(EVICT_DIVISOR),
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

    /// Make room for one key: drop full buckets (they carry no state), and
    /// when that is not enough the least recently used tenth.
    fn trim(&self, buckets: &mut HashMap<K, Bucket>, now: Instant) {
        let capacity = self.capacity();
        buckets.retain(|_, bucket| {
            let mut probe = *bucket;
            self.refill(&mut probe, now);
            probe.milli < capacity
        });
        if buckets.len() < self.max_keys {
            return;
        }
        let mut by_age: Vec<(Instant, K)> = buckets
            .iter()
            .map(|(key, bucket)| (bucket.last, *key))
            .collect();
        let evict = (self.max_keys / EVICT_DIVISOR).max(1);
        if evict < by_age.len() {
            by_age.select_nth_unstable_by_key(evict, |(last, _)| *last);
        }
        for (_, key) in by_age.iter().take(evict) {
            buckets.remove(key);
        }
    }

    /// Take one request for `key`; `false` when its bucket is empty.
    pub fn allow(&self, key: K) -> bool {
        let now = Instant::now();
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if buckets.len() >= self.max_keys && !buckets.contains_key(&key) {
            self.trim(&mut buckets, now);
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

    /// Keys currently kept (tests and metrics).
    #[must_use]
    pub fn len(&self) -> usize {
        self.buckets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether no key is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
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

/// The bucket key of a client address: IPv4 as is, IPv6 by its `/64`
/// (IPv4-mapped IPv6 addresses count as the IPv4 address).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientKey(IpAddr);

impl From<IpAddr> for ClientKey {
    fn from(address: IpAddr) -> Self {
        match address {
            IpAddr::V4(v4) => Self(IpAddr::V4(v4)),
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(
                || {
                    Self(IpAddr::V6(Ipv6Addr::from_bits(
                        v6.to_bits() & !u128::from(u64::MAX),
                    )))
                },
                |v4| Self(IpAddr::V4(v4)),
            ),
        }
    }
}

impl std::fmt::Display for ClientKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Every limiter of the server.
#[derive(Debug)]
pub struct Limits {
    /// Any request, per client address.
    pub address: Limiter<ClientKey>,
    /// Sign-in, refresh and anonymous share previews, per client address.
    pub sensitive: Limiter<ClientKey>,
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

/// An address range (`10.42.0.0/16`, `fd00::/8`, or a single address).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    network: IpAddr,
    prefix: u8,
}

/// A range that does not parse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid address range {0:?}")]
pub struct CidrError(String);

impl FromStr for Cidr {
    type Err = CidrError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let error = || CidrError(text.to_owned());
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (text, None),
        };
        let network: IpAddr = address.trim().parse().map_err(|_| error())?;
        let max = if network.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(prefix) => prefix.trim().parse::<u8>().map_err(|_| error())?,
            None => max,
        };
        if prefix > max {
            return Err(error());
        }
        Ok(Self { network, prefix })
    }
}

impl Cidr {
    /// Whether `address` is in the range (IPv4-mapped IPv6 addresses match
    /// IPv4 ranges).
    #[must_use]
    pub fn contains(&self, address: IpAddr) -> bool {
        let address = match address {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(address, IpAddr::V4),
            IpAddr::V4(_) => address,
        };
        match (self.network, address) {
            (IpAddr::V4(network), IpAddr::V4(address)) => {
                let mask = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);
                network.to_bits() & mask == address.to_bits() & mask
            }
            (IpAddr::V6(network), IpAddr::V6(address)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);
                network.to_bits() & mask == address.to_bits() & mask
            }
            (IpAddr::V4(_), IpAddr::V6(_)) | (IpAddr::V6(_), IpAddr::V4(_)) => false,
        }
    }
}

/// The proxies whose `X-Forwarded-For` entries are believed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies(Vec<Cidr>);

impl From<Vec<Cidr>> for TrustedProxies {
    fn from(ranges: Vec<Cidr>) -> Self {
        Self(ranges)
    }
}

impl TrustedProxies {
    fn trusts(&self, address: IpAddr) -> bool {
        self.0.iter().any(|range| range.contains(address))
    }

    /// The client address of a request from `peer` carrying the
    /// `X-Forwarded-For` header lines `forwarded` (every line, in order).
    ///
    /// The chain is read right to left, as the proxies appended it: each
    /// trusted hop is skipped, and the first address not in a trusted range
    /// is the client. Everything left of it was written by the client
    /// itself and is never believed. Without a trusted peer the header is
    /// ignored.
    #[must_use]
    pub fn client_address<'a>(
        &self,
        peer: IpAddr,
        forwarded: impl IntoIterator<Item = &'a str>,
    ) -> IpAddr {
        if !self.trusts(peer) {
            return peer;
        }
        let entries: Vec<&str> = forwarded
            .into_iter()
            .flat_map(|line| line.split(','))
            .map(str::trim)
            .collect();
        let mut client = peer;
        for entry in entries.iter().rev() {
            let Ok(address) = entry.parse::<IpAddr>() else {
                // A malformed hop: stop at the last address believed.
                return client;
            };
            client = address;
            if !self.trusts(address) {
                return address;
            }
        }
        client
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("address")
    }

    fn proxies(ranges: &[&str]) -> TrustedProxies {
        TrustedProxies::from(
            ranges
                .iter()
                .map(|range| range.parse().expect("range"))
                .collect::<Vec<Cidr>>(),
        )
    }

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
    fn a_flood_of_new_keys_evicts_the_oldest_instead_of_refusing() {
        let limiter = Limiter::with_capacity(
            Rate {
                burst: 2,
                per_minute: 1,
            },
            100,
        );
        // A known key spends its burst: its bucket must be kept.
        assert!(limiter.allow(u32::MAX));
        for key in 0..10_000_u32 {
            assert!(limiter.allow(key), "a new key is never refused");
            assert!(limiter.len() <= 100);
        }
        assert!(limiter.len() <= 100);
    }

    #[test]
    fn ipv6_clients_share_their_slash_64() {
        let a = ClientKey::from(ip("2001:db8:1:2:aaaa::1"));
        let b = ClientKey::from(ip("2001:db8:1:2:ffff::9"));
        let c = ClientKey::from(ip("2001:db8:1:3::1"));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(
            ClientKey::from(ip("::ffff:203.0.113.9")),
            ClientKey::from(ip("203.0.113.9"))
        );
    }

    #[test]
    fn ranges_parse_and_match() {
        let range: Cidr = "10.42.0.0/16".parse().expect("range");
        assert!(range.contains(ip("10.42.7.1")));
        assert!(range.contains(ip("::ffff:10.42.7.1")));
        assert!(!range.contains(ip("10.43.0.1")));
        let single: Cidr = "192.0.2.7".parse().expect("range");
        assert!(single.contains(ip("192.0.2.7")));
        assert!(!single.contains(ip("192.0.2.8")));
        let v6: Cidr = "fd00::/8".parse().expect("range");
        assert!(v6.contains(ip("fd12::1")));
        assert!(!v6.contains(ip("10.0.0.1")));
        let all: Cidr = "0.0.0.0/0".parse().expect("range");
        assert!(all.contains(ip("198.51.100.1")));
        assert!("10.0.0.0/33".parse::<Cidr>().is_err());
        assert!("nonsense".parse::<Cidr>().is_err());
    }

    #[test]
    fn forwarded_chain_is_walked_past_trusted_hops_only() {
        let trusted = proxies(&["10.42.0.0/16"]);
        let proxy = ip("10.42.0.5");
        // Traefik appends the client it saw.
        assert_eq!(
            trusted.client_address(proxy, ["203.0.113.9"]),
            ip("203.0.113.9")
        );
        // A client-forged entry left of the real one is ignored.
        assert_eq!(
            trusted.client_address(proxy, ["1.2.3.4, 203.0.113.9"]),
            ip("203.0.113.9")
        );
        // Two trusted hops (node proxy, Traefik) are skipped.
        assert_eq!(
            trusted.client_address(proxy, ["1.2.3.4, 203.0.113.9, 10.42.0.9"]),
            ip("203.0.113.9")
        );
        // Several header lines form one chain.
        assert_eq!(
            trusted.client_address(proxy, ["9.9.9.9", "203.0.113.9"]),
            ip("203.0.113.9")
        );
        // Not from a trusted peer: the header is not believed.
        assert_eq!(
            trusted.client_address(ip("198.51.100.1"), ["203.0.113.9"]),
            ip("198.51.100.1")
        );
        // Garbage at the end stops at the peer.
        assert_eq!(trusted.client_address(proxy, ["garbage"]), proxy);
        // A chain of trusted hops only: the leftmost one.
        assert_eq!(
            trusted.client_address(proxy, ["10.42.0.8"]),
            ip("10.42.0.8")
        );
        // No header.
        assert_eq!(trusted.client_address(proxy, []), proxy);
    }
}
