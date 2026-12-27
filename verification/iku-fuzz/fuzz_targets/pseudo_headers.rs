//! Field lines collected as the pseudo-header fields of a request, an extended
//! CONNECT request or a response, compared with RFC 9114 §4.2, §4.3 and §4.4
//! and RFC 9220 (RFC 8441 §4).
//!
//! Input: `[mode, lines...]`, lines separated by LF. A line is `[selector,
//! value...]`: the low 4 bits of the selector choose a name from a list, and
//! 15 a name that the line gives before `=`; the next 2 bits choose the
//! indexing policy. A value of one byte from 0x80 chooses a value from a
//! list. `mode % 3` is a request, an extended CONNECT request or a response.
//!
//! `iku_pseudo_headers` reads the pseudo-header lines; where they stand among
//! the other lines, and trailers, are left to the HTTP version, so this target
//! hands every line that starts with `:` to the collector wherever it is.
//!
//! Checked: the collector stops at the first line that is undefined, of the
//! other kind of message, repeated or ill-formed, and names it; a set of
//! pseudo-header fields is accepted exactly when it breaks none of the rules
//! for required, forbidden and consistent fields, and a rejection names a rule
//! that is broken; accepted fields keep their values and indexing policies;
//! the request control data takes its authority from `:authority`, else from
//! `Host`, and fails only without either, for `http` and `https` or for a path
//! that starts with `//` (RFC 3986 §3.3); written as pseudo-header fields
//! again, it reads back as the same control data; and other field names are
//! checked for uppercase letters and for the connection-specific names.
#![no_main]

use bytes::{Buf, Bytes};
use iku_fuzz::uri;
use iku_pseudo_headers::{
    IntoRequestControlError, MethodField, MissingStatusError, ParsePseudoHeaderValue, Part as Http,
    Path, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart, ReadPseudoHeaderError,
    RequestPseudoHeaders, RequestPseudoHeadersError,
};
use iku_pseudo_headers_extended_connect::{ExtendedConnect, Part, RequestError};
use iku_semantics::{
    connection,
    field::{FieldIndexing, FieldName, LowercaseFieldNameError, WithIndexing},
    head::RequestControlError,
    method::Method,
    protocol::Protocol,
    status::StatusCode,
    target::TargetUriError,
};
use iku_uri::{Authority, Scheme};
use libfuzzer_sys::fuzz_target;
use nitori_hetero::{list::Concat, sum::Sum2};

type HttpFields = <Http as PseudoHeadersPart>::Fields;
type ExtendedFields = <HttpFields as Concat<<Part as PseudoHeadersPart>::Fields>>::Output;

const NAMES: [&[u8]; 15] = [
    b":method",
    b":scheme",
    b":authority",
    b":path",
    b":status",
    b":protocol",
    b":Method",
    b":unknown",
    b":",
    b"host",
    b"te",
    b"connection",
    b"x-a",
    b"X-a",
    b"upgrade",
];

const VALUES: [&[u8]; 16] = [
    b"GET",
    b"CONNECT",
    b"OPTIONS",
    b"*",
    b"https",
    b"HTTP",
    b"coap+x",
    b"Example.com",
    b"example.com:443",
    b"/",
    b"/a?b",
    b"200",
    b"websocket",
    b"connect-udp/1",
    b"",
    b"connect",
];

#[derive(Debug)]
struct Line {
    name: Vec<u8>,
    value: Vec<u8>,
    indexing: FieldIndexing,
}

fn read_lines(bytes: &[u8]) -> Vec<Line> {
    bytes
        .split(|&b| b == b'\n')
        .take(16)
        .filter_map(|line| {
            let (&selector, mut value) = line.split_first()?;
            let name = match NAMES.get(usize::from(selector & 0x0f)) {
                Some(name) => *name,
                None => {
                    let at = value.iter().position(|&b| b == b'=')?;
                    let name = &value[..at];
                    value = &value[at + 1..];
                    name
                }
            };
            if let [choice @ 0x80..=0x8f] = *value {
                value = VALUES[usize::from(choice - 0x80)];
            }
            let indexing = [
                FieldIndexing::Allow,
                FieldIndexing::NoInsert,
                FieldIndexing::Never,
                FieldIndexing::Allow,
            ][usize::from(selector >> 4 & 3)];
            Some(Line {
                name: name.to_vec(),
                value: value.to_vec(),
                indexing,
            })
        })
        .collect()
}

fn is_token(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

fn is_valid(name: &[u8], value: &[u8]) -> bool {
    match name {
        b":method" => is_token(value),
        b":scheme" => uri::is_scheme(value),
        b":authority" => uri::authority(value).is_some(),
        b":path" => value == b"*" || uri::is_path_and_query(value),
        b":status" => {
            value.len() == 3
                && matches!(value[0], b'1'..=b'5')
                && value.iter().all(u8::is_ascii_digit)
        }
        b":protocol" => {
            let mut parts = value.splitn(2, |&b| b == b'/');
            parts.all(is_token)
        }
        _ => unreachable!("an undefined name has no value"),
    }
}

/// The values of the pseudo-header fields of a message that the collector
/// accepts line by line.
#[derive(Default)]
struct Seen<'a>(Vec<&'a Line>);

impl<'a> Seen<'a> {
    fn get(&self, name: &[u8]) -> Option<&'a Line> {
        self.0.iter().copied().find(|l| l.name == name)
    }
}

fn check_cursor(name: &[u8], mut cursor: impl Buf, len: usize, owned: &Bytes) {
    assert_eq!(len, owned.len());
    let mut rest = owned.as_ref();
    while !rest.is_empty() {
        assert_eq!(cursor.remaining(), rest.len());
        let chunk = cursor.chunk();
        assert!(!chunk.is_empty());
        rest = rest
            .strip_prefix(chunk)
            .expect("cursor matches the owned encoding");
        if matches!(name, b":scheme" | b":authority") {
            cursor.advance(chunk.len());
        } else {
            // Unmodified chunks come from Bytes or static storage, even
            // for the asterisk and the three digits of a status code.
            let start = chunk.as_ptr();
            let part = cursor.copy_to_bytes(chunk.len());
            assert_eq!(part.as_ptr(), start);
        }
    }
    assert_eq!(cursor.remaining(), 0);
    assert!(cursor.chunk().is_empty());
}

// Check every accepted value, even when the rest of the section is invalid.
fn check_value(name: &[u8], input: Bytes) {
    let mid = input.len() / 2;
    let parts = input.slice(..mid).chain(input.slice(mid..));
    macro_rules! compare {
        ($ty:ident) => {{
            let value = $ty::parse_value(input.clone()).unwrap();
            let segmented = $ty::parse_value(parts).unwrap();
            let owned = value.to_bytes();
            assert_eq!(segmented.to_bytes(), owned);
            check_cursor(name, value.encoded(), value.encoded_len(), &owned);
            check_cursor(name, segmented.encoded(), segmented.encoded_len(), &owned);
            owned
        }};
    }
    let owned = match name {
        b":method" => compare!(Method),
        b":scheme" => compare!(Scheme),
        b":authority" => compare!(Authority),
        b":path" => compare!(Path),
        b":status" => compare!(StatusCode),
        b":protocol" => compare!(Protocol),
        _ => unreachable!("only defined pseudo-headers can be collected"),
    };
    match name {
        b":scheme" => assert_eq!(owned, input.to_ascii_lowercase()),
        b":authority" => assert_eq!(owned, written_authority(&input)),
        _ => assert_eq!(owned, input),
    }
    // Status digits and the asterisk use static storage. An empty port
    // leaves just the host prefix, which can still be shared.
    if name == b":status" || (name == b":path" && input.as_ref() == b"*") {
        return;
    }
    if !owned.is_empty()
        && (owned == input
            || (name == b":authority" && input.strip_suffix(b":") == Some(owned.as_ref())))
    {
        assert_eq!(owned.as_ptr(), input.as_ptr());
    }
}

/// Feeds the pseudo-header lines to the collector and checks each outcome.
/// `None` once a line has failed.
fn collect<'a, F>(
    lines: &'a [Line],
    kind: PseudoHeaderKind,
    extended: bool,
    mut read: impl FnMut(usize, &Line, Bytes) -> Result<(), ReadPseudoHeaderError<F>>,
) -> Option<Seen<'a>> {
    let mut seen = Seen::default();
    for (index, line) in lines.iter().enumerate() {
        if !line.name.starts_with(b":") {
            continue;
        }
        let value = Bytes::copy_from_slice(&line.value);
        let result = read(index, line, value.clone());
        let of_kind = match &line.name[..] {
            b":method" | b":scheme" | b":authority" | b":path" => Some(PseudoHeaderKind::Request),
            b":protocol" if extended => Some(PseudoHeaderKind::Request),
            b":status" => Some(PseudoHeaderKind::Response),
            _ => None,
        };
        let Some(of_kind) = of_kind else {
            assert!(matches!(
                result,
                Err(ReadPseudoHeaderError::Unknown { line: at, ref name })
                    if at == index && name[..] == line.name[..]
            ));
            return None;
        };
        let expected_failure = if of_kind != kind {
            "kind"
        } else if seen.get(&line.name).is_some() {
            "duplicate"
        } else if !is_valid(&line.name, &line.value) {
            "value"
        } else {
            assert!(result.is_ok(), "rejected {line:?}");
            check_value(&line.name, value);
            seen.0.push(line);
            continue;
        };
        let error = result.expect_err("accepted an ill-formed line");
        assert_eq!(error.line(), index);
        let failure = match error {
            ReadPseudoHeaderError::Unknown { .. } => "unknown",
            ReadPseudoHeaderError::WrongKind { .. } => "kind",
            ReadPseudoHeaderError::Duplicate { .. } => "duplicate",
            ReadPseudoHeaderError::InvalidValue { .. } => "value",
        };
        assert_eq!(failure, expected_failure, "{line:?}");
        return None;
    }
    Some(seen)
}

/// The rules of RFC 9114 §4.3.1 and §4.4 and of RFC 8441 §4 that the fields of
/// a request break.
fn broken(seen: &Seen<'_>) -> Vec<&'static str> {
    let mut broken = Vec::new();
    let mut rule = |is_broken: bool, name| {
        if is_broken {
            broken.push(name);
        }
    };
    let Some(method) = seen.get(b":method") else {
        return vec!["method"];
    };
    let connect = method.value == b"CONNECT";
    let http = seen
        .get(b":scheme")
        .is_some_and(|s| uri::default_port(&s.value).is_some());
    let scheme = seen.get(b":scheme").is_some();
    let path = seen.get(b":path");
    let authority = seen.get(b":authority");
    let extended = seen.get(b":protocol").is_some();
    if extended {
        rule(!connect, "protocol without CONNECT");
    }
    if connect && !extended {
        rule(scheme, "CONNECT with scheme");
        rule(path.is_some(), "CONNECT with path");
        rule(authority.is_none(), "CONNECT without authority");
        rule(
            authority.is_some_and(|a| uri::authority(&a.value).unwrap().port.is_none()),
            "CONNECT without port",
        );
    } else {
        rule(!scheme, "scheme");
        rule(path.is_none(), "path");
        rule(
            path.is_some_and(|p| p.value == b"*") && method.value != b"OPTIONS",
            "asterisk",
        );
        rule(
            http && path.is_some_and(|p| p.value.is_empty()),
            "empty path",
        );
    }
    broken
}

fn rule_of(error: &RequestPseudoHeadersError) -> &'static str {
    use RequestPseudoHeadersError as E;
    match error {
        E::MissingMethod => "method",
        E::ConnectWithScheme => "CONNECT with scheme",
        E::ConnectWithPath => "CONNECT with path",
        E::ConnectWithoutAuthority => "CONNECT without authority",
        E::MissingScheme => "scheme",
        E::MissingPath => "path",
        E::EmptyPath { .. } => "empty path",
        E::InconsistentRequest {
            source: RequestControlError::ConnectWithoutPort,
        } => "CONNECT without port",
        E::InconsistentRequest {
            source: RequestControlError::AsteriskWithoutOptions,
        } => "asterisk",
        E::InconsistentRequest { .. } => "another inconsistency",
    }
}

fn written_authority(value: &[u8]) -> Vec<u8> {
    uri::authority(value).unwrap().written()
}

/// The pseudo-header lines that `headers` are written as, each value and
/// indexing policy checked against the line that was read. The authority comes
/// from `:authority`, else from `Host`.
fn write_request(
    headers: &RequestPseudoHeaders,
    seen: &Seen<'_>,
    host: Option<&Line>,
) -> Vec<Line> {
    let mut out = Vec::new();
    let mut line = |name: &str, value: Vec<u8>, indexing| {
        out.push(Line {
            name: name.into(),
            value,
            indexing,
        });
    };
    let read = |name: &[u8]| seen.get(name).unwrap();
    let authority_source = seen.get(b":authority").or(host);
    match headers {
        RequestPseudoHeaders::Standard {
            method,
            scheme,
            authority,
            path,
        } => {
            assert_eq!(method.value.as_bytes(), read(b":method").value);
            assert_eq!(method.indexing, read(b":method").indexing);
            assert_eq!(scheme.value.as_bytes(), read(b":scheme").value);
            assert_eq!(scheme.indexing, read(b":scheme").indexing);
            assert_eq!(path.value.as_bytes(), read(b":path").value);
            assert_eq!(path.indexing, read(b":path").indexing);
            line(":method", method.value.to_bytes().to_vec(), method.indexing);
            let value = scheme.value.to_bytes().to_vec();
            line(":scheme", value, scheme.indexing);
            assert_eq!(authority.is_some(), authority_source.is_some());
            if let Some(authority) = authority {
                let source = authority_source.unwrap();
                assert_eq!(authority.indexing, source.indexing);
                let value = authority.value.to_bytes().to_vec();
                assert_eq!(value, written_authority(&source.value));
                line(":authority", value, authority.indexing);
            }
            line(":path", path.value.to_bytes().to_vec(), path.indexing);
        }
        RequestPseudoHeaders::Connect {
            method_indexing,
            authority,
        } => {
            assert_eq!(*method_indexing, read(b":method").indexing);
            line(":method", b"CONNECT".to_vec(), *method_indexing);
            let value = authority.value.to_bytes().to_vec();
            assert_eq!(value, written_authority(&read(b":authority").value));
            assert_eq!(authority.indexing, read(b":authority").indexing);
            line(":authority", value, authority.indexing);
        }
        RequestPseudoHeaders::Asterisk {
            method_indexing,
            scheme,
            authority,
            path_indexing,
        } => {
            assert_eq!(*method_indexing, read(b":method").indexing);
            assert_eq!(scheme.value.as_bytes(), read(b":scheme").value);
            assert_eq!(scheme.indexing, read(b":scheme").indexing);
            assert_eq!(read(b":path").value, b"*");
            assert_eq!(*path_indexing, read(b":path").indexing);
            line(":method", b"OPTIONS".to_vec(), *method_indexing);
            line(":scheme", scheme.value.to_bytes().to_vec(), scheme.indexing);
            assert_eq!(authority.is_some(), authority_source.is_some());
            if let Some(authority) = authority {
                let source = authority_source.unwrap();
                assert_eq!(authority.indexing, source.indexing);
                let value = authority.value.to_bytes().to_vec();
                assert_eq!(value, written_authority(&source.value));
                line(":authority", value, authority.indexing);
            }
            line(":path", b"*".to_vec(), *path_indexing);
        }
    }
    out
}

fn write_extended(headers: &ExtendedConnect, seen: &Seen<'_>, host: Option<&Line>) -> Vec<Line> {
    let read = |name: &[u8]| seen.get(name).unwrap();
    assert_eq!(headers.method_indexing, read(b":method").indexing);
    assert_eq!(headers.protocol.value.as_bytes(), read(b":protocol").value);
    assert_eq!(headers.protocol.indexing, read(b":protocol").indexing);
    assert_eq!(headers.scheme.value.as_bytes(), read(b":scheme").value);
    assert_eq!(headers.scheme.indexing, read(b":scheme").indexing);
    assert_eq!(headers.path.value.as_bytes(), read(b":path").value);
    assert_eq!(headers.path.indexing, read(b":path").indexing);
    let line = |name: &str, value: Vec<u8>, indexing| Line {
        name: name.into(),
        value,
        indexing,
    };
    let scheme = headers.scheme.value.to_bytes().to_vec();
    let mut out = vec![
        line(":method", b"CONNECT".to_vec(), headers.method_indexing),
        line(
            ":protocol",
            headers.protocol.value.to_bytes().to_vec(),
            headers.protocol.indexing,
        ),
        line(":scheme", scheme, headers.scheme.indexing),
        line(
            ":path",
            headers.path.value.to_bytes().to_vec(),
            headers.path.indexing,
        ),
    ];
    let source = seen.get(b":authority").or(host);
    assert_eq!(headers.authority.is_some(), source.is_some());
    if let Some(authority) = &headers.authority {
        let source = source.unwrap();
        assert_eq!(authority.indexing, source.indexing);
        let value = authority.value.to_bytes().to_vec();
        assert_eq!(value, written_authority(&source.value));
        out.push(line(":authority", value, authority.indexing));
    }
    out
}

/// The rule that the target of an accepted request breaks for want of an
/// authority. With one, a path may start with `//`, as in the URI
/// `https://a//b`.
fn broken_target(seen: &Seen<'_>, host: Option<&Line>) -> Option<&'static str> {
    if seen.get(b":authority").or(host).is_some() {
        return None;
    }
    let http = seen
        .get(b":scheme")
        .is_some_and(|s| uri::default_port(&s.value).is_some());
    let double_slash = seen
        .get(b":path")
        .is_some_and(|p| p.value.starts_with(b"//"));
    if http {
        Some("authority")
    } else {
        double_slash.then_some("double slash")
    }
}

fn host_authority(host: Option<&Line>) -> Option<WithIndexing<Authority>> {
    host.map(|line| WithIndexing {
        value: Authority::new(&line.value).unwrap(),
        indexing: line.indexing,
    })
}

fn check_request(lines: &[Line], host: Option<&Line>) {
    let mut collector =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    let Some(seen) = collect(
        lines,
        PseudoHeaderKind::Request,
        false,
        |index, line, value| collector.read_field(index, &line.name, value, line.indexing),
    ) else {
        return;
    };
    let broken = broken(&seen);
    let headers = match Http::request(collector) {
        Ok(headers) => headers,
        Err(error) => {
            assert!(broken.contains(&rule_of(&error)), "{error:?} {broken:?}");
            return;
        }
    };
    assert!(broken.is_empty(), "accepted: {broken:?}");
    check_headers(headers, &seen, host);
}

/// An accepted request: its control data, and what it is written as.
fn check_headers(headers: RequestPseudoHeaders, seen: &Seen<'_>, host: Option<&Line>) {
    let broken = broken_target(seen, host);
    let control = match headers.into_control(host_authority(host)) {
        Ok(control) => control,
        Err(error) => {
            let rule = match error {
                IntoRequestControlError::MissingAuthority { .. } => "authority",
                IntoRequestControlError::DoubleSlashPath { .. } => "double slash",
                error => panic!("{error:?}"),
            };
            assert_eq!(Some(rule), broken);
            return;
        }
    };
    assert_eq!(broken, None);
    let written = write_request(&RequestPseudoHeaders::from(&control), seen, host);
    let mut collector =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Request).unwrap();
    for (index, line) in written.iter().enumerate() {
        let value = Bytes::copy_from_slice(&line.value);
        collector
            .read_field(index, &line.name, value, line.indexing)
            .expect("written headers are read");
    }
    let again = Http::request(collector).expect("written headers are a request");
    assert_eq!(again.into_control(None).unwrap(), control);
}

fn check_extended(lines: &[Line], host: Option<&Line>) {
    let new = || PseudoHeaderCollector::<ExtendedFields>::new(PseudoHeaderKind::Request).unwrap();
    let mut collector = new();
    let Some(seen) = collect(
        lines,
        PseudoHeaderKind::Request,
        true,
        |index, line, value| collector.read_field(index, &line.name, value, line.indexing),
    ) else {
        return;
    };
    let broken = broken(&seen);
    let headers = match Part::request(collector) {
        Ok(headers) => headers,
        Err(error) => {
            let rule = match &error {
                RequestError::Http { source } => rule_of(source),
                RequestError::ProtocolWithoutConnect => "protocol without CONNECT",
            };
            assert!(broken.contains(&rule), "{error:?} {broken:?}");
            return;
        }
    };
    assert!(broken.is_empty(), "accepted: {broken:?}");
    let headers = match headers {
        Sum2::V0(headers) => {
            assert!(seen.get(b":protocol").is_none());
            check_headers(headers, &seen, host);
            return;
        }
        Sum2::V1(headers) => headers,
        Sum2::Next(never) => match never {},
    };
    let broken = broken_target(&seen, host);
    let control = match headers.into_control(host_authority(host)) {
        Ok(control) => control,
        Err(error) => {
            let rule = match error {
                TargetUriError::MissingAuthority { .. } => "authority",
                TargetUriError::DoubleSlashPath { .. } => "double slash",
                error => panic!("{error:?}"),
            };
            assert_eq!(Some(rule), broken);
            return;
        }
    };
    assert_eq!(broken, None);
    let written = write_extended(&ExtendedConnect::from(&control), &seen, host);
    let mut collector = new();
    for (index, line) in written.iter().enumerate() {
        let value = Bytes::copy_from_slice(&line.value);
        collector
            .read_field(index, &line.name, value, line.indexing)
            .expect("written headers are read");
    }
    let Ok(Sum2::V1(again)) = Part::request(collector) else {
        panic!("written headers are not an extended CONNECT");
    };
    assert!(again.into_control(None).unwrap() == control);
}

fn check_response(lines: &[Line]) {
    let mut collector =
        PseudoHeaderCollector::<HttpFields>::new(PseudoHeaderKind::Response).unwrap();
    let Some(seen) = collect(
        lines,
        PseudoHeaderKind::Response,
        false,
        |index, line, value| collector.read_field(index, &line.name, value, line.indexing),
    ) else {
        return;
    };
    assert!(collector.get::<MethodField, _>().is_none());
    match Http::response(collector) {
        Ok(status) => {
            let line = seen.get(b":status").expect("a status");
            assert_eq!(status.value.to_bytes()[..], line.value);
            assert_eq!(status.indexing, line.indexing);
        }
        Err(MissingStatusError) => assert!(seen.get(b":status").is_none()),
    }
}

/// The names of the other lines (RFC 9114 §4.2).
fn check_other_names(lines: &[Line]) {
    const SPECIFIC: [&[u8]; 6] = [
        b"connection",
        b"proxy-connection",
        b"keep-alive",
        b"te",
        b"transfer-encoding",
        b"upgrade",
    ];
    for line in lines.iter().filter(|l| !l.name.starts_with(b":")) {
        let uppercase = line.name.iter().position(u8::is_ascii_uppercase);
        match FieldName::from_lowercase(Bytes::copy_from_slice(&line.name)) {
            Ok(name) => {
                assert!(uppercase.is_none() && is_token(&line.name));
                assert_eq!(
                    connection::is_connection_specific(&name),
                    SPECIFIC.contains(&&line.name[..])
                );
            }
            Err(LowercaseFieldNameError::Uppercase { index }) => {
                assert_eq!(Some(index), uppercase);
            }
            Err(LowercaseFieldNameError::Invalid { .. }) => {
                assert!(uppercase.is_none() && !is_token(&line.name));
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let [mode, bytes @ ..] = data else {
        return;
    };
    let lines = read_lines(bytes);
    check_other_names(&lines);
    // A host that the HTTP version has read: one line that is an authority.
    let mut hosts = lines.iter().filter(|l| l.name == b"host");
    let host = hosts
        .next()
        .filter(|l| hosts.next().is_none() && uri::authority(&l.value).is_some());
    match mode % 3 {
        0 => check_request(&lines, host),
        1 => check_extended(&lines, host),
        _ => check_response(&lines),
    }
});
