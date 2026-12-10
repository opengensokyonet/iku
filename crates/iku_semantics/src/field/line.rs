//! Field lines and header compression indexing policy ([RFC 9110] §5.2,
//! [RFC 7541] §6.2, [RFC 9204] §4.5).
//!
//! [RFC 9110]: https://www.rfc-editor.org/rfc/rfc9110.html
//! [RFC 7541]: https://www.rfc-editor.org/rfc/rfc7541.html
//! [RFC 9204]: https://www.rfc-editor.org/rfc/rfc9204.html

use super::{FieldName, FieldValue};

/// Names whose default indexing policy is [`FieldIndexing::Never`].
const NEVER_INDEXED_BY_DEFAULT: [FieldName; 4] = [
    FieldName::AUTHORIZATION,
    FieldName::PROXY_AUTHORIZATION,
    FieldName::COOKIE,
    FieldName::SET_COOKIE,
];

/// Whether a [`FieldLine`] may be placed in a dynamic compression table
/// ([RFC 7541] §6.2, [RFC 9204] §4.5).
///
/// The three states distinguish allowing dynamic table insertion, merely
/// omitting insertion locally, and forbidding compression across every hop
/// (`N=1`). There is no name-independent `Default` implementation: use
/// [`FieldIndexing::default_for`] so sensitive field names receive [`Never`] by
/// default.
///
/// [RFC 7541]: https://www.rfc-editor.org/rfc/rfc7541.html
/// [RFC 9204]: https://www.rfc-editor.org/rfc/rfc9204.html
/// [`Never`]: Self::Never
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldIndexing {
    /// The line may be inserted into and referenced from the dynamic table.
    Allow,
    /// This encoder must not insert the line into its dynamic table, though
    /// it may still reference an existing matching entry. The never-indexed
    /// bit stays clear (`N=0`) so downstream hops may still choose to index
    /// it.
    NoInsert,
    /// The line must never be inserted into a dynamic table or have its value
    /// referenced from one (`N=1` in [RFC 7541] §6.2.3 and [RFC 9204] §4.5.4–§4.5.6;
    /// name references remain allowed), and intermediaries must preserve this
    /// policy when forwarding ([RFC 7541] §7.1.3, [RFC 9204] §7.1.3).
    ///
    /// [RFC 7541]: https://www.rfc-editor.org/rfc/rfc7541.html
    /// [RFC 9204]: https://www.rfc-editor.org/rfc/rfc9204.html
    Never,
}

impl FieldIndexing {
    /// The default indexing policy for `name`.
    ///
    /// Returns [`FieldIndexing::Never`] for [`FieldName::AUTHORIZATION`],
    /// [`FieldName::PROXY_AUTHORIZATION`], [`FieldName::COOKIE`] and
    /// [`FieldName::SET_COOKIE`], and [`FieldIndexing::Allow`] for all other
    /// field names. [`FieldIndexing::NoInsert`] is never chosen by default.
    pub fn default_for(name: &FieldName) -> Self {
        if NEVER_INDEXED_BY_DEFAULT.contains(name) {
            Self::Never
        } else {
            Self::Allow
        }
    }
}

/// A single field line in a [`FieldSection`](super::FieldSection): its name,
/// its value, and its header-compression [`FieldIndexing`] policy.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldLine {
    /// The field name.
    pub name: FieldName,
    /// The field value.
    pub value: FieldValue,
    /// The header compression indexing policy for this line.
    pub indexing: FieldIndexing,
}

impl FieldLine {
    /// Creates a field line whose [`indexing`](Self::indexing) policy comes from
    /// [`FieldIndexing::default_for`].
    pub fn with_default_indexing(name: FieldName, value: FieldValue) -> Self {
        let indexing = FieldIndexing::default_for(&name);
        Self {
            name,
            value,
            indexing,
        }
    }
}

impl From<(FieldName, FieldValue)> for FieldLine {
    fn from((name, value): (FieldName, FieldValue)) -> Self {
        Self::with_default_indexing(name, value)
    }
}

#[cfg(test)]
mod tests;
