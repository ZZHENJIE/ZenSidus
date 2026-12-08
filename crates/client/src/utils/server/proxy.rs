//! Outbound TCP proxy tunneling for [`super::ServerClient`]: supports SOCKS5
//! (`socks5://`, `socks5h://`, or bare `host:port` for mixed ports such as
//! Clash's `127.0.0.1:7890`) and HTTP CONNECT (`http://`), with optional
//! `user:pass@` authentication. Domain targets are handed to the proxy for
//! remote resolution so local DNS poisoning cannot interfere.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use anyhow::{Context as _, bail, ensure};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

/// Hard ceiling for TCP connect + proxy tunnel handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Maximum HTTP CONNECT response header size (defends against malformed proxy
/// replies that never terminate headers).
const MAX_HTTP_HEADER_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProxyScheme {
    Socks5,
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProxyAuth {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProxySpec {
    pub scheme: ProxyScheme,
    pub host: String,
    pub port: u16,
    pub auth: Option<ProxyAuth>,
}

impl ProxySpec {
    /// Parse a user-supplied proxy address:
    /// - `socks5://[user:pass@]host:port` / `socks5h://[user:pass@]host:port`
    /// - `http://[user:pass@]host:port`
    /// - `[user:pass@]host:port` (defaults to SOCKS5; works on Clash mixed ports)
    pub(super) fn parse(raw: &str) -> anyhow::Result<Self> {
        let trimmed = raw.trim().trim_end_matches('/');
        ensure!(!trimmed.is_empty(), "proxy address is empty");

        let (scheme, rest) = if let Some((scheme_str, after)) = trimmed.split_once("://") {
            let scheme = match scheme_str.to_ascii_lowercase().as_str() {
                "socks5" | "socks5h" => ProxyScheme::Socks5,
                "http" => ProxyScheme::Http,
                other => bail!(
                    "unsupported proxy scheme {other:?} (use socks5://, socks5h://, or http://)"
                ),
            };
            (scheme, after)
        } else {
            (ProxyScheme::Socks5, trimmed)
        };

        // Strip any path segment accidentally left after the authority.
        let authority = rest.split('/').next().unwrap_or(rest);
        // Use rsplit_once so a password containing '@' still splits cleanly.
        let (auth, host_port) = match authority.rsplit_once('@') {
            Some((userinfo, hp)) => {
                let (user, pass) = userinfo.split_once(':').unwrap_or((userinfo, ""));
                (
                    Some(ProxyAuth {
                        username: user.to_string(),
                        password: pass.to_string(),
                    }),
                    hp,
                )
            }
            None => (None, authority),
        };

        let (host, port) = split_host_port(host_port)
            .with_context(|| format!("invalid proxy address {raw:?}"))?;

        Ok(Self {
            scheme,
            host,
            port,
            auth,
        })
    }

    fn dial_addr(&self) -> String {
        format_host_port(&self.host, self.port)
    }
}

/// Split `host:port` or `[ipv6]:port` into `(host, port)` with brackets stripped.
pub(super) fn split_host_port(addr: &str) -> anyhow::Result<(String, u16)> {
    let addr = addr.trim();
    let (host, port_str) = if let Some(rest) = addr.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .with_context(|| format!("missing closing ']' in {addr:?}"))?;
        let port_str = after
            .strip_prefix(':')
            .with_context(|| format!("missing port in {addr:?}"))?;
        (host, port_str)
    } else {
        let (host, port_str) = addr
            .rsplit_once(':')
            .with_context(|| format!("address must be host:port, got {addr:?}"))?;
        ensure!(
            !host.contains(':'),
            "IPv6 address must be wrapped in brackets: {addr:?}"
        );
        (host, port_str)
    };
    ensure!(!host.is_empty(), "empty host in {addr:?}");
    let port: u16 = port_str
        .parse()
        .with_context(|| format!("invalid port in {addr:?}"))?;
    ensure!(port > 0, "port must be non-zero in {addr:?}");
    Ok((host.to_string(), port))
}

fn format_host_port(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Open a TCP stream to `target_addr` (`host:port`), either directly or
/// tunneled through `proxy`. `TCP_NODELAY` is enabled on the returned socket.
pub(super) async fn connect_tcp(
    target_addr: &str,
    proxy: Option<&str>,
) -> anyhow::Result<TcpStream> {
    let connect = async {
        match proxy.map(str::trim).filter(|s| !s.is_empty()) {
            None => {
                let tcp = TcpStream::connect(target_addr)
                    .await
                    .with_context(|| format!("tcp connect {target_addr}"))?;
                tcp.set_nodelay(true)?;
                Ok(tcp)
            }
            Some(proxy_raw) => {
                let spec = ProxySpec::parse(proxy_raw)?;
                let (target_host, target_port) = split_host_port(target_addr)
                    .with_context(|| format!("invalid server address {target_addr:?}"))?;
                let proxy_addr = spec.dial_addr();
                let mut stream = TcpStream::connect(&proxy_addr)
                    .await
                    .with_context(|| format!("proxy connect {proxy_addr}"))?;
                stream.set_nodelay(true)?;
                match spec.scheme {
                    ProxyScheme::Socks5 => {
                        socks5_handshake(&mut stream, &spec.auth, &target_host, target_port)
                            .await
                            .with_context(|| {
                                format!("socks5 tunnel via {proxy_addr} to {target_addr}")
                            })?;
                    }
                    ProxyScheme::Http => {
                        http_connect_handshake(&mut stream, &spec.auth, &target_host, target_port)
                            .await
                            .with_context(|| {
                                format!("http proxy tunnel via {proxy_addr} to {target_addr}")
                            })?;
                    }
                }
                Ok(stream)
            }
        }
    };

    tokio::time::timeout(CONNECT_TIMEOUT, connect)
        .await
        .with_context(|| format!("connect timed out after {CONNECT_TIMEOUT:?}"))?
}

/// RFC 1928 / RFC 1929 SOCKS5 CONNECT handshake.
async fn socks5_handshake(
    stream: &mut TcpStream,
    auth: &Option<ProxyAuth>,
    target_host: &str,
    target_port: u16,
) -> anyhow::Result<()> {
    // 1. Method negotiation.
    if auth.is_some() {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
    }
    let mut method_reply = [0u8; 2];
    stream.read_exact(&mut method_reply).await?;
    ensure!(
        method_reply[0] == 0x05,
        "unexpected socks5 version {}",
        method_reply[0]
    );
    match method_reply[1] {
        0x00 => {}
        0x02 => {
            let auth = auth
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("proxy requested username/password auth"))?;
            let user = auth.username.as_bytes();
            let pass = auth.password.as_bytes();
            ensure!(
                user.len() <= 255 && pass.len() <= 255,
                "socks5 credentials exceed 255 bytes"
            );
            let mut buf = Vec::with_capacity(3 + user.len() + pass.len());
            buf.push(0x01);
            buf.push(user.len() as u8);
            buf.extend_from_slice(user);
            buf.push(pass.len() as u8);
            buf.extend_from_slice(pass);
            stream.write_all(&buf).await?;

            let mut auth_reply = [0u8; 2];
            stream.read_exact(&mut auth_reply).await?;
            ensure!(
                auth_reply[0] == 0x01 && auth_reply[1] == 0x00,
                "socks5 authentication rejected (status {})",
                auth_reply[1]
            );
        }
        0xFF => bail!("socks5 proxy rejected all authentication methods"),
        other => bail!("unsupported socks5 auth method 0x{other:02x}"),
    }

    // 2. CONNECT request (remote DNS via ATYP=0x03 for hostnames).
    let mut req = Vec::with_capacity(6 + target_host.len() + 1);
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(v4) = target_host.parse::<Ipv4Addr>() {
        req.push(0x01);
        req.extend_from_slice(&v4.octets());
    } else if let Ok(v6) = target_host.parse::<Ipv6Addr>() {
        req.push(0x04);
        req.extend_from_slice(&v6.octets());
    } else {
        let domain = target_host.as_bytes();
        ensure!(domain.len() <= 255, "target hostname exceeds 255 bytes");
        req.push(0x03);
        req.push(domain.len() as u8);
        req.extend_from_slice(domain);
    }
    req.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&req).await?;

    // 3. CONNECT reply.
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await?;
    ensure!(header[0] == 0x05, "unexpected socks5 version {}", header[0]);
    if header[1] != 0x00 {
        bail!("socks5 connect failed: {}", socks5_error_reason(header[1]));
    }
    match header[3] {
        0x01 => {
            let mut rest = [0u8; 6];
            stream.read_exact(&mut rest).await?;
        }
        0x04 => {
            let mut rest = [0u8; 18];
            stream.read_exact(&mut rest).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut rest = vec![0u8; usize::from(len[0]) + 2];
            stream.read_exact(&mut rest).await?;
        }
        atyp => bail!("unknown socks5 reply address type 0x{atyp:02x}"),
    }
    Ok(())
}

fn socks5_error_reason(code: u8) -> &'static str {
    match code {
        0x01 => "general SOCKS server failure",
        0x02 => "connection not allowed by ruleset",
        0x03 => "network unreachable",
        0x04 => "host unreachable",
        0x05 => "connection refused",
        0x06 => "TTL expired",
        0x07 => "command not supported",
        0x08 => "address type not supported",
        _ => "unknown error",
    }
}

/// RFC 9110 §9.3.6 HTTP CONNECT tunnel handshake.
///
/// Reads response headers byte-by-byte until `\r\n\r\n` so no bytes from the
/// tunneled protocol (TLS ServerHello / server Welcome) are ever over-read.
async fn http_connect_handshake(
    stream: &mut TcpStream,
    auth: &Option<ProxyAuth>,
    target_host: &str,
    target_port: u16,
) -> anyhow::Result<()> {
    let authority = format_host_port(target_host, target_port);
    let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(auth) = auth {
        let credentials = format!("{}:{}", auth.username, auth.password);
        req.push_str("Proxy-Authorization: Basic ");
        req.push_str(&base64_encode(credentials.as_bytes()));
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;

    let mut response = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while !response.ends_with(b"\r\n\r\n") {
        ensure!(
            response.len() < MAX_HTTP_HEADER_BYTES,
            "http proxy response header exceeded {MAX_HTTP_HEADER_BYTES} bytes"
        );
        let n = stream.read(&mut byte).await?;
        ensure!(n > 0, "http proxy closed connection during CONNECT");
        response.push(byte[0]);
    }

    let text = String::from_utf8_lossy(&response);
    let status_line = text.lines().next().unwrap_or("").trim();
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok());
    ensure!(
        matches!(status_code, Some(200..=299)),
        "http proxy rejected CONNECT: {status_line}"
    );
    Ok(())
}

/// Standard RFC 4648 base64 encoder (for HTTP `Proxy-Authorization: Basic`).
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn parses_proxy_specs() {
        let bare = ProxySpec::parse("127.0.0.1:7890").unwrap();
        assert_eq!(bare.scheme, ProxyScheme::Socks5);
        assert_eq!(bare.host, "127.0.0.1");
        assert_eq!(bare.port, 7890);
        assert!(bare.auth.is_none());

        let socks5h = ProxySpec::parse("socks5h://alice:s3cr@t@127.0.0.1:7890/").unwrap();
        assert_eq!(socks5h.scheme, ProxyScheme::Socks5);
        assert_eq!(socks5h.host, "127.0.0.1");
        assert_eq!(socks5h.port, 7890);
        assert_eq!(
            socks5h.auth,
            Some(ProxyAuth {
                username: "alice".into(),
                password: "s3cr@t".into(),
            })
        );

        let http = ProxySpec::parse("http://[::1]:7890").unwrap();
        assert_eq!(http.scheme, ProxyScheme::Http);
        assert_eq!(http.host, "::1");
        assert_eq!(http.port, 7890);

        assert!(ProxySpec::parse("https://127.0.0.1:7890").is_err());
        assert!(ProxySpec::parse("127.0.0.1").is_err());
        assert!(ProxySpec::parse("").is_err());
    }

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"alice:secret"), "YWxpY2U6c2VjcmV0");
    }

    #[tokio::test]
    async fn socks5_domain_and_auth_tunnel_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            // Greeting: ver=5, nmethods=2, [0x00, 0x02]
            let mut g = [0u8; 4];
            sock.read_exact(&mut g).await.unwrap();
            assert_eq!(g, [0x05, 0x02, 0x00, 0x02]);
            // Pick username/password auth (0x02).
            sock.write_all(&[0x05, 0x02]).await.unwrap();

            // RFC 1929 auth: [0x01, ulen, user, plen, pass]
            let mut head = [0u8; 2];
            sock.read_exact(&mut head).await.unwrap();
            assert_eq!(head[0], 0x01);
            let mut user = vec![0u8; usize::from(head[1])];
            sock.read_exact(&mut user).await.unwrap();
            let mut plen = [0u8; 1];
            sock.read_exact(&mut plen).await.unwrap();
            let mut pass = vec![0u8; usize::from(plen[0])];
            sock.read_exact(&mut pass).await.unwrap();
            assert_eq!(user, b"alice");
            assert_eq!(pass, b"secret");
            sock.write_all(&[0x01, 0x00]).await.unwrap();

            // CONNECT request: domain "jp.example.com", port 9720.
            let mut req_head = [0u8; 5];
            sock.read_exact(&mut req_head).await.unwrap();
            assert_eq!(&req_head[..4], &[0x05, 0x01, 0x00, 0x03]);
            let mut domain = vec![0u8; usize::from(req_head[4])];
            sock.read_exact(&mut domain).await.unwrap();
            let mut port = [0u8; 2];
            sock.read_exact(&mut port).await.unwrap();
            assert_eq!(domain, b"jp.example.com");
            assert_eq!(u16::from_be_bytes(port), 9720);

            // Success reply + immediate tunneled payload.
            sock.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 80])
                .await
                .unwrap();
            sock.write_all(b"HELLO").await.unwrap();
        });

        let proxy = format!("socks5://alice:secret@{addr}");
        let mut client = connect_tcp("jp.example.com:9720", Some(&proxy))
            .await
            .unwrap();
        let mut payload = [0u8; 5];
        client.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"HELLO");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn http_connect_tunnel_preserves_post_header_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut b = [0u8; 1];
            while !buf.ends_with(b"\r\n\r\n") {
                sock.read_exact(&mut b).await.unwrap();
                buf.push(b[0]);
            }
            let req = String::from_utf8(buf).unwrap();
            assert!(req.starts_with("CONNECT jp.example.com:443 HTTP/1.1\r\n"));
            assert!(req.contains("Proxy-Authorization: Basic YWxpY2U6c2VjcmV0\r\n"));

            // Send HTTP 200 and tunnel payload in the exact same write to verify
            // zero over-read.
            sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\nTUNNEL_OK")
                .await
                .unwrap();
        });

        let proxy = format!("http://alice:secret@{addr}");
        let mut client = connect_tcp("jp.example.com:443", Some(&proxy))
            .await
            .unwrap();
        let mut payload = [0u8; 9];
        client.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"TUNNEL_OK");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn http_connect_surfaces_proxy_rejection() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut b = [0u8; 1];
            while !buf.ends_with(b"\r\n\r\n") {
                sock.read_exact(&mut b).await.unwrap();
                buf.push(b[0]);
            }
            sock.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                .await
                .unwrap();
        });

        let proxy = format!("http://{addr}");
        let err = connect_tcp("jp.example.com:443", Some(&proxy))
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("407"));
    }
}
