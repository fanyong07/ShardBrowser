//! System proxy detection for proxy chaining (`chain_via_system_proxy`).
//!
//! Reads the Windows Internet Settings registry on Windows and falls back to
//! standard proxy environment variables (`ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY`)
//! on every platform.

use crate::space::proxy::{percent_decode_userinfo, ProxyEntry, ProxyKind};
use serde::Serialize;

/// A detected system proxy ready to be used as the first hop of a proxy chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemProxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub raw: String,
}

/// Frontend-friendly summary returned by `system_proxy_info`.
#[derive(Debug, Clone, Serialize)]
pub struct SystemProxyInfo {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    pub url: String,
    pub raw: String,
}

impl SystemProxy {
    pub fn to_info(&self) -> SystemProxyInfo {
        let scheme = match self.kind {
            ProxyKind::Socks5 => "socks5",
            ProxyKind::Http => "http",
            ProxyKind::Https => "https",
        };
        SystemProxyInfo {
            kind: self.kind.clone(),
            host: self.host.clone(),
            port: self.port,
            url: format!("{scheme}://{}:{}", self.host, self.port),
            raw: self.raw.clone(),
        }
    }
}

/// Detect the active system proxy, or `None` if no system proxy is configured.
pub fn detect() -> Option<SystemProxy> {
    #[cfg(target_os = "windows")]
    if let Some(p) = detect_windows_registry() {
        return Some(p);
    }
    detect_env()
}

/// True when `target` points to the exact same host:port as `sys` (e.g. a
/// profile already bound directly to Clash's local port). Chaining through
/// itself would loop, so callers bypass the chain and connect directly.
pub fn matches_target(sys: &SystemProxy, target: &ProxyEntry) -> bool {
    sys.port == target.port && normalize_host(&sys.host) == normalize_host(&target.host)
}

fn normalize_host(h: &str) -> String {
    let trimmed = h.trim().trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if trimmed == "localhost" || trimmed == "::1" || trimmed == "0.0.0.0" {
        "127.0.0.1".to_string()
    } else {
        trimmed
    }
}

/// Parse a Windows `ProxyServer` registry value:
/// - `"127.0.0.1:7897"` (single proxy for all protocols; defaults to HTTP)
/// - `"http=127.0.0.1:7890;https=127.0.0.1:7890;socks=127.0.0.1:7891"`
/// - `"socks5://127.0.0.1:1080"` or `"http://user:pass@127.0.0.1:7890"`
pub fn parse_proxy_spec(raw: &str) -> Option<SystemProxy> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Per-protocol Windows list: `http=h:p;https=h:p;socks=h:p`.
    if trimmed.contains('=') && !trimmed.contains("://") {
        let mut socks: Option<String> = None;
        let mut https: Option<String> = None;
        let mut http: Option<String> = None;
        for part in trimmed.split(';') {
            let Some((k, v)) = part.trim().split_once('=') else {
                continue;
            };
            let v = v.trim();
            if v.is_empty() {
                continue;
            }
            match k.trim().to_ascii_lowercase().as_str() {
                "socks" | "socks5" | "socks5h" => socks = Some(v.to_string()),
                "https" => https = Some(v.to_string()),
                "http" => http = Some(v.to_string()),
                _ => {}
            }
        }
        // Prefer SOCKS5 when explicitly advertised (supports UDP dual-hop);
        // otherwise HTTPS/HTTP.
        if let Some(s) = socks {
            return parse_single_url(&s, ProxyKind::Socks5, trimmed);
        }
        if let Some(h) = https.or(http) {
            return parse_single_url(&h, ProxyKind::Http, trimmed);
        }
        return None;
    }

    parse_single_url(trimmed, ProxyKind::Http, trimmed)
}

fn parse_single_url(spec: &str, default_kind: ProxyKind, raw: &str) -> Option<SystemProxy> {
    let s = spec.trim();
    if s.is_empty() {
        return None;
    }
    let (kind, rest) = if let Some(r) = s.strip_prefix("socks5h://") {
        (ProxyKind::Socks5, r)
    } else if let Some(r) = s.strip_prefix("socks5://") {
        (ProxyKind::Socks5, r)
    } else if let Some(r) = s.strip_prefix("socks://") {
        (ProxyKind::Socks5, r)
    } else if let Some(r) = s.strip_prefix("https://") {
        (ProxyKind::Https, r)
    } else if let Some(r) = s.strip_prefix("http://") {
        (ProxyKind::Http, r)
    } else {
        (default_kind, s)
    };

    let rest = rest.split('/').next().unwrap_or(rest).trim();
    let (host_port, username, password) = if let Some((userinfo, hp)) = rest.rsplit_once('@') {
        let (u, p) = userinfo.split_once(':').unwrap_or((userinfo, ""));
        (hp, percent_decode_userinfo(u), percent_decode_userinfo(p))
    } else {
        (rest, String::new(), String::new())
    };

    let (host, port_str) = if let Some(stripped) = host_port.strip_prefix('[') {
        let (h, after) = stripped.split_once("]:")?;
        (h, after)
    } else {
        host_port.rsplit_once(':')?
    };
    let host = host.trim();
    let port: u16 = port_str.trim().parse().ok().filter(|p| *p > 0)?;
    if host.is_empty() {
        return None;
    }
    Some(SystemProxy {
        kind,
        host: host.to_string(),
        port,
        username,
        password,
        raw: raw.to_string(),
    })
}

fn detect_env() -> Option<SystemProxy> {
    for key in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            if let Some(p) = parse_proxy_spec(&val) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn detect_windows_registry() -> Option<SystemProxy> {
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };

    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let subkey = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let enable_name = wide("ProxyEnable");

    let mut enable_val: u32 = 0;
    let mut dword_size = std::mem::size_of::<u32>() as u32;
    let st = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            enable_name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut enable_val as *mut u32).cast(),
            &mut dword_size,
        )
    };
    if st != 0 || enable_val == 0 {
        return None;
    }

    let server_name = wide("ProxyServer");
    let mut buf = [0u16; 512];
    let mut byte_len = std::mem::size_of_val(&buf) as u32;
    let st = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            server_name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut byte_len,
        )
    };
    if st != 0 || byte_len == 0 {
        return None;
    }

    let units = (byte_len as usize / 2).min(buf.len());
    let server = String::from_utf16_lossy(&buf[..units])
        .trim_end_matches('\0')
        .to_string();
    parse_proxy_spec(&server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_multi_protocol_windows_proxy_specs() {
        let p = parse_proxy_spec("127.0.0.1:7897").unwrap();
        assert_eq!(p.kind, ProxyKind::Http);
        assert_eq!(p.host, "127.0.0.1");
        assert_eq!(p.port, 7897);

        let p2 = parse_proxy_spec("http=127.0.0.1:7890;https=127.0.0.1:7890;socks=127.0.0.1:7891").unwrap();
        assert_eq!(p2.kind, ProxyKind::Socks5);
        assert_eq!(p2.port, 7891);

        let p3 = parse_proxy_spec("socks5h://alice:p%40ss@127.0.0.1:1080/").unwrap();
        assert_eq!(p3.kind, ProxyKind::Socks5);
        assert_eq!(p3.username, "alice");
        assert_eq!(p3.password, "p@ss");
        assert_eq!(p3.port, 1080);
    }

    #[test]
    fn detects_self_proxy_for_loopback_aliases() {
        let sys = parse_proxy_spec("127.0.0.1:7897").unwrap();
        let target = ProxyEntry {
            id: String::new(),
            name: String::new(),
            kind: ProxyKind::Socks5,
            host: "localhost".into(),
            port: 7897,
            username: String::new(),
            password: String::new(),
            country: String::new(),
            notes: String::new(),
        };
        assert!(matches_target(&sys, &target));
    }
}
