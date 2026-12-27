//! Authorities (RFC 3986 §3.2) as HTTP uses them.

use crate::chars::{
    InvalidPercentEncodingError, display_octets, hash_octets, is_sub_delim, is_unreserved,
    octets_eq, percent_digits,
};
use crate::codec::{Lowercase, PortSuffix};
use crate::scheme::Scheme;
use bytes::{Buf, Bytes, buf::IntoIter};
use core::fmt;
use core::hash::Hash;
use core::net::{Ipv4Addr, Ipv6Addr};
use core::str::FromStr;
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// An authority: a host and an optional port (RFC 3986 §3.2), as the target
/// URI of an `http` or `https` request, the target of CONNECT and the `Host`
/// field carry it.
///
/// It holds no userinfo (RFC 9110 §4.2.4) and the host is never empty
/// (§4.2.1). The original spelling is retained. Hosts compare ASCII
/// case-insensitively (RFC 3986 §3.2.2), and ports compare by number.
/// An empty port is the same as no port (§3.2.3).
///
/// The percent-encoded bytes of a registered name are UTF-8. RFC 3986 §3.2.2
/// allows nothing else to those who produce a URI, and an authority that was
/// received can be sent on.
///
/// [`AsBuf::as_buf`] borrows the original sequence. [`Authority::to_bytes`]
/// writes the lowercase host followed by the port in decimal when present.
#[derive(Clone)]
pub struct Authority<D: AsBuf = Bytes> {
    data: D,
    /// Length of the host, including brackets for IP literals.
    host_len: usize,
    kind: HostKind,
    port: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum HostKind {
    RegName,
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr),
    IpFuture,
}

/// The host of an [`Authority`] (RFC 3986 §3.2.2).
/// Text preserves its spelling and compares without regard to ASCII case.
#[derive(Clone, Copy, Debug, Eq)]
pub enum Host<'a> {
    /// A registered name as written, possibly percent-encoded.
    RegName(&'a [u8]),
    /// An IPv4 address.
    Ipv4(Ipv4Addr),
    /// An IPv6 address, written in brackets.
    Ipv6(Ipv6Addr),
    /// An `IPvFuture` literal as written, without its brackets.
    IpFuture(&'a [u8]),
}

impl PartialEq for Host<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::RegName(a), Self::RegName(b)) | (Self::IpFuture(a), Self::IpFuture(b)) => {
                a.eq_ignore_ascii_case(b)
            }
            (Self::Ipv4(a), Self::Ipv4(b)) => a == b,
            (Self::Ipv6(a), Self::Ipv6(b)) => a == b,
            _ => false,
        }
    }
}

impl Authority {
    /// Reads and copies an authority from a byte slice.
    ///
    /// # Errors
    ///
    /// As [`Authority::from_data`].
    pub fn new(bytes: &[u8]) -> Result<Self, AuthorityError> {
        let Authority {
            data,
            host_len,
            kind,
            port,
        } = Authority::from_data(bytes)?;
        Ok(Self {
            data: Bytes::copy_from_slice(data),
            host_len,
            kind,
            port,
        })
    }
}

impl<D: AsBuf> Authority<D> {
    /// Reads an authority, `host [ ":" port ]`, and retains its storage and
    /// spelling.
    ///
    /// The host is an IP literal in brackets (an IPv6 address or an
    /// `IPvFuture`), an IPv4 address, or a registered name. Text that matches
    /// the IPv4 grammar is an IPv4 address (RFC 3986 §3.2.2).
    ///
    /// # Errors
    ///
    /// [`AuthorityError`] for the rule that the bytes in `data` break.
    pub fn from_data(data: D) -> Result<Self, AuthorityError> {
        let input = data.as_buf();
        let len = input.remaining();
        let literal = input.chunk().first() == Some(&b'[');
        let delimiter = if literal { b']' } else { b':' };
        let mut boundary = None;
        for (index, byte) in IntoIter::new(input).enumerate() {
            if byte == b'@' {
                return Err(AuthorityError::Userinfo {
                    source: UserinfoNotAllowedError { index },
                });
            }
            if byte == delimiter {
                boundary.get_or_insert(index);
            }
        }

        let (host_len, kind) = if literal {
            let close = boundary.ok_or(AuthorityError::UnclosedIpLiteral)?;
            let mut input = data.as_buf();
            input.advance(1);
            (close + 1, ip_literal(input.take(close - 1), close)?)
        } else {
            let host_len = boundary.unwrap_or(len);
            if host_len == 0 {
                return EmptyHostSnafu.fail();
            }
            (host_len, reg_name_or_ipv4(&data, host_len)?)
        };

        let port = {
            let mut tail = data.as_buf();
            tail.advance(host_len);
            let mut tail = IntoIter::new(tail);
            match tail.next() {
                None => None,
                Some(b':') => port_at(tail, host_len + 1)?,
                Some(_) => {
                    return Err(AuthorityError::AfterIpLiteral {
                        source: TextAfterIpLiteralError { index: host_len },
                    });
                }
            }
        };
        Ok(Self {
            data,
            host_len,
            kind,
            port,
        })
    }

    /// The host, with borrowed text as written, if the cursor can yield a slice.
    pub fn host<'a>(&'a self) -> Host<'a>
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        match self.kind {
            HostKind::RegName => Host::RegName(self.host_bytes()),
            HostKind::Ipv4(address) => Host::Ipv4(address),
            HostKind::Ipv6(address) => Host::Ipv6(address),
            HostKind::IpFuture => Host::IpFuture(&self.host_bytes()[1..self.host_len - 1]),
        }
    }

    /// The bytes of the host as written, with the brackets of any IP literal,
    /// if the cursor can yield a slice.
    pub fn host_bytes<'a>(&'a self) -> &'a [u8]
    where
        D::Buf<'a>: Into<&'a [u8]>,
    {
        let input: &[u8] = self.as_buf().into();
        &input[..self.host_len]
    }

    fn host_buf(&self) -> impl Buf + '_ {
        self.as_buf().take(self.host_len)
    }

    /// Whether `self` and `other` are the same authority in a URI of
    /// `scheme`, compared after the normalizations of RFC 3986 §6.2.2 and
    /// §6.2.3, as comparing `Host` with `:authority` needs (RFC 9113 §8.3.1,
    /// RFC 9114 §4.3.1).
    ///
    /// No port, and the default port of the scheme, are the same
    /// ([`Scheme::default_port`]). In a registered name, a percent-encoded
    /// unreserved character is the same as the character (§6.2.2.2). IP
    /// addresses are compared as addresses, so `[::1]` and `[0:0::1]` are the
    /// same, which goes beyond the syntax-based normalization of §6.2.2.
    /// Hosts of different kinds are different: a registered name that
    /// decodes to the text of an IPv4 address, such as `127.0.0.%31`, is
    /// distinct from that address.
    ///
    /// `==` compares only the host spelling ignoring case and the port number.
    pub fn eq_normalized<E: AsBuf, S: AsBuf>(
        &self,
        other: &Authority<E>,
        scheme: &Scheme<S>,
    ) -> bool {
        let default_port = scheme.default_port();
        if self.port.or(default_port) != other.port.or(default_port) {
            return false;
        }
        match (self.kind, other.kind) {
            (HostKind::Ipv4(a), HostKind::Ipv4(b)) => a == b,
            (HostKind::Ipv6(a), HostKind::Ipv6(b)) => a == b,
            (HostKind::RegName, HostKind::RegName) | (HostKind::IpFuture, HostKind::IpFuture) => {
                normalized_host(self.host_buf()).eq(normalized_host(other.host_buf()))
            }
            _ => false,
        }
    }

    /// The port, if the authority has a non-empty one.
    pub const fn port(&self) -> Option<u16> {
        self.port
    }

    /// A cursor over the lowercase host and, if present, the decimal port
    /// with no leading zeros.
    pub fn encoded(&self) -> impl Buf + '_ {
        Lowercase::new(self.host_buf()).chain(PortSuffix::new(self.port))
    }

    /// The number of bytes in [`Self::encoded`].
    pub fn encoded_len(&self) -> usize {
        self.host_len + PortSuffix::new(self.port).remaining()
    }

    /// The encoded authority. A lowercase host with no port or a port
    /// already in canonical form shares the original [`Bytes`] storage.
    pub fn to_bytes(&self) -> Bytes {
        let mut input = self.as_buf();
        let len = self.encoded_len();
        let chunk = input.chunk();
        // A parsed non-empty port differs in length only for leading zeros.
        // With an empty port, the host prefix alone is the encoding.
        if (self.port.is_none() || input.remaining() == len)
            && chunk.len() >= len
            && !chunk[..self.host_len].iter().any(u8::is_ascii_uppercase)
        {
            return input.copy_to_bytes(len);
        }
        let mut encoded = self.encoded();
        encoded.copy_to_bytes(len)
    }
}

impl<D: AsBuf> AsBuf for Authority<D> {
    type Buf<'a>
        = D::Buf<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.data.as_buf()
    }
}

impl<D: AsBuf, E: AsBuf> PartialEq<Authority<E>> for Authority<D> {
    fn eq(&self, other: &Authority<E>) -> bool {
        self.port == other.port
            && self.kind == other.kind
            && octets_eq::<true>(self.host_buf(), other.host_buf())
    }
}

impl<D: AsBuf> Eq for Authority<D> {}

impl<D: AsBuf> Hash for Authority<D> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        hash_octets::<true>(self.host_buf(), state);
        self.kind.hash(state);
        self.port.hash(state);
    }
}

/// The kind of an IP literal's content, `close` being the index of `]`.
fn ip_literal(mut inner: impl Buf, close: usize) -> Result<HostKind, AuthorityError> {
    if matches!(inner.chunk().first(), Some(b'v' | b'V')) {
        inner.advance(1);
        if is_ip_future(IntoIter::new(inner)) {
            return Ok(HostKind::IpFuture);
        }
        return Err(AuthorityError::InvalidIpFuture {
            source: InvalidIpFutureError { close },
        });
    }

    // At most 45 bytes with six four-digit groups and a dotted IPv4 tail.
    let mut scratch = [0; 45];
    let len = inner.remaining();
    let text = scratch.get_mut(..len).ok_or(AuthorityError::InvalidIpv6)?;
    inner.copy_to_slice(text);
    core::str::from_utf8(text)
        .ok()
        .and_then(|text| Ipv6Addr::from_str(text).ok())
        .map(HostKind::Ipv6)
        .ok_or(AuthorityError::InvalidIpv6)
}

fn is_ip_future(mut bytes: impl Iterator<Item = u8>) -> bool {
    fn address_byte(byte: u8) -> bool {
        is_unreserved(byte) || is_sub_delim(byte) || byte == b':'
    }

    // The leading `v` was consumed. A nonempty hex version precedes the dot.
    bytes.next().is_some_and(|byte| byte.is_ascii_hexdigit())
        && bytes.find(|byte| !byte.is_ascii_hexdigit()) == Some(b'.')
        && bytes.next().is_some_and(address_byte)
        && bytes.all(address_byte)
}

fn reg_name_or_ipv4(data: &impl AsBuf, host_len: usize) -> Result<HostKind, AuthorityError> {
    let mut host = data.as_buf().take(host_len);
    if (7..=15).contains(&host_len) && host.chunk()[0].is_ascii_digit() {
        // An IPv4 address needs at most 15 bytes.
        let mut scratch = [0; 15];
        let text = &mut scratch[..host_len];
        host.copy_to_slice(text);
        if let Some(address) = core::str::from_utf8(text)
            .ok()
            .and_then(|text| Ipv4Addr::from_str(text).ok())
        {
            return Ok(HostKind::Ipv4(address));
        }
        host = data.as_buf().take(host_len);
    }

    let mut bytes = IntoIter::new(host).enumerate();
    let mut utf8 = PercentEncodedUtf8::default();
    while let Some((index, byte)) = bytes.next() {
        if byte == b'%' {
            let byte = percent_digits(&mut bytes.by_ref().map(|(_, byte)| byte), index)
                .map_err(|source| AuthorityError::InvalidPercentEncoding { source })?;
            utf8.push(index, byte)?;
            continue;
        }
        utf8.end()?;
        if !(is_unreserved(byte) || is_sub_delim(byte)) {
            return Err(AuthorityError::InvalidRegNameCharacter {
                source: InvalidRegNameCharacterError { index, byte },
            });
        }
    }
    utf8.end()?;
    Ok(HostKind::RegName)
}

/// The character whose percent-encoding is being read.
#[derive(Default)]
struct PercentEncodedUtf8 {
    start: usize,
    bytes: [u8; 4],
    len: usize,
}

impl PercentEncodedUtf8 {
    fn push(&mut self, index: usize, byte: u8) -> Result<(), HostNotUtf8Error> {
        if self.len == 0 {
            self.start = index;
        }
        self.bytes[self.len] = byte;
        self.len += 1;
        match core::str::from_utf8(&self.bytes[..self.len]) {
            Ok(_) => self.len = 0,
            // Four bytes are a character or an error, so there is room left.
            Err(error) if error.error_len().is_none() => {}
            Err(_) => return self.end(),
        }
        Ok(())
    }

    fn end(&self) -> Result<(), HostNotUtf8Error> {
        if self.len == 0 {
            Ok(())
        } else {
            HostNotUtf8 { index: self.start }.fail()
        }
    }
}

/// The port number of `digits`, which starts at `start` in the authority.
fn port_at(
    digits: impl ExactSizeIterator<Item = u8>,
    start: usize,
) -> Result<Option<u16>, AuthorityError> {
    if digits.len() == 0 {
        return Ok(None);
    }
    let mut port = Some(0_u16);
    for (offset, digit) in digits.enumerate() {
        if !digit.is_ascii_digit() {
            return Err(AuthorityError::InvalidPortCharacter {
                source: InvalidPortCharacterError {
                    index: start + offset,
                    byte: digit,
                },
            });
        }
        // Invalid characters take precedence over overflow, including if
        // an invalid character follows the digit where overflow occurred.
        port = port.and_then(|value| value.checked_mul(10)?.checked_add(u16::from(digit - b'0')));
    }
    port.map(Some).ok_or(AuthorityError::PortOutOfRange {
        source: PortOutOfRangeError { index: start },
    })
}

impl<D: AsBuf> fmt::Display for Authority<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        display_octets::<true>(self.host_buf(), f)?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        Ok(())
    }
}

impl<D: AsBuf> fmt::Debug for Authority<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Authority({self})")
    }
}

/// Lowercase the host and decode percent-encoded unreserved characters.
fn normalized_host(host: impl Buf) -> impl Iterator<Item = u8> {
    let mut bytes = IntoIter::new(host);
    core::iter::from_fn(move || {
        let byte = bytes.next()?.to_ascii_lowercase();
        let mut output = [byte, 0, 0];
        let mut len = 1;
        if byte == b'%' {
            // Construction checked both hex digits of each percent encoding.
            let high = bytes.next()?.to_ascii_lowercase();
            let low = bytes.next()?.to_ascii_lowercase();
            let decoded = (hex_value(high) << 4) | hex_value(low);
            if is_unreserved(decoded) {
                output[0] = decoded.to_ascii_lowercase();
            } else {
                output = [byte, high, low];
                len = 3;
            }
        }
        Some(output.into_iter().take(len))
    })
    .flatten()
}

/// The value of a hexadecimal digit in lowercase.
const fn hex_value(digit: u8) -> u8 {
    match digit {
        b'0'..=b'9' => digit - b'0',
        _ => digit - b'a' + 10,
    }
}

/// The bytes are not an authority that HTTP accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum AuthorityError {
    /// The authority holds userinfo (`@`), which RFC 9110 §4.2.4 deprecates.
    #[snafu(transparent)]
    Userinfo {
        /// Where the first `@` is.
        source: UserinfoNotAllowedError,
    },
    /// The host is empty (RFC 9110 §4.2.1).
    #[snafu(display("an authority has an empty host"))]
    EmptyHost,
    /// An IP literal has no closing bracket.
    #[snafu(display("an IP literal has no closing bracket"))]
    UnclosedIpLiteral,
    /// An IP literal holds neither an IPv6 address nor an `IPvFuture`.
    #[snafu(display("an IP literal is not an IPv6 address"))]
    InvalidIpv6,
    /// An IP literal that starts with `v` is not an `IPvFuture`.
    #[snafu(display("an IP literal is not a valid IPvFuture"))]
    InvalidIpFuture {
        /// Where the literal ends.
        source: InvalidIpFutureError,
    },
    /// Something other than `:` and a port follows an IP literal.
    #[snafu(transparent)]
    AfterIpLiteral {
        /// Where the offending text starts.
        source: TextAfterIpLiteralError,
    },
    /// A byte that a registered name cannot hold.
    #[snafu(display("a registered name holds a byte it cannot"))]
    InvalidRegNameCharacter {
        /// Which byte, and where.
        source: InvalidRegNameCharacterError,
    },
    /// A `%` is not followed by two hexadecimal digits.
    #[snafu(display("a registered name holds a malformed percent-encoding"))]
    InvalidPercentEncoding {
        /// Where the `%` is in the authority.
        source: InvalidPercentEncodingError,
    },
    /// The percent-encoded bytes of a registered name are not UTF-8.
    #[snafu(transparent)]
    HostNotUtf8 {
        /// Where the first of them is.
        source: HostNotUtf8Error,
    },
    /// A port holds something other than digits.
    #[snafu(display("a port holds a byte that is not a digit"))]
    InvalidPortCharacter {
        /// Which byte, and where.
        source: InvalidPortCharacterError,
    },
    /// The port is above 65535.
    #[snafu(transparent)]
    PortOutOfRange {
        /// Where the port starts.
        source: PortOutOfRangeError,
    },
}

/// An authority holds userinfo (`@`), which RFC 9110 §4.2.4 deprecates.
///
/// It is constructed only when the check fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("userinfo at {index}: an authority holds an `@`"))]
#[snafu(context(suffix(false)))]
pub struct UserinfoNotAllowedError {
    index: usize,
}

impl UserinfoNotAllowedError {
    /// Where the first `@` is in the authority.
    pub const fn index(self) -> usize {
        self.index
    }
}

/// Something other than `:` and a port follows the closing bracket of an IP
/// literal.
///
/// It is constructed only when the check fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("an IP literal is followed at {index} by something other than a port"))]
#[snafu(context(suffix(false)))]
pub struct TextAfterIpLiteralError {
    index: usize,
}

impl TextAfterIpLiteralError {
    /// Where the text after the closing bracket starts in the authority.
    pub const fn index(self) -> usize {
        self.index
    }
}

/// A port is above 65535, the largest number that fits in two octets.
///
/// It is constructed only when the check fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the port at {index} is above 65535"))]
#[snafu(context(suffix(false)))]
pub struct PortOutOfRangeError {
    index: usize,
}

impl PortOutOfRangeError {
    /// Where the first digit of the port is in the authority.
    pub const fn index(self) -> usize {
        self.index
    }
}

/// An `IPvFuture` literal breaks its grammar, `"v" 1*HEXDIG "." 1*(
/// unreserved / sub-delims / ":" )`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the IPvFuture literal ending at {close} is not valid"))]
#[snafu(context(suffix(false)))]
pub struct InvalidIpFutureError {
    close: usize,
}

impl InvalidIpFutureError {
    /// Where the closing bracket of the literal is.
    pub const fn close(self) -> usize {
        self.close
    }
}

/// A byte that a registered name cannot hold: one that is neither unreserved,
/// a sub-delimiter, nor the start of a percent-encoding (RFC 3986 §3.2.2).
///
/// It is constructed only when the check fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("byte {byte:#04x} at {index} cannot be in a registered name"))]
#[snafu(context(suffix(false)))]
pub struct InvalidRegNameCharacterError {
    index: usize,
    byte: u8,
}

impl InvalidRegNameCharacterError {
    /// Where the byte is in the authority.
    pub const fn index(self) -> usize {
        self.index
    }

    /// The byte.
    pub const fn byte(self) -> u8 {
        self.byte
    }
}

/// Percent-encoded bytes in a registered name are not UTF-8, which RFC 3986
/// §3.2.2 requires of whoever produces the name.
///
/// It is constructed only when the check fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the percent-encoding at {index} in the host is not UTF-8"))]
#[snafu(context(suffix(false)))]
pub struct HostNotUtf8Error {
    index: usize,
}

impl HostNotUtf8Error {
    /// Where the percent-encoding of the invalid character starts in the
    /// authority.
    pub const fn index(self) -> usize {
        self.index
    }
}

/// A byte in a port that is not a digit.
///
/// It is constructed only when the check fails, so its byte is never a digit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("byte {byte:#04x} at {index} in a port is not a digit"))]
#[snafu(context(suffix(false)))]
pub struct InvalidPortCharacterError {
    index: usize,
    byte: u8,
}

impl InvalidPortCharacterError {
    /// Where the byte is in the authority.
    pub const fn index(self) -> usize {
        self.index
    }

    /// The byte, not a digit.
    pub const fn byte(self) -> u8 {
        self.byte
    }
}

#[cfg(test)]
mod tests;
