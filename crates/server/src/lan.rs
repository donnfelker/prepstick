//! Phone access over Wi-Fi: the LAN listener, pairing codes, and paired devices.
//!
//! Off at every launch. The computer turns it on from Settings (`PUT /api/lan`, loopback
//! only); the server then binds one private IPv4 address on a second port. Phones pair
//! with a 6-digit code and get a device token cookie. See docs/api.md "Phone access" and
//! the decisions `2026-11-14-phone-access-lan-exception.md`,
//! `2026-11-14-phone-pairing-and-device-tokens.md` and `2026-11-14-lan-allow-list.md`.

use std::collections::{HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Extension;
use axum::serve::ListenerExt;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::auth::ct_eq;
use crate::error::ApiError;
use crate::state::AppState;
use axum::http::StatusCode;

pub const DEVICE_COOKIE: &str = "prepstick_device";
/// Tried first so a phone's home screen icon keeps its URL between sessions.
pub const DEFAULT_LAN_PORT: u16 = 47474;
pub const CODE_TTL: Duration = Duration::from_secs(5 * 60);
/// Wrong tries before a code stops working.
pub const CODE_MAX_WRONG: u32 = 5;
/// Pairing tries a minute, all clients together.
pub const PAIR_TRIES_PER_MINUTE: usize = 10;
pub const MAX_DEVICES: usize = 10;
/// A device unused this long is dropped.
pub const DEVICE_IDLE_DAYS: i64 = 30;
/// 400 days, the most browsers keep a cookie.
pub const COOKIE_MAX_AGE_SECS: u64 = 400 * 24 * 60 * 60;
const NAME_MAX_CHARS: usize = 60;

/// Which listener a request came in on. Set by a layer outside the guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    Loopback,
    Lan,
}

/// Who sent an authenticated request. Set by the guard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Client {
    /// The computer running Prep Stick (loopback listener, session token).
    Local,
    /// A paired phone on the LAN listener.
    Phone { device_id: String },
}

impl Client {
    pub fn is_phone(&self) -> bool {
        matches!(self, Client::Phone { .. })
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct StoredDevice {
    id: String,
    name: String,
    /// SHA-256 of the device token, hex. The token itself is never stored.
    token_sha256: String,
    created_at: DateTime<Utc>,
    last_seen: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
struct DeviceFile {
    version: u32,
    devices: Vec<StoredDevice>,
}

struct Device {
    stored: StoredDevice,
    hash: [u8; 32],
    /// Cancelled on revoke: cuts any response the device is still receiving.
    cancel: CancellationToken,
    /// `last_seen` as last written to disk (writes are at most hourly).
    last_written: DateTime<Utc>,
}

struct Pairing {
    code: String,
    created: Instant,
    expires_at: DateTime<Utc>,
    wrong: u32,
}

struct Running {
    addr: SocketAddr,
    /// Stops the listener and cuts every phone response.
    stop: CancellationToken,
    serve: JoinHandle<()>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LanAddress {
    pub address: Ipv4Addr,
    pub interface: String,
}

#[derive(Serialize, Clone)]
pub struct DeviceOut {
    pub id: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
}

pub struct Lan {
    preferred_port: u16,
    addresses_override: Option<Vec<Ipv4Addr>>,
    code_ttl: Duration,
    path: PathBuf,
    /// Serializes turning the listener on and off.
    toggle: tokio::sync::Mutex<()>,
    running: Mutex<Option<Running>>,
    devices: Mutex<Vec<Device>>,
    pairing: Mutex<Option<Pairing>>,
    /// Why the last code stopped: "paired", "too_many_tries", "expired", "cancelled".
    pairing_ended: Mutex<Option<&'static str>>,
    pair_tries: Mutex<VecDeque<Instant>>,
    /// Quit deadline per phone, from its heartbeats.
    heartbeats: Mutex<HashMap<String, Instant>>,
}

pub struct LanOptions {
    pub preferred_port: u16,
    pub addresses: Option<Vec<Ipv4Addr>>,
    pub code_ttl: Duration,
}

impl Lan {
    pub fn new(devices_file: PathBuf, options: LanOptions) -> Self {
        let devices = load_devices(&devices_file);
        Self {
            preferred_port: options.preferred_port,
            addresses_override: options.addresses,
            code_ttl: options.code_ttl,
            path: devices_file,
            toggle: tokio::sync::Mutex::new(()),
            running: Mutex::new(None),
            devices: Mutex::new(devices),
            pairing: Mutex::new(None),
            pairing_ended: Mutex::new(None),
            pair_tries: Mutex::new(VecDeque::new()),
            heartbeats: Mutex::new(HashMap::new()),
        }
    }

    /// Private IPv4 addresses this computer has, best first.
    pub fn addresses(&self) -> Vec<LanAddress> {
        if let Some(list) = &self.addresses_override {
            return list
                .iter()
                .map(|a| LanAddress {
                    address: *a,
                    interface: "test".into(),
                })
                .collect();
        }
        let mut out: Vec<LanAddress> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| match i.ip() {
                std::net::IpAddr::V4(v4) if is_lan_address(v4) => Some(LanAddress {
                    address: v4,
                    interface: i.name.clone(),
                }),
                _ => None,
            })
            .collect();
        out.sort_by_key(|a| (rank(a.address), a.address));
        out.dedup_by_key(|a| a.address);
        out
    }

    pub fn active_addr(&self) -> Option<SocketAddr> {
        self.running.lock().ok()?.as_ref().map(|r| r.addr)
    }

    pub fn stop_token(&self) -> Option<CancellationToken> {
        self.running.lock().ok()?.as_ref().map(|r| r.stop.clone())
    }

    /// Start the LAN listener on `address` (or the best one). Restarts it when it is on
    /// at a different address.
    pub async fn enable(
        &self,
        state: &Arc<AppState>,
        address: Option<Ipv4Addr>,
    ) -> Result<(), ApiError> {
        let _g = self.toggle.lock().await;
        let candidates = self.addresses();
        let ip = match address {
            Some(a) => {
                if !candidates.iter().any(|c| c.address == a) {
                    return Err(ApiError::bad_request(
                        "That address is not a private network address of this computer.",
                    ));
                }
                a
            }
            None => match candidates.first() {
                Some(c) => c.address,
                None => {
                    return Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "no_network",
                        "This computer is not on a Wi-Fi or wired network with a private address, so phones cannot reach it.",
                    ));
                }
            },
        };
        if self.active_addr().is_some_and(|a| a.ip() == ip) {
            return Ok(());
        }
        self.stop_locked().await;

        let listener = match bind(ip, self.preferred_port).await {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("phone access: cannot listen on {ip}: {e}");
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "lan_bind_failed",
                    format!("Phone access could not start on {ip}: {e}"),
                ));
            }
        };
        let addr = listener.local_addr().map_err(ApiError::internal)?;
        let stop = CancellationToken::new();
        let app = crate::router(Arc::clone(state)).layer(Extension(Listener::Lan));
        let stop_serve = stop.clone();
        let serve = tokio::spawn(async move {
            if let Err(e) = axum::serve(listener.tap_io(crate::no_delay), app)
                .with_graceful_shutdown(stop_serve.cancelled_owned())
                .await
            {
                tracing::error!("phone access listener stopped: {e}");
            }
        });
        if let Ok(mut r) = self.running.lock() {
            *r = Some(Running { addr, stop, serve });
        }
        tracing::info!("phone access on at http://{addr}/");
        Ok(())
    }

    /// Stop the LAN listener, end the pairing code, cut phone responses.
    pub async fn disable(&self) {
        let _g = self.toggle.lock().await;
        self.stop_locked().await;
    }

    async fn stop_locked(&self) {
        let running = self.running.lock().ok().and_then(|mut r| r.take());
        self.clear_code(None);
        if let Ok(mut h) = self.heartbeats.lock() {
            h.clear();
        }
        let Some(running) = running else {
            return;
        };
        running.stop.cancel();
        let mut serve = running.serve;
        if tokio::time::timeout(Duration::from_secs(3), &mut serve)
            .await
            .is_err()
        {
            serve.abort();
        }
        tracing::info!("phone access off");
    }

    /// Make a new pairing code (replaces any old one). Needs the listener on.
    pub fn new_code(&self) -> Result<(), ApiError> {
        if self.active_addr().is_none() {
            return Err(lan_off());
        }
        let n: u32 = rand::random_range(0..1_000_000);
        let code = format!("{n:06}");
        let expires_at = Utc::now()
            + chrono::Duration::from_std(self.code_ttl).unwrap_or(chrono::Duration::minutes(5));
        if let Ok(mut p) = self.pairing.lock() {
            *p = Some(Pairing {
                code,
                created: Instant::now(),
                expires_at,
                wrong: 0,
            });
        }
        if let Ok(mut e) = self.pairing_ended.lock() {
            *e = None;
        }
        Ok(())
    }

    /// End the current code. `why` is shown on the computer ("cancelled"), `None` clears it.
    pub fn clear_code(&self, why: Option<&'static str>) {
        if let Ok(mut p) = self.pairing.lock() {
            *p = None;
        }
        if let Ok(mut e) = self.pairing_ended.lock() {
            *e = why;
        }
    }

    /// The live code, if any. Expires it lazily.
    fn live_code(&self) -> Option<(String, DateTime<Utc>, u32)> {
        let mut p = self.pairing.lock().ok()?;
        let expired = p
            .as_ref()
            .is_some_and(|c| c.created.elapsed() >= self.code_ttl);
        if expired {
            *p = None;
            drop(p);
            if let Ok(mut e) = self.pairing_ended.lock() {
                *e = Some("expired");
            }
            return None;
        }
        p.as_ref()
            .map(|c| (c.code.clone(), c.expires_at, CODE_MAX_WRONG - c.wrong))
    }

    /// Check a code from a phone. On success, a new device and its token.
    pub fn pair(
        &self,
        code: &str,
        name: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<(String, DeviceOut), ApiError> {
        if !self.take_try() {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_attempts",
                "Too many tries. Wait a minute, then try again.",
            ));
        }
        if self.live_code().is_none() {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "code_expired",
                "There is no pairing code right now, or it expired. Make a new one on the computer running Prep Stick.",
            ));
        }
        let mut guard = self.pairing.lock().map_err(ApiError::internal)?;
        let Some(p) = guard.as_mut() else {
            return Err(lan_off());
        };
        let given = code.trim();
        if !ct_eq(given.as_bytes(), p.code.as_bytes()) {
            p.wrong += 1;
            if p.wrong >= CODE_MAX_WRONG {
                *guard = None;
                drop(guard);
                if let Ok(mut e) = self.pairing_ended.lock() {
                    *e = Some("too_many_tries");
                }
                return Err(ApiError::new(
                    StatusCode::FORBIDDEN,
                    "code_used_up",
                    "Too many wrong codes. Make a new code on the computer running Prep Stick.",
                ));
            }
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "bad_code",
                format!(
                    "That code is not right. {} tries left.",
                    CODE_MAX_WRONG - p.wrong
                ),
            ));
        }
        let mut devices = self.devices.lock().map_err(ApiError::internal)?;
        if devices.len() >= MAX_DEVICES {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "too_many_devices",
                format!(
                    "{MAX_DEVICES} phones are paired already. Remove one in Settings on the computer first."
                ),
            ));
        }
        // The code works once.
        *guard = None;
        drop(guard);
        if let Ok(mut e) = self.pairing_ended.lock() {
            *e = Some("paired");
        }
        let mut bytes = [0u8; 32];
        rand::fill(&mut bytes);
        let token = hex::encode(bytes);
        let hash = sha256(&token);
        let now = Utc::now();
        let stored = StoredDevice {
            id: uuid::Uuid::new_v4().to_string(),
            name: device_name(name, user_agent),
            token_sha256: hex::encode(hash),
            created_at: now,
            last_seen: now,
        };
        let out = to_out(&stored);
        devices.push(Device {
            stored,
            hash,
            cancel: CancellationToken::new(),
            last_written: now,
        });
        self.save(&devices);
        tracing::info!(device = out.id, "phone paired");
        Ok((token, out))
    }

    /// The rolling one-minute limit on pairing tries.
    fn take_try(&self) -> bool {
        let Ok(mut q) = self.pair_tries.lock() else {
            return false;
        };
        let now = Instant::now();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            q.pop_front();
        }
        if q.len() >= PAIR_TRIES_PER_MINUTE {
            return false;
        }
        q.push_back(now);
        true
    }

    /// The paired device whose token this is: its id and its revoke token.
    pub fn authenticate(&self, token: &str) -> Option<(String, CancellationToken)> {
        let hash = sha256(token);
        let mut devices = self.devices.lock().ok()?;
        let now = Utc::now();
        let idle = chrono::Duration::days(DEVICE_IDLE_DAYS);
        let before = devices.len();
        devices.retain(|d| now - d.stored.last_seen < idle);
        let mut found = None;
        // Compare against every device, so the time does not depend on which matched.
        for (i, d) in devices.iter().enumerate() {
            if ct_eq(&d.hash, &hash) {
                found = Some(i);
            }
        }
        let mut dirty = devices.len() != before;
        let result = found.map(|i| {
            let d = &mut devices[i];
            d.stored.last_seen = now;
            if now - d.last_written >= chrono::Duration::hours(1) {
                d.last_written = now;
                dirty = true;
            }
            (d.stored.id.clone(), d.cancel.clone())
        });
        if dirty {
            self.save(&devices);
        }
        result
    }

    /// Remove a paired device. Its open responses end at once.
    pub fn revoke(&self, id: &str) -> bool {
        let Ok(mut devices) = self.devices.lock() else {
            return false;
        };
        let Some(i) = devices.iter().position(|d| d.stored.id == id) else {
            return false;
        };
        let d = devices.remove(i);
        d.cancel.cancel();
        self.save(&devices);
        if let Ok(mut h) = self.heartbeats.lock() {
            h.remove(id);
        }
        tracing::info!(device = id, "phone removed");
        true
    }

    pub fn device(&self, id: &str) -> Option<DeviceOut> {
        self.devices
            .lock()
            .ok()?
            .iter()
            .find(|d| d.stored.id == id)
            .map(|d| to_out(&d.stored))
    }

    pub fn devices(&self) -> Vec<DeviceOut> {
        self.devices
            .lock()
            .map(|d| d.iter().map(|d| to_out(&d.stored)).collect())
            .unwrap_or_default()
    }

    pub fn heartbeat(&self, device_id: &str, deadline: Instant) {
        if let Ok(mut h) = self.heartbeats.lock() {
            h.insert(device_id.to_string(), deadline);
        }
    }

    /// Some phone's heartbeat deadline is still ahead.
    pub fn phone_alive(&self, now: Instant) -> bool {
        self.heartbeats
            .lock()
            .map(|h| h.values().any(|d| *d > now))
            .unwrap_or(false)
    }

    /// `GET /api/lan` body, for the computer's Settings page.
    pub fn status(&self) -> serde_json::Value {
        let addr = self.active_addr();
        let url = addr.map(|a| format!("http://{a}/"));
        let pairing = match (addr, self.live_code()) {
            (Some(a), Some((code, expires_at, tries_left))) => {
                let pair_url = format!("http://{a}/#/pair?code={code}");
                serde_json::json!({
                    "code": code,
                    "qr_svg": qr_svg(&pair_url),
                    "url": pair_url,
                    "expires_at": expires_at,
                    "tries_left": tries_left,
                })
            }
            _ => serde_json::Value::Null,
        };
        let ended = self.pairing_ended.lock().ok().and_then(|e| *e);
        serde_json::json!({
            "enabled": addr.is_some(),
            "url": url,
            "address": addr.map(|a| a.ip().to_string()),
            "port": addr.map(|a| a.port()),
            "addresses": self.addresses(),
            "pairing": pairing,
            "pairing_ended": ended,
            "devices": self.devices(),
        })
    }

    fn save(&self, devices: &[Device]) {
        let file = DeviceFile {
            version: 1,
            devices: devices.iter().map(|d| d.stored.clone()).collect(),
        };
        if let Err(e) = write_atomic(&self.path, &file) {
            tracing::warn!("cannot save paired phones: {e}");
        }
    }
}

/// The pairing URL as an SVG QR code, drawn here (no network, no image files).
pub fn qr_svg(url: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::with_error_correction_level(url, qrcode::EcLevel::M).ok()?;
    Some(
        code.render::<svg::Color<'_>>()
            .min_dimensions(240, 240)
            .dark_color(svg::Color("#000000"))
            .light_color(svg::Color("#ffffff"))
            .quiet_zone(true)
            .build(),
    )
}

fn lan_off() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "lan_off",
        "Phone access is off. Turn it on in Settings first.",
    )
}

/// A private-network IPv4 address (RFC 1918). Not loopback, link-local, CGNAT (VPNs such
/// as Tailscale), or public.
pub fn is_lan_address(ip: Ipv4Addr) -> bool {
    ip.is_private()
}

fn rank(ip: Ipv4Addr) -> u8 {
    match ip.octets() {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        _ => 2,
    }
}

async fn bind(ip: Ipv4Addr, preferred: u16) -> std::io::Result<tokio::net::TcpListener> {
    if preferred != 0
        && let Ok(l) = tokio::net::TcpListener::bind((ip, preferred)).await
    {
        return Ok(l);
    }
    tokio::net::TcpListener::bind((ip, 0)).await
}

fn sha256(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn to_out(d: &StoredDevice) -> DeviceOut {
    DeviceOut {
        id: d.id.clone(),
        name: d.name.clone(),
        created_at: d.created_at,
        last_seen: d.last_seen,
    }
}

/// The name typed on the phone, else a guess from the User-Agent.
pub fn device_name(given: Option<&str>, user_agent: Option<&str>) -> String {
    let cleaned: String = given
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME_MAX_CHARS)
        .collect();
    let cleaned = cleaned.trim();
    if !cleaned.is_empty() {
        return cleaned.to_string();
    }
    let ua = user_agent.unwrap_or_default();
    if ua.contains("iPhone") {
        "iPhone"
    } else if ua.contains("iPad") {
        "iPad"
    } else if ua.contains("Android") {
        "Android phone"
    } else {
        "Phone"
    }
    .to_string()
}

fn load_devices(path: &Path) -> Vec<Device> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let file: DeviceFile = match serde_json::from_str(&text) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("cannot read paired phones ({}): {e}", path.display());
            return Vec::new();
        }
    };
    let now = Utc::now();
    file.devices
        .into_iter()
        .filter(|d| now - d.last_seen < chrono::Duration::days(DEVICE_IDLE_DAYS))
        .filter_map(|d| {
            let bytes = hex::decode(&d.token_sha256).ok()?;
            let hash: [u8; 32] = bytes.try_into().ok()?;
            Some(Device {
                last_written: d.last_seen,
                stored: d,
                hash,
                cancel: CancellationToken::new(),
            })
        })
        .collect()
}

fn write_atomic(path: &Path, file: &DeviceFile) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(file)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_only() {
        assert!(is_lan_address(Ipv4Addr::new(192, 168, 1, 20)));
        assert!(is_lan_address(Ipv4Addr::new(10, 0, 0, 5)));
        assert!(is_lan_address(Ipv4Addr::new(172, 20, 0, 1)));
        assert!(!is_lan_address(Ipv4Addr::new(172, 32, 0, 1)));
        assert!(!is_lan_address(Ipv4Addr::LOCALHOST));
        assert!(!is_lan_address(Ipv4Addr::new(100, 101, 69, 92)));
        assert!(!is_lan_address(Ipv4Addr::new(169, 254, 1, 1)));
        assert!(!is_lan_address(Ipv4Addr::new(8, 8, 8, 8)));
    }

    #[test]
    fn qr_code_is_svg() {
        let svg = qr_svg("http://192.168.1.20:47474/#/pair?code=123456").unwrap();
        assert!(svg.contains("<svg") && svg.contains("</svg>"));
        assert!(!svg.contains("href"), "no links or remote references");
    }

    #[test]
    fn names_from_user_agent() {
        let ios = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)";
        assert_eq!(device_name(None, Some(ios)), "iPhone");
        assert_eq!(
            device_name(Some("  "), Some("Linux; Android 15")),
            "Android phone"
        );
        assert_eq!(device_name(Some("Mom's phone\n"), None), "Mom's phone");
        assert_eq!(device_name(None, None), "Phone");
        assert_eq!(
            device_name(Some(&"x".repeat(200)), None).len(),
            NAME_MAX_CHARS
        );
    }

    #[test]
    fn tokens_are_hashed_at_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let lan = Lan::new(
            path.clone(),
            LanOptions {
                preferred_port: 0,
                addresses: Some(vec![Ipv4Addr::LOCALHOST]),
                code_ttl: CODE_TTL,
            },
        );
        // Pairing needs a live code; set one directly (no listener in a unit test).
        *lan.pairing.lock().unwrap() = Some(Pairing {
            code: "123456".into(),
            created: Instant::now(),
            expires_at: Utc::now(),
            wrong: 0,
        });
        let (token, dev) = lan.pair("123456", None, None).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains(&token));
        assert!(text.contains(&hex::encode(sha256(&token))));
        // A fresh load (next launch) still knows the device.
        let again = Lan::new(
            path,
            LanOptions {
                preferred_port: 0,
                addresses: None,
                code_ttl: CODE_TTL,
            },
        );
        assert_eq!(again.authenticate(&token).unwrap().0, dev.id);
        assert!(again.authenticate("nope").is_none());
    }
}
