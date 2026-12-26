//! The parts of a URI that HTTP uses, read by the ABNF of RFC 3986.
//!
//! An authority here has no userinfo (RFC 9110 §4.2.4) and no empty host
//! (§4.2.1), and its port fits in 16 bits, as TCP and UDP ports do. What the
//! percent-encodings of a registered name stand for is UTF-8 (RFC 3986 §3.2.2).

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    /// As written.
    RegName(Vec<u8>),
    Ipv4([u8; 4]),
    Ipv6([u16; 8]),
    /// As written, with its brackets.
    IpFuture(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authority {
    /// The host as written.
    pub text: Vec<u8>,
    pub host: Host,
    pub port: Option<u16>,
}

const fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

fn is_sub_delim(byte: u8) -> bool {
    b"!$&'()*+,;=".contains(&byte)
}

/// Every byte satisfies `plain` or starts a percent-encoding (§2.1).
fn is_encoded(bytes: &[u8], plain: impl Fn(u8) -> bool) -> bool {
    let mut rest = bytes;
    loop {
        rest = match rest {
            [] => return true,
            [b'%', high, low, rest @ ..] if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() => {
                rest
            }
            &[byte, ref rest @ ..] if byte != b'%' && plain(byte) => rest,
            _ => return false,
        };
    }
}

/// The octets that `bytes` stand for, whose percent-encodings are well formed.
pub fn decoded(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while let [byte, tail @ ..] = rest {
        rest = tail;
        if *byte == b'%'
            && let [high, low, tail @ ..] = rest
        {
            let digits = [*high, *low];
            let digits = std::str::from_utf8(&digits).unwrap();
            out.push(u8::from_str_radix(digits, 16).unwrap());
            rest = tail;
        } else {
            out.push(*byte);
        }
    }
    out
}

/// §3.1.
pub fn is_scheme(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
}

/// An empty path, or an absolute path with an optional query (§3.3, §3.4;
/// RFC 9110 §4.1, `absolute-path [ "?" query ]`).
pub fn is_path_and_query(bytes: &[u8]) -> bool {
    matches!(bytes, [] | [b'/', ..])
        && is_encoded(bytes, |b| {
            is_unreserved(b) || is_sub_delim(b) || b":@/?".contains(&b)
        })
}

fn dec_octet(text: &[u8]) -> Option<u8> {
    let canonical = matches!(text.len(), 1..=3)
        && text.iter().all(u8::is_ascii_digit)
        && (text.len() == 1 || text[0] != b'0');
    canonical.then(|| std::str::from_utf8(text).ok()?.parse().ok())?
}

fn ipv4(text: &[u8]) -> Option<[u8; 4]> {
    let mut parts = text.split(|&b| b == b'.');
    let mut address = [0; 4];
    for octet in &mut address {
        *octet = dec_octet(parts.next()?)?;
    }
    parts.next().is_none().then_some(address)
}

/// The groups of one side of an IPv6 address: `h16`s joined by `:`, the last
/// of which may be an IPv4 address if it ends the address.
fn groups(text: &[u8], ends_address: bool) -> Option<Vec<u16>> {
    let mut out = Vec::new();
    if text.is_empty() {
        return Some(out);
    }
    let parts: Vec<&[u8]> = text.split(|&b| b == b':').collect();
    for (index, part) in parts.iter().enumerate() {
        if part.contains(&b'.') {
            if !ends_address || index + 1 != parts.len() {
                return None;
            }
            let [a, b, c, d] = ipv4(part)?;
            out.push(u16::from_be_bytes([a, b]));
            out.push(u16::from_be_bytes([c, d]));
        } else if matches!(part.len(), 1..=4) && part.iter().all(u8::is_ascii_hexdigit) {
            out.push(u16::from_str_radix(std::str::from_utf8(part).ok()?, 16).ok()?);
        } else {
            return None;
        }
    }
    Some(out)
}

/// §3.2.2, `IPv6address`: eight groups, or fewer around one `::`.
fn ipv6(text: &[u8]) -> Option<[u16; 8]> {
    let mut address = [0; 8];
    match text.windows(2).position(|pair| pair == b"::") {
        None => {
            let all = groups(text, true)?;
            (all.len() == 8).then(|| address.copy_from_slice(&all))?;
        }
        Some(gap) => {
            let left = groups(&text[..gap], false)?;
            let right = groups(&text[gap + 2..], true)?;
            if left.len() + right.len() > 7 {
                return None;
            }
            address[..left.len()].copy_from_slice(&left);
            address[8 - right.len()..].copy_from_slice(&right);
        }
    }
    Some(address)
}

/// `IPvFuture = "v" 1*HEXDIG "." 1*( unreserved / sub-delims / ":" )`.
fn is_ip_future(text: &[u8]) -> bool {
    let [b'v' | b'V', rest @ ..] = text else {
        return false;
    };
    let digits = rest.iter().take_while(|b| b.is_ascii_hexdigit()).count();
    let Some([b'.', address @ ..]) = rest.get(digits..) else {
        return false;
    };
    digits > 0
        && !address.is_empty()
        && address
            .iter()
            .all(|&b| is_unreserved(b) || is_sub_delim(b) || b == b':')
}

/// §3.2, without userinfo.
pub fn authority(bytes: &[u8]) -> Option<Authority> {
    if bytes.contains(&b'@') {
        return None;
    }
    let (text, host, rest) = if bytes.first() == Some(&b'[') {
        let close = bytes.iter().position(|&b| b == b']')?;
        let inner = &bytes[1..close];
        let host = if is_ip_future(inner) {
            Host::IpFuture(bytes[..=close].to_vec())
        } else {
            Host::Ipv6(ipv6(inner)?)
        };
        (&bytes[..=close], host, &bytes[close + 1..])
    } else {
        let end = bytes.iter().position(|&b| b == b':').unwrap_or(bytes.len());
        let text = &bytes[..end];
        if text.is_empty() {
            return None;
        }
        // §3.2.2: an IPv4 address takes precedence over a registered name.
        let host = match ipv4(text) {
            Some(address) => Host::Ipv4(address),
            None if is_encoded(text, |b| is_unreserved(b) || is_sub_delim(b))
                && std::str::from_utf8(&decoded(text)).is_ok() =>
            {
                Host::RegName(text.to_vec())
            }
            None => return None,
        };
        (text, host, &bytes[end..])
    };
    let port = match rest {
        [] | [b':'] => None,
        [b':', digits @ ..] if digits.iter().all(u8::is_ascii_digit) => {
            let mut port = 0u32;
            for digit in digits {
                port = port * 10 + u32::from(digit - b'0');
                if port > u32::from(u16::MAX) {
                    return None;
                }
            }
            Some(port as u16)
        }
        _ => return None,
    };
    Some(Authority {
        text: text.to_vec(),
        host,
        port,
    })
}

impl Authority {
    /// The host in lowercase and the port in its shortest form (§6.2.2.1,
    /// §6.2.3).
    pub fn written(&self) -> Vec<u8> {
        let mut out = self.text.to_ascii_lowercase();
        if let Some(port) = self.port {
            out.extend(format!(":{port}").bytes());
        }
        out
    }
}

/// The default port of the schemes that HTTP defines (RFC 9110 §4.2.1,
/// §4.2.2).
pub fn default_port(scheme: &[u8]) -> Option<u16> {
    if scheme.eq_ignore_ascii_case(b"http") {
        Some(80)
    } else if scheme.eq_ignore_ascii_case(b"https") {
        Some(443)
    } else {
        None
    }
}

/// A registered name in lowercase, with the percent-encodings of unreserved
/// characters decoded (§6.2.2.1, §6.2.2.2).
fn normalized_name(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text;
    while let [byte, tail @ ..] = rest {
        rest = tail;
        if *byte == b'%'
            && let [high, low, tail @ ..] = rest
        {
            let value = |d: u8| (d as char).to_digit(16).unwrap_or(0) as u8;
            let octet = value(*high) * 16 + value(*low);
            if is_unreserved(octet) {
                out.push(octet);
            } else {
                out.extend([b'%', *high, *low]);
            }
            rest = tail;
            continue;
        }
        out.push(*byte);
    }
    out.make_ascii_lowercase();
    out
}

/// Whether two authorities are the same after the normalization of §6.2 under
/// `scheme`.
pub fn equivalent(a: &Authority, b: &Authority, scheme: &[u8]) -> bool {
    let default = default_port(scheme);
    let same_host = match (&a.host, &b.host) {
        (Host::RegName(a), Host::RegName(b)) | (Host::IpFuture(a), Host::IpFuture(b)) => {
            normalized_name(a) == normalized_name(b)
        }
        (a, b) => a == b,
    };
    same_host && a.port.or(default) == b.port.or(default)
}
