use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use tokio::net::UdpSocket;
use tokio::sync::{Mutex, RwLock};

use crate::models::{now_iso, ObservedHostUpsert, StoreApi};

const IP_CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const IP_CACHE_MAX_ENTRIES: usize = 4096;

/// Network telemetry extracted synchronously from incoming HTTP headers and TCP socket peer.
#[derive(Debug, Clone)]
pub struct ExtractedClientInfo {
    pub ip: String,
    pub ip_addr: Option<IpAddr>,
    pub request_host: String,
    pub country: String,
    pub header_asn: Option<u32>,
    pub user_agent: String,
}

/// Resolved client network identity including cached/enriched hostname and ASN metadata.
#[derive(Debug, Clone, Default)]
pub struct ResolvedClientNet {
    pub ip: String,
    pub ip_addr: Option<IpAddr>,
    pub hostname: String,
    pub asn: Option<u32>,
    pub as_name: String,
    pub country: String,
}

#[derive(Debug, Clone)]
struct CachedIpIntel {
    hostname: String,
    asn: Option<u32>,
    as_name: String,
    country: String,
    resolved_at: Instant,
}

/// Bounded in-memory cache and async resolver for reverse DNS hostnames and client ASNs.
pub struct IpEnricher {
    http_client: reqwest::Client,
    asn_lookup_enabled: bool,
    asn_lookup_url: String,
    cache: RwLock<HashMap<IpAddr, CachedIpIntel>>,
    in_flight: Mutex<HashSet<IpAddr>>,
}

impl IpEnricher {
    /// Create a new IP enricher. When `asn_lookup_enabled` is false (e.g. unit tests),
    /// external DNS/HTTP lookups are skipped while loopback/private/header metadata still works.
    pub fn new(
        http_client: reqwest::Client,
        asn_lookup_enabled: bool,
        asn_lookup_url: String,
    ) -> Self {
        Self {
            http_client,
            asn_lookup_enabled,
            asn_lookup_url,
            cache: RwLock::new(HashMap::new()),
            in_flight: Mutex::new(HashSet::new()),
        }
    }

    /// Resolve immediate/cached metadata without waiting on network I/O.
    pub async fn resolve_quick(&self, info: &ExtractedClientInfo) -> ResolvedClientNet {
        let mut out = ResolvedClientNet {
            ip: info.ip.clone(),
            ip_addr: info.ip_addr,
            hostname: info.request_host.clone(),
            asn: info.header_asn,
            as_name: String::new(),
            country: info.country.clone(),
        };

        let Some(ip) = info.ip_addr else {
            return out;
        };

        if let Some(local) = classify_non_public_ip(ip) {
            if !local.hostname.is_empty() {
                out.hostname = local.hostname;
            }
            if out.asn.is_none() {
                out.asn = local.asn;
            }
            out.as_name = local.as_name;
            return out;
        }

        let guard = self.cache.read().await;
        if let Some(entry) = guard.get(&ip) {
            if entry.resolved_at.elapsed() < IP_CACHE_TTL {
                if !entry.hostname.is_empty() {
                    out.hostname = entry.hostname.clone();
                }
                if out.asn.is_none() {
                    out.asn = entry.asn;
                }
                if !entry.as_name.is_empty() {
                    out.as_name = entry.as_name.clone();
                }
                if out.country.is_empty() {
                    out.country = entry.country.clone();
                }
            }
        }
        out
    }

    /// Resolve network intelligence for policy decisions (e.g. `allowed_asns`).
    /// Awaits a bounded lookup on cache miss if external lookup is enabled.
    pub async fn resolve_for_policy(&self, info: &ExtractedClientInfo) -> ResolvedClientNet {
        let quick = self.resolve_quick(info).await;
        if quick.asn.is_some() || !self.asn_lookup_enabled {
            return quick;
        }
        let Some(ip) = info.ip_addr else {
            return quick;
        };
        if classify_non_public_ip(ip).is_some() {
            return quick;
        }

        let intel = self.lookup_and_cache(ip).await;
        merge_resolved(info, intel)
    }

    /// Resolve asynchronously if needed (when uncached) and record/update `observed_hosts`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_record_host(
        self: &Arc<Self>,
        store: Arc<dyn StoreApi>,
        info: ExtractedClientInfo,
        role: &'static str,
        bot_id: Option<i64>,
        virtual_token_id: Option<i64>,
        method: String,
        target: String,
        blocked: bool,
    ) {
        let enricher = Arc::clone(self);
        tokio::spawn(async move {
            let resolved = if let Some(ip) = info.ip_addr {
                if enricher.asn_lookup_enabled && classify_non_public_ip(ip).is_none() {
                    let cached = enricher.resolve_quick(&info).await;
                    if cached.asn.is_none() && cached.as_name.is_empty() {
                        let intel = enricher.lookup_and_cache(ip).await;
                        merge_resolved(&info, intel)
                    } else {
                        cached
                    }
                } else {
                    enricher.resolve_quick(&info).await
                }
            } else {
                enricher.resolve_quick(&info).await
            };

            let host_or_req = if !resolved.hostname.is_empty() {
                resolved.hostname
            } else {
                info.request_host
            };

            if let Err(err) = store
                .upsert_observed_host(ObservedHostUpsert {
                    ip: resolved.ip,
                    hostname: host_or_req,
                    asn: resolved.asn,
                    as_name: resolved.as_name,
                    country: resolved.country,
                    role: role.to_string(),
                    bot_id,
                    virtual_token_id,
                    method,
                    target,
                    blocked,
                    seen_at: now_iso(),
                })
                .await
            {
                tracing::debug!(error = %err, "Failed to upsert observed host");
            }
        });
    }

    async fn lookup_and_cache(&self, ip: IpAddr) -> CachedIpIntel {
        {
            let guard = self.cache.read().await;
            if let Some(hit) = guard.get(&ip) {
                if hit.resolved_at.elapsed() < IP_CACHE_TTL {
                    return hit.clone();
                }
            }
        }

        // Prevent thundering herd on simultaneous requests from the same new IP.
        {
            let mut inflight = self.in_flight.lock().await;
            if !inflight.insert(ip) {
                drop(inflight);
                tokio::time::sleep(Duration::from_millis(80)).await;
                let guard = self.cache.read().await;
                if let Some(hit) = guard.get(&ip) {
                    return hit.clone();
                }
                return CachedIpIntel {
                    hostname: String::new(),
                    asn: None,
                    as_name: String::new(),
                    country: String::new(),
                    resolved_at: Instant::now(),
                };
            }
        }

        let (ptr_res, asn_res) = tokio::join!(
            lookup_ptr_hostname(ip),
            lookup_asn_http(&self.http_client, &self.asn_lookup_url, ip)
        );

        let intel = CachedIpIntel {
            hostname: ptr_res.unwrap_or_default(),
            asn: asn_res.0,
            as_name: asn_res.1,
            country: asn_res.2,
            resolved_at: Instant::now(),
        };

        {
            let mut guard = self.cache.write().await;
            if guard.len() >= IP_CACHE_MAX_ENTRIES && !guard.contains_key(&ip) {
                if let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, v)| v.resolved_at)
                    .map(|(k, _)| *k)
                {
                    guard.remove(&oldest_key);
                }
            }
            guard.insert(ip, intel.clone());
        }

        {
            let mut inflight = self.in_flight.lock().await;
            inflight.remove(&ip);
        }

        intel
    }
}

fn merge_resolved(info: &ExtractedClientInfo, intel: CachedIpIntel) -> ResolvedClientNet {
    ResolvedClientNet {
        ip: info.ip.clone(),
        ip_addr: info.ip_addr,
        hostname: if !intel.hostname.is_empty() {
            intel.hostname
        } else {
            info.request_host.clone()
        },
        asn: info.header_asn.or(intel.asn),
        as_name: intel.as_name,
        country: if !info.country.is_empty() {
            info.country.clone()
        } else {
            intel.country
        },
    }
}

fn classify_non_public_ip(ip: IpAddr) -> Option<CachedIpIntel> {
    if ip.is_loopback() {
        return Some(CachedIpIntel {
            hostname: "localhost".to_string(),
            asn: None,
            as_name: "Loopback".to_string(),
            country: String::new(),
            resolved_at: Instant::now(),
        });
    }

    let is_private = match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_unspecified(),
        IpAddr::V6(v6) => v6.is_unique_local() || v6.is_unicast_link_local() || v6.is_unspecified(),
    };
    if is_private {
        return Some(CachedIpIntel {
            hostname: String::new(),
            asn: None,
            as_name: "Private Network".to_string(),
            country: String::new(),
            resolved_at: Instant::now(),
        });
    }
    None
}

/// Extract real client IP and metadata with Cloudflare/reverse-proxy header precedence
/// when `trust_proxy` is enabled.
pub fn extract_client_info(
    headers: &HeaderMap,
    peer: Option<IpAddr>,
    trust_proxy: bool,
) -> ExtractedClientInfo {
    let resolved_ip: Option<IpAddr> = if trust_proxy {
        parse_ip_header(headers, "CF-Connecting-IP")
            .or_else(|| parse_ip_header(headers, "True-Client-IP"))
            .or_else(|| parse_xff_header(headers))
            .or_else(|| parse_ip_header(headers, "X-Real-IP"))
            .or(peer)
    } else {
        peer
    };

    let ip = resolved_ip
        .map(|addr| addr.to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let request_host = if trust_proxy {
        header_str(headers, "X-Forwarded-Host")
            .or_else(|| header_str(headers, "Host"))
            .unwrap_or_default()
    } else {
        header_str(headers, "Host").unwrap_or_default()
    };

    let country = if trust_proxy {
        header_str(headers, "CF-IPCountry")
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| c != "XX" && c != "T1")
            .unwrap_or_default()
    } else {
        String::new()
    };

    let header_asn = if trust_proxy {
        ["CF-IPASN", "CF-ASN", "X-Client-ASN", "X-ASN"]
            .iter()
            .find_map(|name| header_str(headers, name).and_then(|v| parse_asn_str(&v)))
    } else {
        None
    };

    let user_agent = header_str(headers, "User-Agent")
        .map(|ua| ua.chars().take(120).collect())
        .unwrap_or_default();

    ExtractedClientInfo {
        ip,
        ip_addr: resolved_ip,
        request_host,
        country,
        header_asn,
        user_agent,
    }
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn parse_ip_header(headers: &HeaderMap, name: &str) -> Option<IpAddr> {
    header_str(headers, name)?.parse::<IpAddr>().ok()
}

fn parse_xff_header(headers: &HeaderMap) -> Option<IpAddr> {
    let raw = header_str(headers, "X-Forwarded-For")?;
    raw.split(',')
        .map(str::trim)
        .find_map(|part| part.parse::<IpAddr>().ok())
}

pub fn parse_asn_str(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("AS")
        .or_else(|| trimmed.strip_prefix("as"))
        .unwrap_or(trimmed);
    stripped.trim().parse::<u32>().ok().filter(|&n| n > 0)
}

/// Check whether `client_ip` matches any exact IP or CIDR block in `allowed`.
/// An empty allowlist allows all callers.
pub fn matches_allowed_ips(allowed: &[String], client_ip: Option<IpAddr>) -> bool {
    if allowed.is_empty() {
        return true;
    }
    let Some(ip) = client_ip else {
        return false;
    };

    allowed
        .iter()
        .any(|entry| ip_matches_pattern(ip, entry.trim()))
}

pub fn ip_matches_pattern(ip: IpAddr, pattern: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }

    if let Some((net_str, prefix_str)) = pattern.split_once('/') {
        let Ok(net_ip) = net_str.trim().parse::<IpAddr>() else {
            return false;
        };
        let Ok(prefix) = prefix_str.trim().parse::<u32>() else {
            return false;
        };
        return match (ip, net_ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) if prefix <= 32 => {
                let mask: u32 = if prefix == 0 {
                    0
                } else {
                    !0u32 << (32 - prefix)
                };
                (u32::from(a) & mask) == (u32::from(b) & mask)
            }
            (IpAddr::V6(a), IpAddr::V6(b)) if prefix <= 128 => {
                let mask: u128 = if prefix == 0 {
                    0
                } else {
                    !0u128 << (128 - prefix)
                };
                (u128::from(a) & mask) == (u128::from(b) & mask)
            }
            _ => false,
        };
    }

    match pattern.parse::<IpAddr>() {
        Ok(exact) => ip == exact,
        Err(_) => false,
    }
}

async fn lookup_asn_http(
    client: &reqwest::Client,
    url_template: &str,
    ip: IpAddr,
) -> (Option<u32>, String, String) {
    let url = if url_template.contains("{ip}") {
        url_template.replace("{ip}", &ip.to_string())
    } else {
        format!("{}/{}", url_template.trim_end_matches('/'), ip)
    };

    let Ok(resp) = client
        .get(&url)
        .timeout(Duration::from_millis(1200))
        .send()
        .await
    else {
        return (None, String::new(), String::new());
    };
    if !resp.status().is_success() {
        return (None, String::new(), String::new());
    }
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return (None, String::new(), String::new());
    };

    // Supports iptoasn.com (`as_number`, `as_description`, `as_country_code`)
    // and common GeoIP APIs (`asn`, `org`, `country`).
    let asn = json
        .get("as_number")
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n > 0)
        .or_else(|| {
            json.get("asn").and_then(|v| {
                v.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .or_else(|| v.as_str().and_then(parse_asn_str))
            })
        });

    let as_name = json
        .get("as_description")
        .or_else(|| json.get("as_name"))
        .or_else(|| json.get("org"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(96)
        .collect();

    let country = json
        .get("as_country_code")
        .or_else(|| json.get("country_code"))
        .or_else(|| json.get("country"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or_default();

    (asn, as_name, country)
}

async fn lookup_ptr_hostname(ip: IpAddr) -> Option<String> {
    let ns = first_system_nameserver()?;
    let arpa = format_ptr_name(ip);
    let query = build_ptr_dns_query(&arpa, 0x4D42);

    let bind_addr = if ns.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
    let sock = UdpSocket::bind(bind_addr).await.ok()?;
    sock.connect(SocketAddr::new(ns, 53)).await.ok()?;
    sock.send(&query).await.ok()?;

    let mut buf = [0u8; 512];
    let n = tokio::time::timeout(Duration::from_millis(600), sock.recv(&mut buf))
        .await
        .ok()?
        .ok()?;
    parse_ptr_dns_response(&buf[..n])
}

fn first_system_nameserver() -> Option<IpAddr> {
    let contents = std::fs::read_to_string("/etc/resolv.conf").ok()?;
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        if parts.next() == Some("nameserver") {
            if let Some(ip_str) = parts.next() {
                if let Ok(ip) = ip_str.parse::<IpAddr>() {
                    return Some(ip);
                }
            }
        }
    }
    None
}

fn format_ptr_name(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa")
        }
        IpAddr::V6(v6) => {
            let bytes = v6.octets();
            let mut parts = Vec::with_capacity(34);
            for &byte in bytes.iter().rev() {
                parts.push(format!("{:x}", byte & 0x0f));
                parts.push(format!("{:x}", (byte >> 4) & 0x0f));
            }
            parts.push("ip6".to_string());
            parts.push("arpa".to_string());
            parts.join(".")
        }
    }
}

fn build_ptr_dns_query(qname: &str, id: u16) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // standard query, recursion desired
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());

    for label in qname.split('.').filter(|s| !s.is_empty()) {
        let bytes = label.as_bytes();
        let len = bytes.len().min(63);
        pkt.push(len as u8);
        pkt.extend_from_slice(&bytes[..len]);
    }
    pkt.push(0);
    pkt.extend_from_slice(&12u16.to_be_bytes()); // QTYPE PTR
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS IN
    pkt
}

fn parse_ptr_dns_response(pkt: &[u8]) -> Option<String> {
    if pkt.len() < 12 {
        return None;
    }
    let rcode = pkt[3] & 0x0F;
    if rcode != 0 {
        return None;
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]);
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]);
    if ancount == 0 {
        return None;
    }

    let mut pos = 12usize;
    for _ in 0..qdcount {
        pos = skip_dns_name(pkt, pos)?;
        pos = pos.checked_add(4)?;
        if pos > pkt.len() {
            return None;
        }
    }

    for _ in 0..ancount {
        pos = skip_dns_name(pkt, pos)?;
        if pos + 10 > pkt.len() {
            return None;
        }
        let rtype = u16::from_be_bytes([pkt[pos], pkt[pos + 1]]);
        let rdlength = u16::from_be_bytes([pkt[pos + 8], pkt[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlength > pkt.len() {
            return None;
        }
        if rtype == 12 {
            let name = read_dns_name(pkt, pos)?;
            if !name.is_empty() {
                return Some(name);
            }
        }
        pos += rdlength;
    }

    None
}

fn skip_dns_name(pkt: &[u8], mut pos: usize) -> Option<usize> {
    let mut steps = 0usize;
    while pos < pkt.len() && steps < 64 {
        steps += 1;
        let len = pkt[pos];
        if len == 0 {
            return Some(pos + 1);
        }
        if (len & 0xC0) == 0xC0 {
            return if pos + 1 < pkt.len() {
                Some(pos + 2)
            } else {
                None
            };
        }
        pos = pos.checked_add(1 + len as usize)?;
    }
    None
}

fn read_dns_name(pkt: &[u8], mut pos: usize) -> Option<String> {
    let mut labels = Vec::new();
    let mut jumps = 0usize;
    loop {
        if pos >= pkt.len() || jumps > 16 {
            return None;
        }
        let len = pkt[pos];
        if len == 0 {
            break;
        }
        if (len & 0xC0) == 0xC0 {
            if pos + 1 >= pkt.len() {
                return None;
            }
            let offset = (((len & 0x3F) as usize) << 8) | (pkt[pos + 1] as usize);
            pos = offset;
            jumps += 1;
            continue;
        }
        pos += 1;
        let end = pos + (len as usize);
        if end > pkt.len() {
            return None;
        }
        let label = String::from_utf8_lossy(&pkt[pos..end]).to_string();
        labels.push(label);
        pos = end;
    }
    Some(labels.join("."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn test_cloudflare_and_proxy_ip_extraction() {
        let peer: IpAddr = "172.17.0.5".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "CF-Connecting-IP",
            HeaderValue::from_static("198.51.100.42"),
        );
        headers.insert(
            "X-Forwarded-For",
            HeaderValue::from_static("203.0.113.9, 172.17.0.5"),
        );
        headers.insert("CF-IPCountry", HeaderValue::from_static("de"));
        headers.insert("CF-ASN", HeaderValue::from_static("AS13335"));
        headers.insert("Host", HeaderValue::from_static("bot.example.com"));

        let trusted = extract_client_info(&headers, Some(peer), true);
        assert_eq!(trusted.ip, "198.51.100.42");
        assert_eq!(trusted.country, "DE");
        assert_eq!(trusted.header_asn, Some(13335));
        assert_eq!(trusted.request_host, "bot.example.com");

        // Untrusted proxy must ignore client-supplied headers and use peer socket IP.
        let untrusted = extract_client_info(&headers, Some(peer), false);
        assert_eq!(untrusted.ip, "172.17.0.5");
        assert_eq!(untrusted.header_asn, None);
        assert_eq!(untrusted.country, "");
    }

    #[test]
    fn test_cidr_and_exact_ip_matching() {
        let allowed = vec![
            "203.0.113.0/24".to_string(),
            "10.0.0.5".to_string(),
            "2001:db8:abcd::/48".to_string(),
        ];

        assert!(matches_allowed_ips(
            &allowed,
            Some("203.0.113.99".parse().unwrap())
        ));
        assert!(matches_allowed_ips(
            &allowed,
            Some("10.0.0.5".parse().unwrap())
        ));
        assert!(matches_allowed_ips(
            &allowed,
            Some("2001:db8:abcd:0012::1".parse().unwrap())
        ));
        assert!(!matches_allowed_ips(
            &allowed,
            Some("10.0.0.6".parse().unwrap())
        ));
        assert!(!matches_allowed_ips(
            &allowed,
            Some("2001:db8:ffff::1".parse().unwrap())
        ));
        assert!(matches_allowed_ips(&[], None));
        assert!(!matches_allowed_ips(&allowed, None));
    }
}
