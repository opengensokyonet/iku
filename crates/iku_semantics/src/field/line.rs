//! Field lines and header compression indexing policy ([RFC 9110] §5.2,
//! [RFC 7541] §6.2, [RFC 9204] §4.5).
//!
//! [RFC 9110]: https://www.rfc-editor.org/rfc/rfc9110.html
//! [RFC 7541]: https://www.rfc-editor.org/rfc/rfc7541.html
//! [RFC 9204]: https://www.rfc-editor.org/rfc/rfc9204.html

use super::{FieldName, FieldValue};
use bytes::Bytes;
use core::{
    fmt,
    hash::{Hash, Hasher},
};
use nitori_bytes::AsBuf;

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
    pub fn default_for<D: AsBuf>(name: &FieldName<D>) -> Self {
        if NEVER_INDEXED_BY_DEFAULT
            .iter()
            .any(|candidate| candidate == name)
        {
            Self::Never
        } else {
            Self::Allow
        }
    }
}

/// A typed field value together with its compression indexing policy.
///
/// For an optional field, keep the value and the policy inside the same
/// `Option` so there is no policy for an absent field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WithIndexing<T> {
    /// The field's semantic value.
    pub value: T,
    /// The indexing policy of this field alone.
    pub indexing: FieldIndexing,
}

/// Read access to a field line, independent of header compression.
pub trait Field {
    /// Storage of the name.
    type NameData: AsBuf;
    /// Storage of the value.
    type ValueData: AsBuf;

    /// The field name.
    fn name(&self) -> &FieldName<Self::NameData>;
    /// The field value.
    fn value(&self) -> &FieldValue<Self::ValueData>;
}

/// Constructs a field line without header compression metadata.
pub trait PlainFieldLine: Field {
    /// Keeps the name and value as supplied.
    fn new(name: FieldName<Self::NameData>, value: FieldValue<Self::ValueData>) -> Self;
}

/// Constructs a field line with an explicit header compression policy.
pub trait IndexedFieldLine: Field {
    /// Keeps the policy with the name and value.
    fn with_indexing_policy(
        name: FieldName<Self::NameData>,
        value: FieldValue<Self::ValueData>,
        indexing: FieldIndexing,
    ) -> Self;

    /// The policy for this line.
    fn indexing_policy(&self) -> &FieldIndexing;
}

/// A choice of unmarked field line for each pair of storage types.
pub trait PlainFields {
    /// The line that stores names in `N` and values in `V`.
    type Line<N: AsBuf, V: AsBuf>: PlainFieldLine<NameData = N, ValueData = V>;
}

/// A choice of field line with an indexing policy for each pair of storage types.
pub trait IndexedFields {
    /// The line that stores names in `N` and values in `V`.
    type Line<N: AsBuf, V: AsBuf>: IndexedFieldLine<NameData = N, ValueData = V>;
}

/// A field line with a header compression policy, as in HTTP/2 and HTTP/3.
#[derive(Clone)]
pub struct FieldLine<N: AsBuf = Bytes, V: AsBuf = N> {
    /// The field name.
    pub name: FieldName<N>,
    /// The field value.
    pub value: FieldValue<V>,
    /// The header compression indexing policy for this line.
    pub indexing: FieldIndexing,
}

/// A field line without a header compression policy, as in HTTP/1.1.
#[derive(Clone)]
pub struct FieldLineWithoutIndexing<N: AsBuf = Bytes, V: AsBuf = N> {
    /// The field name.
    pub name: FieldName<N>,
    /// The field value.
    pub value: FieldValue<V>,
}

// Debug, equality and hashing operate on the checked field bytes. The
// underlying storage need not implement those traits or have the same chunks.
macro_rules! field_line {
    ($line:ident $(, $policy:ident)?) => {
        impl<N: AsBuf, V: AsBuf> Field for $line<N, V> {
            type NameData = N;
            type ValueData = V;

            fn name(&self) -> &FieldName<N> {
                &self.name
            }

            fn value(&self) -> &FieldValue<V> {
                &self.value
            }
        }

        impl<N: AsBuf, V: AsBuf> fmt::Debug for $line<N, V> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($line))
                    .field("name", &self.name)
                    .field("value", &self.value)
                    $(.field(stringify!($policy), &self.$policy))?
                    .finish()
            }
        }

        impl<N: AsBuf, V: AsBuf> PartialEq for $line<N, V> {
            fn eq(&self, other: &Self) -> bool {
                self.name == other.name && self.value == other.value
                    $(&& self.$policy == other.$policy)?
            }
        }

        impl<N: AsBuf, V: AsBuf> Eq for $line<N, V> {}

        impl<N: AsBuf, V: AsBuf> Hash for $line<N, V> {
            fn hash<H: Hasher>(&self, state: &mut H) {
                self.name.hash(state);
                self.value.hash(state);
                $(self.$policy.hash(state);)?
            }
        }
    };
}

field_line!(FieldLine, indexing);
field_line!(FieldLineWithoutIndexing);

impl<N: AsBuf, V: AsBuf> PlainFieldLine for FieldLineWithoutIndexing<N, V> {
    fn new(name: FieldName<N>, value: FieldValue<V>) -> Self {
        Self { name, value }
    }
}

impl<N: AsBuf, V: AsBuf> IndexedFieldLine for FieldLine<N, V> {
    fn with_indexing_policy(
        name: FieldName<N>,
        value: FieldValue<V>,
        indexing: FieldIndexing,
    ) -> Self {
        Self {
            name,
            value,
            indexing,
        }
    }

    fn indexing_policy(&self) -> &FieldIndexing {
        &self.indexing
    }
}

impl<N: AsBuf, V: AsBuf> FieldLine<N, V> {
    /// Creates a field line whose [`indexing`](Self::indexing) policy comes from
    /// [`FieldIndexing::default_for`].
    pub fn with_default_indexing(name: FieldName<N>, value: FieldValue<V>) -> Self {
        let indexing = FieldIndexing::default_for(&name);
        Self::with_indexing_policy(name, value, indexing)
    }
}

impl<N: AsBuf, V: AsBuf> From<(FieldName<N>, FieldValue<V>)> for FieldLine<N, V> {
    fn from((name, value): (FieldName<N>, FieldValue<V>)) -> Self {
        Self::with_default_indexing(name, value)
    }
}

#[cfg(test)]
mod tests;
