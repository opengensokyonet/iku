//! Field names, values and sections of `iku_semantics`, the fields it reads
//! (`Content-Length`, `Host`, `TE`, `Connection`, `Cookie`) and the fields
//! of the Capsule Protocol, compared with RFC 9110, RFC 9114 §4.2 and RFC
//! 9297 §3.
//!
//! Input: `[mode, c0, c1, bytes...]`. An even `mode` checks `bytes` as one
//! name, value, token, method, protocol and status code, cut by `c0` and
//! `c1` into the three chunks of a segmented value. An odd `mode` reads
//! `bytes` as the lines of a field section, separated by LF. A line is
//! `[selector, value...]`: the low 4 bits of the selector choose a name from
//! a list, and 15 a name that the line gives before `=`; the next 2 bits
//! choose the indexing policy. `c0` chooses a status code.
//!
//! Checked: each constructor accepts exactly what the grammar of RFC 9110
//! accepts and reports the first byte that breaks it, contiguous or
//! segmented; lines are found by case-insensitive name and combined with
//! commas (§5.3); list members are split outside quoted strings (§5.6.1,
//! §5.6.4); `Content-Length` (§8.6), `Host` (§7.2), `TE` (§10.1.4) and
//! `Connection` (§7.6.1) read as an independent reading does, and setting a
//! field replaces its lines in place with the strictest policy; cookie lines
//! join with `; ` (RFC 9114 §4.2.1); and a message of the Capsule Protocol is
//! recognized and checked as RFC 9297 §3.2 and §3.4 say.
#![no_main]

use bytes::Bytes;
use iku_capsule::{
    CapsuleMessageFieldError, check_capsule_message_fields, response_uses_capsule_protocol,
    uses_capsule_protocol,
};
use iku_fuzz::{segmented, sf, uri};
use iku_semantics::{
    connection,
    content_length::{ContentLength, ContentLengthError, ContentLengthKey},
    field::{
        Field as _, FieldIndexing, FieldLine, FieldLineWithoutIndexing, FieldName, FieldSection,
        FieldValue, FieldValueError, LowercaseFieldNameError, ParseField as _, SetField as _, list,
    },
    head::{
        HeadTypes, HttpRequestControl, IndexedHeadTypes, IndexedHttpRequestControl, ResponseHead,
    },
    host::{HostField, HostFieldError, HostKey},
    method::Method,
    protocol::Protocol,
    status::{StatusClass, StatusCode},
    te,
    token::Token,
};
use libfuzzer_sys::fuzz_target;

struct Indexed;
struct Plain;

impl HeadTypes for Indexed {
    type RequestControl = IndexedHttpRequestControl;
    type ResponseControl = iku_semantics::field::WithIndexing<StatusCode>;
    type FieldLine = FieldLine;
}

impl IndexedHeadTypes for Indexed {
    type Plain = Plain;
}

impl HeadTypes for Plain {
    type RequestControl = HttpRequestControl;
    type ResponseControl = StatusCode;
    type FieldLine = FieldLineWithoutIndexing;
}

fn is_tchar(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

fn is_token(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|&b| is_tchar(b))
}

fn is_ows(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

fn is_control(byte: u8) -> bool {
    byte != b'\t' && (byte < 0x20 || byte == 0x7f)
}

fn is_field_value(bytes: &[u8]) -> bool {
    !bytes.first().copied().is_some_and(is_ows)
        && !bytes.last().copied().is_some_and(is_ows)
        && !bytes.iter().copied().any(is_control)
}

fn check_scalars(bytes: &[u8], c0: u8, c1: u8) {
    let owned = || Bytes::copy_from_slice(bytes);
    let chunked = || segmented(bytes, c0, c1);

    let name = FieldName::new(owned());
    assert_eq!(name.is_ok(), is_token(bytes));
    if let Ok(name) = &name {
        assert_eq!(name.as_bytes(), bytes.to_ascii_lowercase());
    }
    let uppercase = bytes.iter().position(u8::is_ascii_uppercase);
    match FieldName::from_lowercase(chunked()) {
        Ok(lower) => {
            assert!(uppercase.is_none() && is_token(bytes));
            assert_eq!(lower, name.unwrap());
        }
        Err(LowercaseFieldNameError::Uppercase { index }) => assert_eq!(Some(index), uppercase),
        Err(LowercaseFieldNameError::Invalid { .. }) => {
            assert!(uppercase.is_none() && !is_token(bytes));
        }
    }

    let value = FieldValue::new(owned());
    let segmented_value = FieldValue::new(chunked());
    assert_eq!(value.as_ref().err(), segmented_value.as_ref().err());
    match value {
        Ok(value) => {
            assert!(is_field_value(bytes));
            assert_eq!(value, segmented_value.unwrap());
        }
        Err(FieldValueError::LeadingWhitespace) => {
            assert!(bytes.first().copied().is_some_and(is_ows));
        }
        Err(FieldValueError::ControlCharacter { index, character }) => {
            assert_eq!(bytes.iter().position(|&b| is_control(b)), Some(index));
            assert_eq!(bytes[index], character.byte());
        }
        Err(FieldValueError::TrailingWhitespace) => {
            assert!(bytes.last().copied().is_some_and(is_ows));
            assert!(!bytes.iter().copied().any(is_control));
        }
    }

    assert_eq!(Token::new(chunked()).is_ok(), is_token(bytes));
    match Method::new(chunked()) {
        Ok(method) => {
            assert!(is_token(bytes));
            assert_eq!(method, Method::new(owned()).unwrap());
            // Methods are case-sensitive (RFC 9110 §9.1).
            assert_eq!(method == Method::CONNECT, bytes == b"CONNECT");
            let safe = [&b"GET"[..], b"HEAD", b"OPTIONS", b"TRACE"].contains(&bytes);
            assert_eq!(method.is_safe(), safe);
            assert_eq!(
                method.is_idempotent(),
                safe || bytes == b"PUT" || bytes == b"DELETE"
            );
        }
        Err(_) => assert!(!is_token(bytes)),
    }

    // protocol = protocol-name ["/" protocol-version] (RFC 9110 §7.8).
    let slash = bytes.iter().position(|&b| b == b'/');
    let valid = match slash {
        Some(at) => is_token(&bytes[..at]) && is_token(&bytes[at + 1..]),
        None => is_token(bytes),
    };
    let protocol = Protocol::new(chunked());
    assert_eq!(protocol.is_ok(), valid);
    if let Ok(protocol) = protocol {
        let at = slash.unwrap_or(bytes.len());
        // The name is compared without case, the version with it (§7.8).
        let mut other = bytes.to_ascii_uppercase();
        let expected = other[at..] == bytes[at..];
        assert_eq!(
            protocol == Protocol::new(Bytes::from(other.clone())).unwrap(),
            expected
        );
        other[at..].copy_from_slice(&bytes[at..]);
        assert!(protocol == Protocol::new(Bytes::from(other)).unwrap());
    }

    let digits = bytes.len() == 3 && bytes.iter().all(u8::is_ascii_digit);
    let status = StatusCode::parse(bytes);
    assert_eq!(status.is_ok(), digits && (b'1'..=b'5').contains(&bytes[0]));
    if let Ok(status) = status {
        assert_eq!(status.to_ascii_digits(), bytes);
        assert_eq!(StatusCode::new(status.get()), Ok(status));
        let class = [
            StatusClass::Informational,
            StatusClass::Successful,
            StatusClass::Redirection,
            StatusClass::ClientError,
            StatusClass::ServerError,
        ];
        assert_eq!(status.class(), class[usize::from(bytes[0] - b'1')]);
    }
}

/// The members of a list-based value: split at the commas that are not in a
/// quoted string, without surrounding whitespace and without empty ones.
fn members(value: &[u8]) -> Vec<&[u8]> {
    let mut cuts = Vec::new();
    let mut at = 0;
    while at < value.len() {
        match value[at] {
            b',' => cuts.push(at),
            b'"' => {
                at += 1;
                while at < value.len() && value[at] != b'"' {
                    at += 1 + usize::from(value[at] == b'\\');
                }
            }
            _ => {}
        }
        at += 1;
    }
    cuts.push(value.len());
    let mut start = 0;
    let mut out = Vec::new();
    for cut in cuts {
        let member = trim_ows(&value[start..cut]);
        start = cut + 1;
        if !member.is_empty() {
            out.push(member);
        }
    }
    out
}

/// The members of a `Connection` line. Each is a token, which has no quoted
/// string (§7.6.1), so every comma ends a member.
fn connection_members(value: &[u8]) -> Vec<&[u8]> {
    value
        .split(|&b| b == b',')
        .map(trim_ows)
        .filter(|member| !member.is_empty())
        .collect()
}

fn trim_ows(mut bytes: &[u8]) -> &[u8] {
    while let Some(rest) = bytes.strip_prefix(b" ").or(bytes.strip_prefix(b"\t")) {
        bytes = rest;
    }
    while let Some(rest) = bytes.strip_suffix(b" ").or(bytes.strip_suffix(b"\t")) {
        bytes = rest;
    }
    bytes
}

const NAMES: [&str; 15] = [
    "content-length",
    "host",
    "te",
    "connection",
    "cookie",
    "set-cookie",
    "keep-alive",
    "proxy-connection",
    "transfer-encoding",
    "upgrade",
    "content-type",
    "capsule-protocol",
    "authorization",
    "x-a",
    "X-A",
];

struct Line {
    name: Vec<u8>,
    value: Vec<u8>,
    indexing: FieldIndexing,
}

fn read_lines(bytes: &[u8]) -> Vec<Line> {
    bytes
        .split(|&b| b == b'\n')
        .take(24)
        .filter_map(|line| {
            let (&selector, mut value) = line.split_first()?;
            let name = match NAMES.get(usize::from(selector & 0x0f)) {
                Some(name) => name.as_bytes(),
                None => {
                    let at = value.iter().position(|&b| b == b'=')?;
                    let name = &value[..at];
                    value = &value[at + 1..];
                    name
                }
            };
            let indexing = [
                FieldIndexing::Allow,
                FieldIndexing::NoInsert,
                FieldIndexing::Never,
                FieldIndexing::Allow,
            ][usize::from(selector >> 4 & 3)];
            (is_token(name) && is_field_value(value)).then(|| Line {
                name: name.to_ascii_lowercase(),
                value: value.to_vec(),
                indexing,
            })
        })
        .collect()
}

fn value_of(bytes: &[u8]) -> FieldValue {
    FieldValue::new(Bytes::copy_from_slice(bytes)).unwrap()
}

fn line_of(line: &Line) -> FieldLine {
    FieldLine {
        name: FieldName::new(Bytes::copy_from_slice(&line.name)).unwrap(),
        value: value_of(&line.value),
        indexing: line.indexing,
    }
}

type Parts = (Vec<u8>, Vec<u8>, FieldIndexing);

fn parts(section: &FieldSection) -> Vec<Parts> {
    section
        .iter()
        .map(|line| {
            (
                line.name().as_bytes().to_vec(),
                line.value().as_bytes().to_vec(),
                line.indexing,
            )
        })
        .collect()
}

fn expected_parts<'a>(lines: impl IntoIterator<Item = &'a Line>) -> Vec<Parts> {
    lines
        .into_iter()
        .map(|l| (l.name.clone(), l.value.clone(), l.indexing))
        .collect()
}

fn values<'a>(lines: &'a [Line], name: &str) -> Vec<&'a [u8]> {
    lines
        .iter()
        .filter(|l| l.name == name.as_bytes())
        .map(|l| &l.value[..])
        .collect()
}

/// The lines after all lines of `name` are replaced by one of `value` where the
/// first one was, or at the end, with the strictest of their policies.
fn replaced(lines: &[Line], name: &str, value: &[u8]) -> Vec<Parts> {
    let old = || lines.iter().filter(|l| l.name == name.as_bytes());
    let indexing = if old().any(|l| l.indexing == FieldIndexing::Never) {
        FieldIndexing::Never
    } else if old().any(|l| l.indexing == FieldIndexing::NoInsert) {
        FieldIndexing::NoInsert
    } else {
        FieldIndexing::Allow
    };
    let new = (name.as_bytes().to_vec(), value.to_vec(), indexing);
    let mut out = Vec::new();
    let mut placed = false;
    for line in lines {
        if line.name != name.as_bytes() {
            out.extend(expected_parts([line]));
        } else if !placed {
            out.push(new.clone());
            placed = true;
        }
    }
    if !placed {
        out.push(new);
    }
    out
}

fn check_content_length(lines: &[Line], section: &FieldSection, c0: u8, c1: u8) {
    let values = values(lines, "content-length");
    let ours = ContentLength::from_fields(section);
    let chunked = ContentLengthKey::parse_field(
        values
            .iter()
            .map(|v| FieldValue::new(segmented(v, c0, c1)).unwrap()),
    );
    assert_eq!(ours, chunked);
    let all: Vec<&[u8]> = values.iter().flat_map(|v| members(v)).collect();
    let number = |m: &[u8]| {
        m.iter().all(u8::is_ascii_digit).then(|| {
            m.iter().try_fold(0u64, |n, d| {
                n.checked_mul(10)?.checked_add(u64::from(d - b'0'))
            })
        })
    };
    let first = all.first().and_then(|m| number(m).flatten());
    let bad = all
        .iter()
        .position(|m| number(m).flatten().is_none_or(|n| Some(n) != first));
    match ours {
        Ok(None) => assert!(values.is_empty()),
        Ok(Some(length)) => {
            assert!(bad.is_none());
            assert_eq!(Some(length.get()), first);
            let mut set = section.clone();
            set.set_field(ContentLengthKey, length).unwrap();
            let text = length.get().to_string();
            assert_eq!(
                parts(&set),
                replaced(lines, "content-length", text.as_bytes())
            );
            assert_eq!(ContentLength::from_fields(&set), Ok(Some(length)));
        }
        Err(ContentLengthError::Empty) => assert!(!values.is_empty() && all.is_empty()),
        Err(ContentLengthError::NotDecimal {
            member,
            index,
            byte,
        }) => {
            assert_eq!(Some(member), bad);
            assert_eq!(all[member][index], byte);
            assert!(!byte.is_ascii_digit());
            assert!(all[member][..index].iter().all(u8::is_ascii_digit));
        }
        Err(ContentLengthError::OutOfRange { member }) => {
            assert_eq!(Some(member), bad);
            assert!(all[member].len() >= 20);
        }
        Err(ContentLengthError::DifferentValues {
            member,
            first: a,
            second,
        }) => {
            assert_eq!(Some(member), bad);
            assert_eq!((Some(a), Some(Some(second))), (first, number(all[member])));
        }
    }
}

fn check_host(lines: &[Line], section: &FieldSection) {
    let values = values(lines, "host");
    let ours = HostField::from_fields(section);
    assert_eq!(
        ours,
        HostKey::parse_field(values.iter().map(|v| value_of(v)))
    );
    match ours {
        Ok(None) => assert!(values.is_empty()),
        Ok(Some(host)) => {
            let [value] = values[..] else {
                panic!("a host of {} lines", values.len());
            };
            match &host {
                HostField::Empty => assert!(value.is_empty()),
                HostField::Authority(authority) => {
                    let reference = uri::authority(value).expect("an authority");
                    assert_eq!(authority.port(), reference.port);
                    assert_eq!(authority.to_bytes(), reference.written());
                }
            }
            let mut set = section.clone();
            set.set_field(HostKey, host.clone()).unwrap();
            let written = uri::authority(value).map_or_else(Vec::new, |a| a.written());
            assert_eq!(parts(&set), replaced(lines, "host", &written));
            assert_eq!(HostField::from_fields(&set), Ok(Some(host)));
        }
        Err(HostFieldError::Repeated) => assert!(values.len() > 1),
        Err(HostFieldError::InvalidAuthority { .. }) => {
            assert_eq!(values.len(), 1);
            assert!(!values[0].is_empty() && uri::authority(values[0]).is_none());
        }
    }
}

const SPECIFIC: [&str; 6] = [
    "connection",
    "proxy-connection",
    "keep-alive",
    "te",
    "transfer-encoding",
    "upgrade",
];

fn check_connection(lines: &[Line], section: &FieldSection) {
    let trailers_only = values(lines, "te")
        .iter()
        .flat_map(|v| members(v))
        .all(|m| m.eq_ignore_ascii_case(b"trailers"));
    assert_eq!(te::has_member_other_than_trailers(section), !trailers_only);

    let mut options = connection::options(section);
    let mut listed = Vec::new();
    for (line, value) in values(lines, "connection").iter().enumerate() {
        for (member, bytes) in connection_members(value).iter().enumerate() {
            let option = options.next().expect("an option");
            match option {
                Ok(token) => {
                    assert!(is_token(bytes));
                    assert_eq!(token.as_bytes(), *bytes);
                    listed.push(bytes.to_ascii_lowercase());
                }
                Err(error) => {
                    assert_eq!((error.line(), error.member()), (line, member));
                    let index = error.character_error().index();
                    assert_eq!(bytes.iter().position(|&b| !is_tchar(b)), Some(index));
                }
            }
        }
    }
    assert!(options.next().is_none());
    drop(options);

    let mut removed = section.clone();
    connection::remove_connection_specific(&mut removed);
    let kept = lines.iter().filter(|line| {
        !SPECIFIC.iter().any(|name| name.as_bytes() == line.name) && !listed.contains(&line.name)
    });
    assert_eq!(parts(&removed), expected_parts(kept));
    for line in section.iter() {
        assert_eq!(
            connection::is_connection_specific(line.name()),
            SPECIFIC
                .iter()
                .any(|n| n.as_bytes() == line.name().as_bytes())
        );
    }
}

fn check_capsule_fields(lines: &[Line], section: &FieldSection, status: StatusCode) {
    let has = |name| !values(lines, name).is_empty();
    let expected = if has("content-length") {
        Err(CapsuleMessageFieldError::ContentLength)
    } else if has("content-type") {
        Err(CapsuleMessageFieldError::ContentType)
    } else if has("transfer-encoding") {
        Err(CapsuleMessageFieldError::TransferEncoding)
    } else {
        Ok(())
    };
    assert_eq!(check_capsule_message_fields(section), expected);

    let used = matches!(
        values(lines, "capsule-protocol")[..],
        [value] if sf::item(value).is_some_and(|i| i.bare == sf::Bare::Boolean(true))
    );
    assert_eq!(uses_capsule_protocol(section), used);
    let head = ResponseHead::<Indexed> {
        control: iku_semantics::field::WithIndexing {
            value: status,
            indexing: FieldIndexing::Allow,
        },
        fields: section.clone(),
    };
    let allowed = status.get() == 101 || status.get() / 100 == 2;
    match response_uses_capsule_protocol(&head) {
        Ok(uses) => {
            assert_eq!(uses, allowed && used);
            assert!(!uses || !(204..=206).contains(&status.get()));
        }
        Err(error) => {
            assert!(used && (204..=206).contains(&status.get()));
            assert_eq!(error.status(), status);
        }
    }

    // The cookie lines join into one with "; " where the first one was.
    let cookies = values(lines, "cookie");
    let joined = cookies.join(&b"; "[..]);
    let mut first = true;
    let expected: Vec<(Vec<u8>, Vec<u8>)> = lines
        .iter()
        .filter_map(|line| {
            if line.name != b"cookie" {
                return Some((line.name.clone(), line.value.clone()));
            }
            core::mem::take(&mut first).then(|| (line.name.clone(), joined.clone()))
        })
        .collect();
    match head.try_into_plain() {
        Ok(plain) => {
            assert!(is_field_value(&joined));
            let ours: Vec<_> = plain
                .fields()
                .iter()
                .map(|l| (l.name().as_bytes().to_vec(), l.value().as_bytes().to_vec()))
                .collect();
            assert_eq!(ours, expected);
        }
        Err(_) => assert!(cookies.len() > 1 && !is_field_value(&joined)),
    }
}

fn check_section(bytes: &[u8], c0: u8, c1: u8) {
    let lines = read_lines(bytes);
    let section: FieldSection = lines.iter().map(line_of).collect();
    for spelled in NAMES {
        let name = FieldName::from_static(spelled).unwrap();
        let lower = spelled.to_ascii_lowercase();
        let values = values(&lines, &lower);
        assert_eq!(section.contains(&name), !values.is_empty());
        let found: Vec<&[u8]> = section.get_all(&name).map(|v| v.as_bytes()).collect();
        assert_eq!(found, values);
        match section.combined(&name) {
            Ok(combined) => {
                assert_ne!(lower, "set-cookie");
                // Lines joined with a comma alone are always a field value: no
                // line starts or ends with whitespace, and the comma adds
                // none. Only Set-Cookie cannot be combined.
                assert_eq!(
                    combined.map(|v| v.as_bytes().to_vec()),
                    (!values.is_empty()).then(|| values.join(&b","[..]))
                );
            }
            Err(_) => assert_eq!(lower, "set-cookie"),
        }
        let mut removed = section.clone();
        assert_eq!(removed.remove_all(&name), values.len());
        let kept = lines.iter().filter(|l| l.name != lower.as_bytes());
        assert_eq!(parts(&removed), expected_parts(kept));
    }
    for line in &lines {
        let ours: Vec<&[u8]> = list::members(&line.value).collect();
        assert_eq!(ours, members(&line.value));
    }
    check_content_length(&lines, &section, c0, c1);
    check_host(&lines, &section);
    check_connection(&lines, &section);
    let status = [101, 200, 204, 205, 206, 299, 100, 304][usize::from(c0 % 8)];
    check_capsule_fields(&lines, &section, StatusCode::new(status).unwrap());
}

fuzz_target!(|data: &[u8]| {
    let [mode, c0, c1, bytes @ ..] = data else {
        return;
    };
    if mode % 2 == 0 {
        check_scalars(bytes, *c0, *c1);
    } else if bytes.len() <= 2048 {
        check_section(bytes, *c0, *c1);
    }
});
