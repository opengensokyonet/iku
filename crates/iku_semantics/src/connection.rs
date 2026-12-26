//! The `Connection` field and connection-specific fields (RFC 9110 §7.6.1).
//!
//! An intermediary removes the connection-specific fields before it forwards
//! a message ([`remove_connection_specific`]). HTTP/2 and HTTP/3 treat a
//! message that holds them as malformed, `TE: trailers` excepted ([RFC 9113
//! §8.2.2], [RFC 9114 §4.2]); each version checks that with
//! [`is_connection_specific`] and [`crate::te`].
//!
//! [RFC 9113 §8.2.2]: https://www.rfc-editor.org/rfc/rfc9113.html#section-8.2.2
//! [RFC 9114 §4.2]: https://www.rfc-editor.org/rfc/rfc9114.html#section-4.2

use crate::chars::is_whitespace;
use crate::field::{Field, FieldName, FieldSection};
use crate::token::{self, InvalidTokenCharacterError, Token};
use alloc::vec::Vec;
use bytes::Bytes;
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// The fields that are connection-specific whatever `Connection` lists:
/// `Connection` itself and the ones RFC 9110 §7.6.1 names, `Proxy-Connection`,
/// `Keep-Alive`, `TE`, `Transfer-Encoding` and `Upgrade`.
const CONNECTION_SPECIFIC: [FieldName; 6] = [
    FieldName::CONNECTION,
    FieldName::PROXY_CONNECTION,
    FieldName::KEEP_ALIVE,
    FieldName::TE,
    FieldName::TRANSFER_ENCODING,
    FieldName::UPGRADE,
];

/// Whether `name` is connection-specific whatever `Connection` lists:
/// `connection`, `proxy-connection`, `keep-alive`, `te`, `transfer-encoding`
/// or `upgrade` (RFC 9110 §7.6.1).
///
/// The fields that a `Connection` line lists are connection-specific too, in
/// that message.
pub fn is_connection_specific<D: AsBuf>(name: &FieldName<D>) -> bool {
    CONNECTION_SPECIFIC
        .iter()
        .any(|candidate| candidate == name)
}

/// The options of the `Connection` lines of `fields`, in order: their
/// non-empty members, each a token (RFC 9110 §7.6.1).
///
/// The tokens share the bytes of the field values. Options are
/// case-insensitive; compare them with [`Token::eq_ignore_ascii_case`]. A
/// member that is not a token is a [`ConnectionOptionError`].
pub fn options<L: Field<ValueData = Bytes>>(
    fields: &FieldSection<L>,
) -> impl Iterator<Item = Result<Token, ConnectionOptionError>> + '_ {
    let lines = fields
        .iter()
        .filter(|line| line.name() == &FieldName::CONNECTION);
    lines.enumerate().flat_map(|(line_index, line)| {
        let bytes = line.value().clone().into_bytes();
        // A member is never empty, so only its characters need checking.
        // Do not use `crate::field::list::members`: `Connection` is
        // `#connection-option` where `connection-option = token` (RFC 9110
        // §7.6.1), which has no `quoted-string` production. Treating `"` as
        // starting a quoted string would swallow commas after a malformed
        // member and let `remove_connection_specific` miss later options.
        split_connection_options(line.value().as_bytes())
            .enumerate()
            .map(move |(position, member)| {
                token::check_characters(member)
                    .map(|()| Token::from_checked(bytes.slice_ref(member)))
                    .context(ConnectionOptionSnafu {
                        line: line_index,
                        member: position,
                    })
            })
    })
}

/// Splits a `Connection` field value at commas, trims leading and trailing
/// OWS (`SP` / `HTAB`), and skips empty members without parsing quoted strings.
fn split_connection_options(value: &[u8]) -> impl Iterator<Item = &[u8]> {
    value
        .split(|&byte| byte == b',')
        .map(trim_ows)
        .filter(|member| !member.is_empty())
}

fn trim_ows(mut bytes: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = bytes.split_first() {
        if is_whitespace(first) {
            bytes = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = bytes.split_last() {
        if is_whitespace(last) {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

/// Removes the connection-specific fields from `fields`, as an intermediary
/// does before it forwards a message (RFC 9110 §7.6.1): the fields named by an
/// option of a `Connection` line, `Connection` itself, and the fields that
/// [`is_connection_specific`] names.
///
/// This call handles one field section. An intermediary first collects the
/// valid [`options`] from the headers, then calls this function on the headers.
/// When the trailers arrive, call it on the trailers too and remove every
/// line whose name matches a saved option ignoring ASCII case. Use
/// [`FieldSection::retain`] and [`Token::eq_ignore_ascii_case`] for that step.
/// The trailers alone cannot supply the options removed from the headers.
///
/// Options are matched ignoring ASCII case. A member that is not a token
/// cannot name a field, so it removes nothing. RFC 9110 §7.6.1 lets an
/// intermediary add its own `Connection` afterwards.
///
/// The options come from the sender, and nothing here limits which fields
/// they name: a client that lists an end-to-end field, such as
/// `Authorization` or `X-Forwarded-For`, has an intermediary remove it.
/// RFC 9110 §7.6.1 says that a sender MUST NOT list a field that is meant for
/// every recipient on the chain; this function does not hold the sender to
/// that. Whether some fields are kept whatever the options say is for the
/// caller to decide.
///
/// The options are lowercased, sorted and deduplicated once, and each line is
/// looked up among them, so the time grows as `n log n` with the number of
/// options and lines rather than as their product.
pub fn remove_connection_specific<L: Field<ValueData = Bytes>>(fields: &mut FieldSection<L>) {
    // Field names are held in lowercase, so a lowercased option matches a
    // name ignoring ASCII case exactly when their bytes are equal.
    let mut options: Vec<Bytes> = options(fields)
        .filter_map(Result::ok)
        .map(|option| {
            let bytes = option.into_bytes();
            if bytes.iter().any(u8::is_ascii_uppercase) {
                Bytes::from(bytes.to_ascii_lowercase())
            } else {
                bytes
            }
        })
        .collect();
    options.sort_unstable();
    options.dedup();
    fields.retain(|line| {
        !is_connection_specific(line.name())
            && options
                .binary_search_by(|option| {
                    crate::field::octets::compare(option.as_ref(), line.name().as_buf())
                })
                .is_err()
    });
}

/// A member of a `Connection` line is not a connection option: an option is
/// a token (RFC 9110 §7.6.1).
///
/// A member is never empty, so the only way to fail is a byte that is not a
/// `tchar`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("connection option {member} of line {line} is not a token"))]
pub struct ConnectionOptionError {
    source: InvalidTokenCharacterError,
    line: usize,
    member: usize,
}

impl ConnectionOptionError {
    /// Which `Connection` line, counting the `Connection` lines from 0.
    pub const fn line(self) -> usize {
        self.line
    }

    /// Which member of the line, counting its non-empty members from 0.
    pub const fn member(self) -> usize {
        self.member
    }

    /// The byte that is not a `tchar`, and where it is in the member.
    pub const fn character_error(self) -> InvalidTokenCharacterError {
        self.source
    }
}

#[cfg(test)]
mod tests;
