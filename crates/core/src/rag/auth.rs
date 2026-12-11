use super::db::RegistryDb;
use super::types::{AuthKeyInfo, KeyMode, LibraryBindingInfo, PermMask};
use crate::error::{CoreError, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;
use uuid::Uuid;

pub const AUTH_SCHEME: &str = "AM1";
pub const MAX_CLOCK_SKEW_SECS: i64 = 60;
pub const NONCE_TTL_SECS: i64 = 180;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalKeyFile {
    pub key_id: String,
    pub label: String,
    pub key_mode: KeyMode,
    pub allowed_platforms: Vec<String>,
    pub pkcs8_b64: String,
    pub public_key_b64: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedKeyBundle {
    pub key_info: AuthKeyInfo,
    pub private_key_pkcs8_b64: String,
    pub key_file_path: Option<String>,
}

pub fn generate_ed25519_keypair(
    label: &str,
    key_mode: KeyMode,
    allowed_platforms: Vec<String>,
    max_perm_mask: PermMask,
    allow_lan: bool,
    expires_at: Option<i64>,
    now: i64,
) -> Result<GeneratedKeyBundle> {
    if allowed_platforms.is_empty() {
        return Err(CoreError::invalid_input("At least one platform is required"));
    }
    if key_mode == KeyMode::PerPlatform && allowed_platforms.len() != 1 {
        return Err(CoreError::invalid_input(
            "A per-platform key requires exactly one platform",
        ));
    }

    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| CoreError::internal("Could not generate Ed25519 key"))?;
    let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| CoreError::internal("Could not load generated Ed25519 key"))?;
    let key_id = format!("amk_{}", &Uuid::new_v4().simple().to_string()[..12]);

    Ok(GeneratedKeyBundle {
        key_info: AuthKeyInfo {
            key_id,
            label: label.to_owned(),
            key_mode,
            public_key_b64: STANDARD.encode(key_pair.public_key().as_ref()),
            allowed_platforms,
            max_perm_mask,
            allow_lan,
            created_at: now,
            expires_at,
            revoked_at: None,
        },
        private_key_pkcs8_b64: STANDARD.encode(pkcs8.as_ref()),
        key_file_path: None,
    })
}

pub fn save_local_key_file(keys_dir: &Path, bundle: &GeneratedKeyBundle) -> Result<PathBuf> {
    let key = &bundle.key_info;
    if !valid_key_id(&key.key_id) {
        return Err(CoreError::invalid_input("Invalid key ID"));
    }

    let local_key = LocalKeyFile {
        key_id: key.key_id.clone(),
        label: key.label.clone(),
        key_mode: key.key_mode,
        allowed_platforms: key.allowed_platforms.clone(),
        pkcs8_b64: bundle.private_key_pkcs8_b64.clone(),
        public_key_b64: key.public_key_b64.clone(),
        created_at: key.created_at,
    };
    let data = serde_json::to_vec_pretty(&local_key)?;
    fs::create_dir_all(keys_dir)?;
    let path = keys_dir.join(format!("{}.json", key.key_id));
    let temp_path = keys_dir.join(format!(".{}.tmp", Uuid::new_v4().simple()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options.open(&temp_path)?;
    let written = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = written.and_then(|_| fs::rename(&temp_path, &path)) {
        let _ = fs::remove_file(&temp_path);
        return Err(error.into());
    }
    Ok(path)
}

pub fn load_local_key_file(path: &Path) -> Result<LocalKeyFile> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn canonical_string(
    method: &str,
    path_and_query: &str,
    platform: &str,
    timestamp: i64,
    nonce: &str,
    body: &[u8],
) -> String {
    let method = method.to_ascii_uppercase();
    let body_hash = hex::encode(Sha256::digest(body));
    format!("{AUTH_SCHEME}\n{method}\n{path_and_query}\n{platform}\n{timestamp}\n{nonce}\n{body_hash}")
}

#[derive(Debug, Clone)]
pub struct SignedHeaders {
    pub authorization: String,
    pub platform: String,
    pub timestamp: String,
    pub nonce: String,
}

pub fn sign_request(
    key_id: &str,
    pkcs8_b64: &str,
    method: &str,
    path_and_query: &str,
    platform: &str,
    timestamp: i64,
    nonce: &str,
    body: &[u8],
) -> Result<SignedHeaders> {
    if !valid_key_id(key_id) {
        return Err(CoreError::invalid_input("Invalid key ID"));
    }
    if !valid_platform(platform) || !valid_nonce(nonce) || has_line_break(method) || has_line_break(path_and_query) {
        return Err(CoreError::invalid_input("Invalid AM1 signing fields"));
    }
    let pkcs8 = STANDARD
        .decode(pkcs8_b64)
        .map_err(|_| CoreError::invalid_input("Invalid Ed25519 private key encoding"))?;
    let key_pair = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| CoreError::invalid_input("Invalid Ed25519 PKCS#8 private key"))?;
    let message = canonical_string(method, path_and_query, platform, timestamp, nonce, body);
    let signature = STANDARD.encode(key_pair.sign(message.as_bytes()).as_ref());

    Ok(SignedHeaders {
        authorization: format!("{AUTH_SCHEME} key_id={key_id},sig={signature}"),
        platform: platform.to_owned(),
        timestamp: timestamp.to_string(),
        nonce: nonce.to_owned(),
    })
}

pub fn parse_authorization_header(header: &str) -> Result<(String, String)> {
    let invalid = || CoreError::new("UNAUTHORIZED", "Invalid AM1 Authorization header");
    if has_line_break(header) {
        return Err(invalid());
    }
    let trim_space = |c| matches!(c, ' ' | '\t');
    let (scheme, parameters) = header.trim_matches(trim_space).split_once(trim_space).ok_or_else(invalid)?;
    if scheme != AUTH_SCHEME {
        return Err(invalid());
    }

    let mut key_id = None;
    let mut signature = None;
    for parameter in parameters.split(',') {
        let (name, value) = parameter.split_once('=').ok_or_else(invalid)?;
        let value = value.trim_matches(trim_space);
        match name.trim_matches(trim_space) {
            "key_id" if key_id.is_none() && valid_key_id(value) => key_id = Some(value),
            "sig" if signature.is_none() && !value.is_empty() && value.bytes().all(|b| b.is_ascii_graphic()) => {
                signature = Some(value);
            }
            _ => return Err(invalid()),
        }
    }
    Ok((key_id.ok_or_else(invalid)?.to_owned(), signature.ok_or_else(invalid)?.to_owned()))
}

pub fn verify_signature_bytes(public_key_b64: &str, message: &[u8], sig_b64: &str) -> Result<()> {
    let invalid = || CoreError::new("INVALID_SIGNATURE", "Invalid Ed25519 signature or public key");
    let pk_bytes = STANDARD.decode(public_key_b64).map_err(|_| invalid())?;
    let sig_bytes = STANDARD.decode(sig_b64).map_err(|_| invalid())?;
    UnparsedPublicKey::new(&ED25519, &pk_bytes)
        .verify(message, &sig_bytes)
        .map_err(|_| invalid())
}

fn valid_key_id(key_id: &str) -> bool {
    !key_id.is_empty() && key_id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn valid_platform(platform: &str) -> bool {
    !platform.trim().is_empty() && !platform.chars().any(char::is_control)
}

fn valid_nonce(nonce: &str) -> bool {
    (8..=128).contains(&nonce.len()) && nonce.bytes().all(|b| b.is_ascii_graphic())
}

fn has_line_break(value: &str) -> bool {
    value.contains(['\r', '\n'])
}

#[derive(Debug, Clone)]
pub struct AuthRequestMeta<'a> {
    pub method: &'a str,
    pub path_and_query: &'a str,
    pub authorization: Option<&'a str>,
    pub platform_header: Option<&'a str>,
    pub timestamp_header: Option<&'a str>,
    pub nonce_header: Option<&'a str>,
    pub host_header: Option<&'a str>,
    pub origin_header: Option<&'a str>,
    pub remote_ip: IpAddr,
    pub body: &'a [u8],
}

#[derive(Debug, Clone)]
pub struct VerifiedCaller {
    pub key_id: String,
    pub platform_id: String,
    pub key_max_perm_mask: PermMask,
    pub is_lan_request: bool,
}

pub fn verify_host_and_origin(host: Option<&str>, origin: Option<&str>, lan_enabled: bool) -> Result<()> {
    if let Some(origin) = origin {
        let valid = origin.split_once("://").is_some_and(|(scheme, authority)| {
            let https = scheme.eq_ignore_ascii_case("https");
            (https || scheme.eq_ignore_ascii_case("http"))
                && authority_host(authority).is_some_and(|name| {
                    lan_enabled || (is_local_host(name) && (name != "[::1]" || !https))
                })
        });
        if !valid {
            return Err(CoreError::new("FORBIDDEN_ORIGIN", "Origin is not allowed"));
        }
    }
    if !lan_enabled && host.is_some_and(|host| {
        host != "::1" && !authority_host(host).is_some_and(is_local_host)
    }) {
        return Err(CoreError::new("FORBIDDEN_HOST", "Host is not allowed"));
    }
    Ok(())
}

fn authority_host(authority: &str) -> Option<&str> {
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']')?;
        authority[1..end].parse::<Ipv6Addr>().ok()?;
        let (host, suffix) = authority.split_at(end + 1);
        let port = if suffix.is_empty() { None } else { Some(suffix.strip_prefix(':')?) };
        (host, port)
    } else {
        let (host, port) = authority.split_once(':').map_or((authority, None), |(name, port)| (name, Some(port)));
        if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')) {
            return None;
        }
        (host, port)
    };
    if port.is_some_and(|port| port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) || port.parse::<u16>().is_err()) {
        return None;
    }
    Some(host)
}

fn is_local_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "[::1]") || host.eq_ignore_ascii_case("localhost")
}

#[derive(Debug, Clone)]
pub struct CidrRule {
    address: IpAddr,
    prefix: u8,
}

pub fn parse_cidr(s: &str) -> Result<CidrRule> {
    let invalid = || CoreError::invalid_input(format!("Invalid CIDR rule: {s}"));
    let s = s.trim();
    let (address, prefix) = s.split_once('/').map_or((s, None), |(ip, prefix)| (ip, Some(prefix)));
    let address = address.parse::<IpAddr>().map_err(|_| invalid())?;
    let max_prefix = if address.is_ipv4() { 32 } else { 128 };
    let prefix = match prefix {
        Some(prefix) => prefix.parse::<u8>().map_err(|_| invalid())?,
        None => max_prefix,
    };
    if prefix > max_prefix {
        return Err(invalid());
    }
    Ok(CidrRule { address, prefix })
}

impl CidrRule {
    fn matches(&self, ip: IpAddr) -> bool {
        match (self.address, ip) {
            (IpAddr::V4(network), IpAddr::V4(ip)) => {
                let shift = 32 - self.prefix;
                self.prefix == 0 || (u32::from(network) ^ u32::from(ip)) >> shift == 0
            }
            (IpAddr::V6(network), IpAddr::V6(ip)) => {
                let shift = 128 - self.prefix;
                self.prefix == 0 || (u128::from(network) ^ u128::from(ip)) >> shift == 0
            }
            _ => false,
        }
    }
}

pub fn ip_matches_allowlist(ip: IpAddr, cidrs: &[String]) -> bool {
    cidrs.iter().filter_map(|cidr| parse_cidr(cidr).ok()).any(|rule| rule.matches(ip))
}

pub fn verify_am1_request(
    registry: &RegistryDb,
    req: &AuthRequestMeta<'_>,
    lan_enabled: bool,
    lan_cidrs: &[String],
    now: i64,
) -> Result<VerifiedCaller> {
    verify_am1_request_with(
        req,
        lan_enabled,
        lan_cidrs,
        now,
        |key_id| registry.get_auth_key(key_id),
        |key_id, nonce, expires_at, ts| registry.try_register_nonce(key_id, nonce, expires_at, ts),
    )
}

pub fn verify_am1_request_with<FKey, FNonce>(
    req: &AuthRequestMeta<'_>,
    lan_enabled: bool,
    lan_cidrs: &[String],
    now: i64,
    lookup_key: FKey,
    register_nonce: FNonce,
) -> Result<VerifiedCaller>
where
    FKey: FnOnce(&str) -> Result<Option<AuthKeyInfo>>,
    FNonce: FnOnce(&str, &str, i64, i64) -> Result<bool>,
{
    verify_host_and_origin(req.host_header, req.origin_header, lan_enabled)?;
    let is_lan = !req.remote_ip.is_loopback();
    if is_lan && (!lan_enabled || (!lan_cidrs.is_empty() && !ip_matches_allowlist(req.remote_ip, lan_cidrs))) {
        return Err(CoreError::new("FORBIDDEN_IP", "Remote IP is not allowed"));
    }

    let authorization = req.authorization.ok_or_else(|| CoreError::new("UNAUTHORIZED", "Missing AM1 Authorization header"))?;
    let (key_id, signature) = parse_authorization_header(authorization)?;
    let platform = req.platform_header.filter(|value| valid_platform(value))
        .ok_or_else(|| CoreError::new("UNAUTHORIZED_PLATFORM", "Missing or invalid X-AM-Platform header"))?;
    let timestamp = req.timestamp_header.and_then(|value| value.parse::<i64>().ok())
        .filter(|ts| now.abs_diff(*ts) <= MAX_CLOCK_SKEW_SECS as u64)
        .ok_or_else(|| CoreError::new("UNAUTHORIZED_TIMESTAMP", "Missing, invalid, or stale X-AM-Timestamp header"))?;
    let nonce = req.nonce_header.filter(|value| valid_nonce(value))
        .ok_or_else(|| CoreError::new("UNAUTHORIZED_NONCE", "Missing or invalid X-AM-Nonce header"))?;

    let key = lookup_key(&key_id)?
        .ok_or_else(|| CoreError::new("UNAUTHORIZED_KEY", "Unknown authentication key"))?;
    if key.revoked_at.is_some() {
        return Err(CoreError::new("REVOKED_KEY", "Authentication key is revoked"));
    }
    if key.expires_at.is_some_and(|expiry| expiry <= now) {
        return Err(CoreError::new("EXPIRED_KEY", "Authentication key has expired"));
    }
    if is_lan && !key.allow_lan {
        return Err(CoreError::new("FORBIDDEN_LAN_KEY", "Authentication key does not allow LAN requests"));
    }
    if !key.allowed_platforms.iter().any(|allowed| {
        if allowed == "*" { key.key_mode == KeyMode::Shared } else { allowed == platform }
    }) {
        return Err(CoreError::new("FORBIDDEN_PLATFORM", "Authentication key does not allow the requested platform"));
    }

    if has_line_break(req.method) || has_line_break(req.path_and_query) {
        return Err(CoreError::new("INVALID_SIGNATURE", "Invalid AM1 request target or method"));
    }
    let message = canonical_string(req.method, req.path_and_query, platform, timestamp, nonce, req.body);
    verify_signature_bytes(&key.public_key_b64, message.as_bytes(), &signature)?;

    let nonce_expires_at = now.checked_add(NONCE_TTL_SECS)
        .ok_or_else(|| CoreError::internal("Nonce expiry timestamp overflow"))?;
    if !register_nonce(&key_id, nonce, nonce_expires_at, now)? {
        return Err(CoreError::new("REPLAY_DETECTED", "Request nonce has already been used"));
    }

    Ok(VerifiedCaller {
        key_id,
        platform_id: platform.to_owned(),
        key_max_perm_mask: key.max_perm_mask,
        is_lan_request: is_lan,
    })
}

pub fn check_library_permission(caller: &VerifiedCaller, binding: &LibraryBindingInfo, required_perm: u64) -> Result<PermMask> {
    if !binding.is_allowed {
        return Err(CoreError::new("FORBIDDEN_PLATFORM", "Platform not allowed for library"));
    }
    let effective = caller.key_max_perm_mask.intersection(binding.perm_mask);
    if !effective.contains(required_perm) {
        return Err(CoreError::new("FORBIDDEN_PERMISSION", "Required library permission is missing"));
    }
    Ok(effective)
}

const MAX_BUCKETS: usize = 2048;

struct Bucket {
    tokens: f64,
    last_used: Instant,
}

pub struct RateLimiter {
    capacity: f64,
    refill_per_sec: f64,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl RateLimiter {
    pub fn new(capacity: f64, refill_per_sec: f64) -> Self {
        Self { capacity, refill_per_sec, buckets: Mutex::new(HashMap::new()) }
    }

    pub fn allow(&self, bucket_key: &str, cost: f64) -> bool {
        if !self.capacity.is_finite() || !self.refill_per_sec.is_finite() || self.refill_per_sec < 0.0
            || !cost.is_finite() || cost < 0.0 || cost > self.capacity {
            return false;
        }

        let Ok(mut buckets) = self.buckets.lock() else { return false; };
        let now = Instant::now();
        if let Some(bucket) = buckets.get_mut(bucket_key) {
            let refill = now.duration_since(bucket.last_used).as_secs_f64() * self.refill_per_sec;
            bucket.tokens = (bucket.tokens + refill).min(self.capacity);
            bucket.last_used = now;
            if bucket.tokens < cost {
                return false;
            }
            bucket.tokens -= cost;
            return true;
        }

        if buckets.len() >= MAX_BUCKETS {
            let oldest = buckets.iter().min_by_key(|(_, bucket)| bucket.last_used).map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                buckets.remove(&oldest);
            }
        }
        buckets.insert(bucket_key.to_owned(), Bucket { tokens: self.capacity - cost, last_used: now });
        true
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DiscoveryRoots;
    use crate::rag::types::{
        LibraryType, PERM_BATCH_WRITE, PERM_CREATE, PERM_DELETE, PERM_READ, PRESET_APPEND_ONLY,
        PRESET_FULL_AGENT, PRESET_READONLY,
    };
    use std::net::{Ipv4Addr, Ipv6Addr};
    use tempfile::TempDir;

    fn test_registry() -> (TempDir, RegistryDb) {
        let tmp = TempDir::new().unwrap();
        let roots = DiscoveryRoots::for_tests(tmp.path(), tmp.path().join("data"));
        let reg = RegistryDb::open(&roots).unwrap();
        (tmp, reg)
    }

    #[test]
    fn sign_and_verify_am1_roundtrip_and_replay_rejection() {
        let (tmp, reg) = test_registry();
        let now = 1_700_000_000;
        let bundle = generate_ed25519_keypair(
            "ag-local",
            KeyMode::PerPlatform,
            vec!["antigravity".into()],
            PermMask(PRESET_FULL_AGENT),
            false,
            None,
            now,
        )
        .unwrap();
        reg.insert_auth_key(&bundle.key_info).unwrap();

        let saved = save_local_key_file(&tmp.path().join("keys"), &bundle).unwrap();
        let loaded = load_local_key_file(&saved).unwrap();
        assert_eq!(loaded.key_id, bundle.key_info.key_id);

        let body = br#"{"query":"ssh host"}"#;
        let signed = sign_request(
            &loaded.key_id,
            &loaded.pkcs8_b64,
            "POST",
            "/v1/rag/query",
            "antigravity",
            now,
            "nonce-12345678",
            body,
        )
        .unwrap();

        let meta = AuthRequestMeta {
            method: "POST",
            path_and_query: "/v1/rag/query",
            authorization: Some(&signed.authorization),
            platform_header: Some(&signed.platform),
            timestamp_header: Some(&signed.timestamp),
            nonce_header: Some(&signed.nonce),
            host_header: Some("127.0.0.1:17654"),
            origin_header: None,
            remote_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            body,
        };
        let caller = verify_am1_request(&reg, &meta, false, &[], now).unwrap();
        assert_eq!(caller.platform_id, "antigravity");
        assert!(!caller.is_lan_request);

        let replay_err = verify_am1_request(&reg, &meta, false, &[], now + 1).unwrap_err();
        assert_eq!(replay_err.code, "REPLAY_DETECTED");
    }

    #[test]
    fn per_platform_key_rejects_wrong_platform_and_revoked_key() {
        let (_tmp, reg) = test_registry();
        let now = 1_700_000_100;
        let bundle = generate_ed25519_keypair(
            "codex-only",
            KeyMode::PerPlatform,
            vec!["codex".into()],
            PermMask(PRESET_READONLY),
            false,
            None,
            now,
        )
        .unwrap();
        reg.insert_auth_key(&bundle.key_info).unwrap();

        let signed_wrong = sign_request(
            &bundle.key_info.key_id,
            &bundle.private_key_pkcs8_b64,
            "GET",
            "/v1/rag/libraries",
            "antigravity",
            now,
            "nonce-wrong-plat",
            b"",
        )
        .unwrap();
        let meta_wrong = AuthRequestMeta {
            method: "GET",
            path_and_query: "/v1/rag/libraries",
            authorization: Some(&signed_wrong.authorization),
            platform_header: Some(&signed_wrong.platform),
            timestamp_header: Some(&signed_wrong.timestamp),
            nonce_header: Some(&signed_wrong.nonce),
            host_header: Some("localhost:17654"),
            origin_header: None,
            remote_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            body: b"",
        };
        assert_eq!(
            verify_am1_request(&reg, &meta_wrong, false, &[], now).unwrap_err().code,
            "FORBIDDEN_PLATFORM"
        );

        reg.revoke_auth_key(&bundle.key_info.key_id, now + 5).unwrap();
        let signed_ok = sign_request(
            &bundle.key_info.key_id,
            &bundle.private_key_pkcs8_b64,
            "GET",
            "/v1/rag/libraries",
            "codex",
            now + 10,
            "nonce-revoked-01",
            b"",
        )
        .unwrap();
        let meta_revoked = AuthRequestMeta {
            method: "GET",
            path_and_query: "/v1/rag/libraries",
            authorization: Some(&signed_ok.authorization),
            platform_header: Some(&signed_ok.platform),
            timestamp_header: Some(&signed_ok.timestamp),
            nonce_header: Some(&signed_ok.nonce),
            host_header: Some("127.0.0.1:17654"),
            origin_header: None,
            remote_ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            body: b"",
        };
        assert_eq!(
            verify_am1_request(&reg, &meta_revoked, false, &[], now + 10).unwrap_err().code,
            "REVOKED_KEY"
        );
    }

    #[test]
    fn permission_intersection_enforces_strict_subset() {
        let caller = VerifiedCaller {
            key_id: "amk_1".into(),
            platform_id: "codex".into(),
            key_max_perm_mask: PermMask(PRESET_APPEND_ONLY),
            is_lan_request: false,
        };
        let binding = LibraryBindingInfo {
            id: 1,
            library_id: "tips_1".into(),
            lib_type: LibraryType::Tips,
            platform_id: "codex".into(),
            is_allowed: true,
            is_active: true,
            perm_mask: PermMask(PRESET_FULL_AGENT),
            updated_at: 100,
        };
        let eff = check_library_permission(&caller, &binding, PERM_READ | PERM_CREATE).unwrap();
        assert_eq!(eff.bits(), PRESET_APPEND_ONLY);
        assert_eq!(
            check_library_permission(&caller, &binding, PERM_DELETE).unwrap_err().code,
            "FORBIDDEN_PERMISSION"
        );
        assert_eq!(
            check_library_permission(&caller, &binding, PERM_BATCH_WRITE).unwrap_err().code,
            "FORBIDDEN_PERMISSION"
        );
    }

    #[test]
    fn cidr_ipv4_and_ipv6_matching_and_host_dns_rebinding_guard() {
        let cidrs = vec!["192.168.0.0/16".to_string(), "fe80::/10".to_string()];
        assert!(ip_matches_allowlist(IpAddr::V4(Ipv4Addr::new(192, 168, 0, 126)), &cidrs));
        assert!(!ip_matches_allowlist(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)), &cidrs));
        assert!(ip_matches_allowlist(
            IpAddr::V6("fe80::1".parse::<Ipv6Addr>().unwrap()),
            &cidrs
        ));
        assert!(verify_host_and_origin(Some("127.0.0.1:17654"), None, false).is_ok());
        assert!(verify_host_and_origin(Some("localhost:17654"), None, false).is_ok());
        assert_eq!(
            verify_host_and_origin(Some("localhost.evil.com:17654"), None, false)
                .unwrap_err()
                .code,
            "FORBIDDEN_HOST"
        );
        assert_eq!(
            verify_host_and_origin(Some("127.0.0.1:17654"), Some("https://evil.example"), false)
                .unwrap_err()
                .code,
            "FORBIDDEN_ORIGIN"
        );
    }

    #[test]
    fn token_bucket_rate_limiter_enforces_capacity() {
        let limiter = RateLimiter::new(2.0, 0.0);
        assert!(limiter.allow("amk_test", 1.0));
        assert!(limiter.allow("amk_test", 1.0));
        assert!(!limiter.allow("amk_test", 1.0));
        assert!(limiter.allow("amk_other", 2.0));
    }
}
