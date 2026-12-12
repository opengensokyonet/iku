//! The `TE` field (RFC 9110 §10.1.4).
//!
//! HTTP/2 and HTTP/3 allow `TE` in a request only when it holds no member
//! other than `trailers` ([RFC 9113 §8.2.2], [RFC 9114 §4.2]); each version
//! checks that with [`has_member_other_than_trailers`].
//!
//! [RFC 9113 §8.2.2]: https://www.rfc-editor.org/rfc/rfc9113.html#section-8.2.2
//! [RFC 9114 §4.2]: https://www.rfc-editor.org/rfc/rfc9114.html#section-4.2

use crate::field::{Field, FieldName, FieldSection};
use bytes::Buf;

/// Whether a `TE` line of `fields` holds a member other than `trailers`.
///
/// `trailers` is compared ignoring ASCII case, as a literal of the grammar is
/// (RFC 9110 §10.1.4, [RFC 5234 §2.3]); a member with a weight or parameters
/// is another member. Without `TE` lines, or with only empty ones, it is false.
///
/// [RFC 5234 §2.3]: https://www.rfc-editor.org/rfc/rfc5234.html#section-2.3
pub fn has_member_other_than_trailers<L: Field>(fields: &FieldSection<L>) -> bool {
    fields
        .try_for_each_member_buf(&FieldName::TE, |mut member| {
            let expected = b"trailers";
            if member.remaining() == expected.len()
                && expected
                    .iter()
                    .all(|byte| byte.eq_ignore_ascii_case(&member.get_u8()))
            {
                Ok(())
            } else {
                Err(())
            }
        })
        .is_err()
}

#[cfg(test)]
mod tests;
