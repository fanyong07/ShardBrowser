//! Local loopback proxy chain relay (`chain_via_system_proxy`).
//!
//! Routes traffic as: Browser / probe -> 127.0.0.1:<local_port> -> System Proxy -> Target Proxy.
//!
//! - When `chain_via_system_proxy` is off, returns the original proxy unchanged.
//! - When enabled and the target proxy IS the system proxy itself, bypasses chaining.
//! - When enabled and no system proxy is detected, returns an error so launches and tests
//!   fail closed instead of bypassing the chain.
//! - SOCKS5 -> SOCKS5 dual-hop supports TCP and UDP (QUIC/WebRTC).
//! - Mixed protocol chains (e.g. HTTP system proxy -> SOCKS5 target) tunnel TCP cleanly
//!   and reject SOCKS5 UDP_ASSOCIATE so the browser safely falls back to TCP-only without
//!   leaking direct UDP outside the system proxy.

use crate::space::proxy::{ProxyEntry, ProxyKind};
use crate::sysproxy::{self, SystemProxy};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::watch;

const HOP_TIMEOUT: Duration = Duration::from_secs(10);

/// Handle for a running local relay; signals shutdown when dropped.
pub struct RelayHandle {
    shutdown: watch::Sender<bool>,
    pub local_entry: ProxyEntry,
}

impl Drop for RelayHandle {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
    }
}

static PROFILE_RELAYS: OnceLock<Mutex<HashMap<String, watch::Sender<bool>>>> = OnceLock::new();

fn relays_map() -> &'static Mutex<HashMap<String, watch::Sender<bool>>> {
    PROFILE_RELAYS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Whether `chain_via_system_proxy` is enabled in `settings.json`.
pub fn is_enabled() -> bool {
    crate::settings::load()
        .map(|s| s.chain_via_system_proxy)
        .unwrap_or(false)
}

/// Start a scoped relay for a single operation (proxy test / geo probe) if
/// proxy chaining is enabled. Dropping the returned handle shuts the relay down.
pub async fn scoped_relay(target: &ProxyEntry) -> Result<Option<RelayHandle>> {
    if !is_enabled() {
        return Ok(None);
    }
    let sys = sysproxy::detect().ok_or_else(|| {
        anyhow::anyhow!(
            "proxy chain unavailable for {}:{}: no system proxy detected",
            target.host,
            target.port
        )
    })?;
    if sysproxy::matches_target(&sys, target) {
        return Ok(None);
    }
    let handle = start_relay(sys, target.clone()).await?;
    Ok(Some(handle))
}

/// Start (or replace) the chain relay bound to `profile_id` when chaining is enabled.
/// Returns the effective `ProxyEntry` to pass to probes, geo checks, and Chromium.
pub async fn prepare_for_profile(profile_id: &str, target: &ProxyEntry) -> Result<ProxyEntry> {
    stop_for_profile(profile_id);
    if !is_enabled() {
        return Ok(target.clone());
    }
    let sys = sysproxy::detect().ok_or_else(|| {
        anyhow::anyhow!(
            "proxy chain unavailable for {}:{}; launch blocked: no system proxy detected",
            target.host,
            target.port
        )
    })?;
    if sysproxy::matches_target(&sys, target) {
        return Ok(target.clone());
    }
    let handle = start_relay(sys, target.clone()).await?;
    let entry = handle.local_entry.clone();
    let shutdown = handle.shutdown.clone();
    // Prevent Drop from stopping the relay — ownership transfers to PROFILE_RELAYS.
    std::mem::forget(handle);
    if let Ok(mut g) = relays_map().lock() {
        if let Some(prev) = g.insert(profile_id.to_string(), shutdown) {
            let _ = prev.send(true);
        }
    }
    Ok(entry)
}

/// Stop and remove any active chain relay for `profile_id`.
pub fn stop_for_profile(profile_id: &str) {
    if let Ok(mut g) = relays_map().lock() {
        if let Some(tx) = g.remove(profile_id) {
            let _ = tx.send(true);
        }
    }
}

/// Spawn a loopback relay forwarding to `target` via `sys`.
pub async fn start_relay(sys: SystemProxy, target: ProxyEntry) -> Result<RelayHandle> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind local chain relay")?;
    let port = listener.local_addr()?.port();
    let (tx, mut rx) = watch::channel(false);

    let local_entry = match target.kind {
        ProxyKind::Socks5 => {
            let raw_id = uuid::Uuid::new_v4().simple().to_string();
            let token_user = format!("ch{}", &raw_id[..10]);
            let token_pass = raw_id[10..22].to_string();
            let expected_user = token_user.clone();
            let expected_pass = token_pass.clone();
            let sys_arc = Arc::new(sys.clone());
            let target_arc = Arc::new(target.clone());
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = rx.changed() => {
                            if *rx.borrow() { break; }
                        }
                        accept = listener.accept() => {
                            match accept {
                                Ok((stream, _)) => {
                                    let _ = stream.set_nodelay(true);
                                    let s = sys_arc.clone();
                                    let t = target_arc.clone();
                                    let u = expected_user.clone();
                                    let p = expected_pass.clone();
                                    let mut conn_rx = rx.clone();
                                    tokio::spawn(async move {
                                        let fut = handle_socks5_client(stream, s, t, u, p);
                                        tokio::select! {
                                            res = fut => {
                                                if let Err(e) = res {
                                                    eprintln!("[chain] relay connection ended: {e:#}");
                                                }
                                            }
                                            _ = conn_rx.changed() => {}
                                        }
                                    });
                                }
                                Err(e) => {
                                    eprintln!("[chain] relay accept failed: {e}");
                                    break;
                                }
                            }
                        }
                    }
                }
            });
            ProxyEntry {
                id: target.id.clone(),
                name: target.name.clone(),
                kind: ProxyKind::Socks5,
                host: "127.0.0.1".into(),
                port,
                username: token_user,
                password: token_pass,
                country: target.country.clone(),
                notes: target.notes.clone(),
            }
        }
        ProxyKind::Http | ProxyKind::Https => {
            let wrap_tls = target.kind == ProxyKind::Https;
            let sys_arc = Arc::new(sys.clone());
            let target_arc = Arc::new(target.clone());
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        biased;
                        _ = rx.changed() => {
                            if *rx.borrow() { break; }
                        }
                        accept = listener.accept() => {
                            match accept {
                                Ok((stream, _)) => {
                                    let _ = stream.set_nodelay(true);
                                    let s = sys_arc.clone();
                                    let t = target_arc.clone();
                                    let mut conn_rx = rx.clone();
                                    tokio::spawn(async move {
                                        let fut = handle_http_tunnel_client(stream, s, t, wrap_tls);
                                        tokio::select! {
                                            res = fut => {
                                                if let Err(e) = res {
                                                    eprintln!("[chain] relay connection ended: {e:#}");
                                                }
                                            }
                                            _ = conn_rx.changed() => {}
                                        }
                                    });
                                }
                                Err(e) => {
                                    eprintln!("[chain] relay accept failed: {e}");
                                    break;
                                }
                            }
                        }
                    }
                }
            });
            // If target was HTTPS, TLS is terminated inside the relay with the
            // real target SNI; locally the loopback tunnel speaks plain HTTP.
            ProxyEntry {
                id: target.id.clone(),
                name: target.name.clone(),
                kind: ProxyKind::Http,
                host: "127.0.0.1".into(),
                port,
                username: target.username.clone(),
                password: target.password.clone(),
                country: target.country.clone(),
                notes: target.notes.clone(),
            }
        }
    };

    eprintln!(
        "[chain] relay on 127.0.0.1:{port} -> {}:{} -> {}:{}",
        sys.host, sys.port, target.host, target.port
    );
    Ok(RelayHandle {
        shutdown: tx,
        local_entry,
    })
}

/// Open a TCP stream through `sys` to `(dst_host, dst_port)`.
async fn connect_via_sys(sys: &SystemProxy, dst_host: &str, dst_port: u16) -> Result<TcpStream> {
    let mut stream = tokio::time::timeout(HOP_TIMEOUT, TcpStream::connect((sys.host.as_str(), sys.port)))
        .await
        .context("system proxy connect timeout")?
        .context("system proxy tcp connect failed")?;
    let _ = stream.set_nodelay(true);

    match sys.kind {
        ProxyKind::Socks5 => {
            socks5_client_auth(&mut stream, &sys.username, &sys.password).await?;
            socks5_client_connect(&mut stream, dst_host, dst_port).await?;
        }
        ProxyKind::Http | ProxyKind::Https => {
            http_connect_hop(&mut stream, &sys.username, &sys.password, dst_host, dst_port).await?;
        }
    }
    Ok(stream)
}

async fn http_connect_hop<S>(
    stream: &mut S,
    username: &str,
    password: &str,
    dst_host: &str,
    dst_port: u16,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let host_port = if dst_host.contains(':') && !dst_host.starts_with('[') {
        format!("[{dst_host}]:{dst_port}")
    } else {
        format!("{dst_host}:{dst_port}")
    };
    let mut req = format!("CONNECT {host_port} HTTP/1.1\r\nHost: {host_port}\r\n");
    if !username.is_empty() || !password.is_empty() {
        let encoded = STANDARD.encode(format!("{username}:{password}").as_bytes());
        req.push_str(&format!("Proxy-Authorization: Basic {encoded}\r\n"));
    }
    req.push_str("Proxy-Connection: keep-alive\r\n\r\n");
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let mut buf = Vec::with_capacity(256);
    let mut tmp = [0u8; 256];
    let head = loop {
        let n = tokio::time::timeout(HOP_TIMEOUT, stream.read(&mut tmp))
            .await
            .context("HTTP CONNECT handshake timeout")??;
        if n == 0 {
            break String::from_utf8_lossy(&buf).into_owned();
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break String::from_utf8_lossy(&buf).into_owned();
        }
        if buf.len() > 8192 {
            anyhow::bail!("CONNECT response headers too large");
        }
    };
    let first = head.lines().next().unwrap_or("");
    if !first.starts_with("HTTP/1.1 200") && !first.starts_with("HTTP/1.0 200") {
        anyhow::bail!("CONNECT failed: {first}");
    }
    Ok(())
}

async fn socks5_client_auth<S>(stream: &mut S, username: &str, password: &str) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let has_creds = !username.is_empty() || !password.is_empty();
    if has_creds {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
    }
    let mut resp = [0u8; 2];
    tokio::time::timeout(HOP_TIMEOUT, stream.read_exact(&mut resp))
        .await
        .context("SOCKS5 handshake timeout")??;
    if resp[0] != 0x05 {
        anyhow::bail!("not SOCKS5");
    }
    match resp[1] {
        0x00 => Ok(()),
        0x02 => {
            if !has_creds {
                anyhow::bail!("SOCKS5 proxy requires authentication");
            }
            if username.len() > 255 || password.len() > 255 {
                anyhow::bail!("SOCKS5 credentials exceed 255 bytes");
            }
            let mut buf = Vec::with_capacity(3 + username.len() + password.len());
            buf.push(0x01);
            buf.push(username.len() as u8);
            buf.extend_from_slice(username.as_bytes());
            buf.push(password.len() as u8);
            buf.extend_from_slice(password.as_bytes());
            stream.write_all(&buf).await?;
            let mut auth = [0u8; 2];
            tokio::time::timeout(HOP_TIMEOUT, stream.read_exact(&mut auth))
                .await
                .context("SOCKS5 auth timeout")??;
            if auth[1] != 0x00 {
                anyhow::bail!("SOCKS5 authentication rejected");
            }
            Ok(())
        }
        other => anyhow::bail!("SOCKS5 unsupported auth method {other:#x}"),
    }
}

async fn socks5_client_connect<S>(stream: &mut S, host: &str, port: u16) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let req = build_socks5_cmd(0x01, host, port)?;
    stream.write_all(&req).await?;
    let _ = read_socks5_reply(stream).await?;
    Ok(())
}

fn build_socks5_cmd(cmd: u8, host: &str, port: u16) -> Result<Vec<u8>> {
    let mut req = vec![0x05, cmd, 0x00];
    if let Ok(ip) = host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                req.push(0x01);
                req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                req.push(0x04);
                req.extend_from_slice(&v6.octets());
            }
        }
    } else {
        let b = host.as_bytes();
        if b.len() > 255 {
            anyhow::bail!("host name too long");
        }
        req.push(0x03);
        req.push(b.len() as u8);
        req.extend_from_slice(b);
    }
    req.extend_from_slice(&port.to_be_bytes());
    Ok(req)
}

#[derive(Debug, Clone)]
enum SocksAddr {
    V4(Ipv4Addr, u16),
    V6(Ipv6Addr, u16),
    Domain(String, u16),
}

impl SocksAddr {
    fn host_port(&self) -> (String, u16) {
        match self {
            SocksAddr::V4(ip, p) => (ip.to_string(), *p),
            SocksAddr::V6(ip, p) => (ip.to_string(), *p),
            SocksAddr::Domain(h, p) => (h.clone(), *p),
        }
    }

    async fn resolve_socket_addr(&self, fallback_ip: Option<IpAddr>) -> Result<SocketAddr> {
        match self {
            SocksAddr::V4(ip, p) => {
                let ip = if ip.is_unspecified() {
                    fallback_ip.unwrap_or(IpAddr::V4(*ip))
                } else {
                    IpAddr::V4(*ip)
                };
                Ok(SocketAddr::new(ip, *p))
            }
            SocksAddr::V6(ip, p) => {
                let ip = if ip.is_unspecified() {
                    fallback_ip.unwrap_or(IpAddr::V6(*ip))
                } else {
                    IpAddr::V6(*ip)
                };
                Ok(SocketAddr::new(ip, *p))
            }
            SocksAddr::Domain(h, p) => {
                let mut addrs = tokio::net::lookup_host((h.as_str(), *p)).await?;
                addrs
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("could not resolve {h}:{p}"))
            }
        }
    }

    fn write_udp_header(&self, out: &mut Vec<u8>) -> Result<()> {
        out.extend_from_slice(&[0x00, 0x00, 0x00]);
        match self {
            SocksAddr::V4(ip, p) => {
                out.push(0x01);
                out.extend_from_slice(&ip.octets());
                out.extend_from_slice(&p.to_be_bytes());
            }
            SocksAddr::V6(ip, p) => {
                out.push(0x04);
                out.extend_from_slice(&ip.octets());
                out.extend_from_slice(&p.to_be_bytes());
            }
            SocksAddr::Domain(h, p) => {
                let b = h.as_bytes();
                if b.len() > 255 {
                    anyhow::bail!("host name too long");
                }
                out.push(0x03);
                out.push(b.len() as u8);
                out.extend_from_slice(b);
                out.extend_from_slice(&p.to_be_bytes());
            }
        }
        Ok(())
    }
}

async fn read_socks5_addr<S>(stream: &mut S, atyp: u8) -> Result<SocksAddr>
where
    S: AsyncRead + Unpin,
{
    match atyp {
        0x01 => {
            let mut b = [0u8; 6];
            tokio::time::timeout(HOP_TIMEOUT, stream.read_exact(&mut b)).await??;
            Ok(SocksAddr::V4(
                Ipv4Addr::new(b[0], b[1], b[2], b[3]),
                u16::from_be_bytes([b[4], b[5]]),
            ))
        }
        0x04 => {
            let mut b = [0u8; 18];
            tokio::time::timeout(HOP_TIMEOUT, stream.read_exact(&mut b)).await??;
            let mut ip = [0u8; 16];
            ip.copy_from_slice(&b[..16]);
            Ok(SocksAddr::V6(
                Ipv6Addr::from(ip),
                u16::from_be_bytes([b[16], b[17]]),
            ))
        }
        0x03 => {
            let mut len = [0u8; 1];
            tokio::time::timeout(HOP_TIMEOUT, stream.read_exact(&mut len)).await??;
            let mut buf = vec![0u8; len[0] as usize + 2];
            tokio::time::timeout(HOP_TIMEOUT, stream.read_exact(&mut buf)).await??;
            let host = String::from_utf8_lossy(&buf[..len[0] as usize]).into_owned();
            let port = u16::from_be_bytes([buf[len[0] as usize], buf[len[0] as usize + 1]]);
            Ok(SocksAddr::Domain(host, port))
        }
        other => anyhow::bail!("unsupported SOCKS5 ATYP {other:#x}"),
    }
}

async fn read_socks5_reply<S>(stream: &mut S) -> Result<SocksAddr>
where
    S: AsyncRead + Unpin,
{
    let mut hdr = [0u8; 4];
    tokio::time::timeout(HOP_TIMEOUT, stream.read_exact(&mut hdr))
        .await
        .context("SOCKS5 reply timeout")??;
    if hdr[0] != 0x05 {
        anyhow::bail!("not SOCKS5 reply");
    }
    if hdr[1] != 0x00 {
        anyhow::bail!("SOCKS5 request refused (code {:#x})", hdr[1]);
    }
    read_socks5_addr(stream, hdr[3]).await
}

/// Strip one SOCKS5 UDP header and return the remaining payload slice.
fn strip_socks5_udp_header(pkt: &[u8]) -> Result<&[u8]> {
    if pkt.len() < 4 {
        anyhow::bail!("malformed SOCKS5 UDP packet");
    }
    if pkt[2] != 0x00 {
        anyhow::bail!("fragmented SOCKS5 UDP packets are unsupported");
    }
    let header_len = match pkt[3] {
        0x01 => 4 + 4 + 2,
        0x04 => 4 + 16 + 2,
        0x03 => {
            if pkt.len() < 5 {
                anyhow::bail!("truncated SOCKS5 UDP domain");
            }
            5 + pkt[4] as usize + 2
        }
        other => anyhow::bail!("unsupported SOCKS5 UDP ATYP {other:#x}"),
    };
    if pkt.len() < header_len {
        anyhow::bail!("truncated SOCKS5 UDP packet");
    }
    Ok(&pkt[header_len..])
}

async fn handle_http_tunnel_client(
    mut client: TcpStream,
    sys: Arc<SystemProxy>,
    target: Arc<ProxyEntry>,
    wrap_tls: bool,
) -> Result<()> {
    let mut upstream = connect_via_sys(&sys, &target.host, target.port).await?;
    if wrap_tls {
        let cfg = crate::space::proxy::tls::reqwest_tls()?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(cfg));
        let host = target.host.trim_start_matches('[').trim_end_matches(']').to_string();
        let server_name = rustls::pki_types::ServerName::try_from(host)
            .map_err(|_| anyhow::anyhow!("invalid TLS server name: {}", target.host))?;
        let mut tls_stream = tokio::time::timeout(HOP_TIMEOUT, connector.connect(server_name, upstream))
            .await
            .context("HTTPS proxy TLS handshake timeout")??;
        let _ = tokio::io::copy_bidirectional(&mut client, &mut tls_stream).await;
    } else {
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    }
    Ok(())
}

async fn handle_socks5_client(
    mut client: TcpStream,
    sys: Arc<SystemProxy>,
    target: Arc<ProxyEntry>,
    expected_user: String,
    expected_pass: String,
) -> Result<()> {
    // 1. Client greeting
    let mut g = [0u8; 2];
    tokio::time::timeout(HOP_TIMEOUT, client.read_exact(&mut g)).await??;
    if g[0] != 0x05 {
        anyhow::bail!("client is not SOCKS5");
    }
    let mut methods = vec![0u8; g[1] as usize];
    tokio::time::timeout(HOP_TIMEOUT, client.read_exact(&mut methods)).await??;
    if !methods.contains(&0x02) {
        let _ = client.write_all(&[0x05, 0xFF]).await;
        anyhow::bail!("client did not offer user/pass auth");
    }
    client.write_all(&[0x05, 0x02]).await?;

    // 2. Verify ephemeral local token
    let mut ver_ulen = [0u8; 2];
    tokio::time::timeout(HOP_TIMEOUT, client.read_exact(&mut ver_ulen)).await??;
    let mut user = vec![0u8; ver_ulen[1] as usize];
    tokio::time::timeout(HOP_TIMEOUT, client.read_exact(&mut user)).await??;
    let mut plen = [0u8; 1];
    tokio::time::timeout(HOP_TIMEOUT, client.read_exact(&mut plen)).await??;
    let mut pass = vec![0u8; plen[0] as usize];
    tokio::time::timeout(HOP_TIMEOUT, client.read_exact(&mut pass)).await??;
    if ver_ulen[0] != 0x01 || user != expected_user.as_bytes() || pass != expected_pass.as_bytes() {
        let _ = client.write_all(&[0x01, 0x01]).await;
        anyhow::bail!("local relay auth mismatch");
    }
    client.write_all(&[0x01, 0x00]).await?;

    // 3. Client command
    let mut req_hdr = [0u8; 4];
    tokio::time::timeout(HOP_TIMEOUT, client.read_exact(&mut req_hdr)).await??;
    if req_hdr[0] != 0x05 {
        anyhow::bail!("bad SOCKS5 request");
    }
    let cmd = req_hdr[1];
    let dst = read_socks5_addr(&mut client, req_hdr[3]).await?;

    match cmd {
        0x01 => {
            // CONNECT: open tunnel sys -> target -> dst
            let (dst_host, dst_port) = dst.host_port();
            let mut upstream = match connect_via_sys(&sys, &target.host, target.port).await {
                Ok(s) => s,
                Err(e) => {
                    let _ = client.write_all(&[0x05, 0x01, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
                    return Err(e);
                }
            };
            if let Err(e) = socks5_client_auth(&mut upstream, &target.username, &target.password).await {
                let _ = client.write_all(&[0x05, 0x01, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
                return Err(e);
            }
            if let Err(e) = socks5_client_connect(&mut upstream, &dst_host, dst_port).await {
                let _ = client.write_all(&[0x05, 0x01, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
                return Err(e);
            }
            client
                .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await?;
            let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            Ok(())
        }
        0x03 => {
            // UDP_ASSOCIATE: only valid for SOCKS5 -> SOCKS5 dual hop.
            if sys.kind != ProxyKind::Socks5 {
                let _ = client
                    .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                    .await;
                return Ok(());
            }
            handle_socks5_udp_dual_hop(client, sys, target).await
        }
        _ => {
            let _ = client
                .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            Ok(())
        }
    }
}

/// SOCKS5 -> SOCKS5 dual-hop UDP relay:
/// - Control TCP #1: UDP_ASSOCIATE directly on `sys` -> `sys_udp_addr`
/// - Control TCP #2: TCP tunnel `sys -> target`, auth to `target`, UDP_ASSOCIATE -> `target_udp_addr`
/// - Local UDP socket on `127.0.0.1:0` <-> `sys_udp_addr` with double SOCKS5 UDP encapsulation.
async fn handle_socks5_udp_dual_hop(
    mut client_tcp: TcpStream,
    sys: Arc<SystemProxy>,
    target: Arc<ProxyEntry>,
) -> Result<()> {
    // Hop 1: UDP_ASSOCIATE on system proxy
    let mut sys_udp_ctrl = tokio::time::timeout(
        HOP_TIMEOUT,
        TcpStream::connect((sys.host.as_str(), sys.port)),
    )
    .await
    .context("system proxy UDP control connect timeout")??;
    socks5_client_auth(&mut sys_udp_ctrl, &sys.username, &sys.password).await?;
    sys_udp_ctrl
        .write_all(&[0x05, 0x03, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;
    let sys_peer_ip = sys_udp_ctrl.peer_addr().ok().map(|a| a.ip());
    let sys_bnd = read_socks5_reply(&mut sys_udp_ctrl).await?;
    let sys_udp_addr = sys_bnd.resolve_socket_addr(sys_peer_ip).await?;

    // Hop 2: UDP_ASSOCIATE on target proxy via system proxy TCP tunnel
    let mut target_udp_ctrl = connect_via_sys(&sys, &target.host, target.port).await?;
    socks5_client_auth(&mut target_udp_ctrl, &target.username, &target.password).await?;
    target_udp_ctrl
        .write_all(&[0x05, 0x03, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;
    let target_bnd = read_socks5_reply(&mut target_udp_ctrl).await?;
    // If target returned 0.0.0.0 / loopback, use target.host with returned port.
    let target_udp_hdr_addr = match target_bnd {
        SocksAddr::V4(ip, port)
            if ip.is_unspecified() || ip.is_loopback() || ip.is_private() =>
        {
            if let Ok(t_ip) = target.host.parse::<IpAddr>() {
                match t_ip {
                    IpAddr::V4(v4) => SocksAddr::V4(v4, port),
                    IpAddr::V6(v6) => SocksAddr::V6(v6, port),
                }
            } else {
                SocksAddr::Domain(target.host.clone(), port)
            }
        }
        SocksAddr::V6(ip, port) if ip.is_unspecified() || ip.is_loopback() => {
            SocksAddr::Domain(target.host.clone(), port)
        }
        other => other,
    };

    // Bind local UDP socket for client and upstream UDP socket for sys
    let local_udp = UdpSocket::bind("127.0.0.1:0").await?;
    let local_port = local_udp.local_addr()?.port();
    let up_udp = UdpSocket::bind(if sys_udp_addr.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" }).await?;

    // Tell client our local loopback UDP endpoint
    let mut reply = vec![0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1];
    reply.extend_from_slice(&local_port.to_be_bytes());
    client_tcp.write_all(&reply).await?;

    let mut client_addr: Option<SocketAddr> = None;
    let mut c_buf = vec![0u8; 65535];
    let mut u_buf = vec![0u8; 65535];
    let mut ctrl_buf_c = [0u8; 16];
    let mut ctrl_buf_s = [0u8; 16];
    let mut ctrl_buf_t = [0u8; 16];
    let mut outer_prefix = Vec::with_capacity(64);
    target_udp_hdr_addr.write_udp_header(&mut outer_prefix)?;

    loop {
        tokio::select! {
            // Any TCP control channel closing ends the UDP association (RFC 1928 §7).
            r = client_tcp.read(&mut ctrl_buf_c) => {
                if matches!(r, Ok(0) | Err(_)) { break; }
            }
            r = sys_udp_ctrl.read(&mut ctrl_buf_s) => {
                if matches!(r, Ok(0) | Err(_)) { break; }
            }
            r = target_udp_ctrl.read(&mut ctrl_buf_t) => {
                if matches!(r, Ok(0) | Err(_)) { break; }
            }
            // Client -> sys -> target: wrap client's SOCKS5 UDP packet inside sys's SOCKS5 UDP header targeting target_udp
            r = local_udp.recv_from(&mut c_buf) => {
                let Ok((n, from)) = r else { break };
                if !from.ip().is_loopback() { continue; }
                client_addr = Some(from);
                let mut wrapped = Vec::with_capacity(outer_prefix.len() + n);
                wrapped.extend_from_slice(&outer_prefix);
                wrapped.extend_from_slice(&c_buf[..n]);
                let _ = up_udp.send_to(&wrapped, sys_udp_addr).await;
            }
            // target -> sys -> client: strip outer sys SOCKS5 UDP header, forward inner target SOCKS5 UDP packet to client
            r = up_udp.recv_from(&mut u_buf) => {
                let Ok((n, _)) = r else { break };
                let Some(dest) = client_addr else { continue };
                if let Ok(inner) = strip_socks5_udp_header(&u_buf[..n]) {
                    let _ = local_udp.send_to(inner, dest).await;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn chains_http_system_proxy_to_socks5_target() {
        // Echo target server
        let echo_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_port = echo_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = echo_listener.accept().await.unwrap();
            let mut buf = [0u8; 4];
            s.read_exact(&mut buf).await.unwrap();
            s.write_all(&buf).await.unwrap();
        });

        // Mock SOCKS5 target proxy (accepts user "u", pass "p", connects to dst)
        let target_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target_port = target_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = target_listener.accept().await.unwrap();
            let mut g = [0u8; 4];
            c.read_exact(&mut g).await.unwrap();
            c.write_all(&[0x05, 0x02]).await.unwrap();
            let mut a = [0u8; 5]; // 01 01 'u' 01 'p'
            c.read_exact(&mut a).await.unwrap();
            assert_eq!(&a, &[0x01, 0x01, b'u', 0x01, b'p']);
            c.write_all(&[0x01, 0x00]).await.unwrap();
            let mut req = [0u8; 4];
            c.read_exact(&mut req).await.unwrap();
            let dst = read_socks5_addr(&mut c, req[3]).await.unwrap();
            let (h, p) = dst.host_port();
            let mut out = TcpStream::connect((h.as_str(), p)).await.unwrap();
            c.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await.unwrap();
            let _ = tokio::io::copy_bidirectional(&mut c, &mut out).await;
        });

        // Mock HTTP CONNECT system proxy
        let sys_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let sys_port = sys_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = sys_listener.accept().await.unwrap();
            let mut buf = vec![0u8; 512];
            let n = c.read(&mut buf).await.unwrap();
            let line = String::from_utf8_lossy(&buf[..n]);
            let hp = line.split_whitespace().nth(1).unwrap().to_string();
            let mut out = TcpStream::connect(hp).await.unwrap();
            c.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await.unwrap();
            let _ = tokio::io::copy_bidirectional(&mut c, &mut out).await;
        });

        let sys = SystemProxy {
            kind: ProxyKind::Http,
            host: "127.0.0.1".into(),
            port: sys_port,
            username: String::new(),
            password: String::new(),
            raw: format!("127.0.0.1:{sys_port}"),
        };
        let target = ProxyEntry {
            id: "t1".into(),
            name: "t1".into(),
            kind: ProxyKind::Socks5,
            host: "127.0.0.1".into(),
            port: target_port,
            username: "u".into(),
            password: "p".into(),
            country: String::new(),
            notes: String::new(),
        };

        let relay = start_relay(sys, target).await.unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", relay.local_entry.port)).await.unwrap();
        socks5_client_auth(&mut client, &relay.local_entry.username, &relay.local_entry.password)
            .await
            .unwrap();
        socks5_client_connect(&mut client, "127.0.0.1", echo_port)
            .await
            .unwrap();
        client.write_all(b"ping").await.unwrap();
        let mut resp = [0u8; 4];
        client.read_exact(&mut resp).await.unwrap();
        assert_eq!(&resp, b"ping");
    }
}
