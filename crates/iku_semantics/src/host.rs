//! The `Host` field (RFC 9110 §7.2).

use crate::field::{
    Field, FieldDefinition, FieldLineWithoutIndexing, FieldName, FieldSection, FieldValue,
    IndexedFieldLine, ParseField, ReadField, SetField, WithIndexing,
};
use bytes::{Buf, Bytes};
use core::{
    fmt,
    hash::{Hash, Hasher},
};
use iku_uri::{Authority, AuthorityError};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// Selects the [`HostField`] of the single `Host` line, including an empty one.
pub struct HostKey;

impl FieldDefinition for HostKey {
    fn name() -> FieldName {
        FieldName::HOST
    }

    type Value<D: AsBuf> = HostField<D>;
    type Error = HostFieldError;
}

fn single_host<T>(mut lines: impl Iterator<Item = T>) -> Result<Option<T>, HostFieldError> {
    let Some(first) = lines.next() else {
        return Ok(None);
    };
    if lines.next().is_some() {
        return RepeatedSnafu.fail();
    }
    Ok(Some(first))
}

impl<D: AsBuf> ParseField<D> for HostKey {
    fn parse_field(
        values: impl Iterator<Item = FieldValue<D>>,
    ) -> Result<Option<HostField<D>>, HostFieldError> {
        single_host(values)?
            .map(|value| HostField::from_data(value.into_bytes()))
            .transpose()
    }
}

impl<L: Field> ReadField<HostKey> for FieldSection<L> {
    type Data<'a>
        = Bytes
    where
        Self: 'a;
    type Output<'a>
        = HostField
    where
        Self: 'a;

    fn read_field(&self, _: HostKey) -> Result<Option<HostField>, HostFieldError> {
        HostField::from_fields(self)
    }
}

impl<D: AsBuf> SetField<HostKey, D> for FieldSection {
    type Error = !;

    fn set_field(&mut self, _: HostKey, value: HostField<D>) -> Result<(), !> {
        self.replace_indexed_group(HostKey::name(), value.to_field_value(), []);
        Ok(())
    }
}

impl<D: AsBuf> SetField<HostKey, D> for FieldSection<FieldLineWithoutIndexing> {
    type Error = !;

    fn set_field(&mut self, _: HostKey, value: HostField<D>) -> Result<(), !> {
        let line = FieldLineWithoutIndexing {
            name: HostKey::name(),
            value: value.to_field_value(),
        };
        self.replace_group(line, []);
        Ok(())
    }
}

/// The value of a `Host` field: the authority of the target URI, or empty
/// (RFC 9110 §7.2).
///
/// HTTP/1.1 reconstructs the target URI from it ([RFC 9112 §3.3]); in HTTP/2
/// and HTTP/3 it must agree with `:authority` (RFC 9110 §7.2). An HTTP/1.1
/// client sends it empty when the target URI has no authority ([RFC 9112
/// §3.2]).
///
/// [RFC 9112 §3.2]: https://www.rfc-editor.org/rfc/rfc9112.html#section-3.2
/// [RFC 9112 §3.3]: https://www.rfc-editor.org/rfc/rfc9112.html#section-3.3
#[derive(Clone)]
pub enum HostField<D: AsBuf = Bytes> {
    /// The field value is empty.
    Empty,
    /// The field value is an authority, `uri-host [ ":" port ]`.
    Authority(Authority<D>),
}

impl<D: AsBuf> fmt::Debug for HostField<D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("Empty"),
            Self::Authority(value) => f.debug_tuple("Authority").field(value).finish(),
        }
    }
}

impl<D: AsBuf> PartialEq for HostField<D> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Empty, Self::Empty) => true,
            (Self::Authority(a), Self::Authority(b)) => a == b,
            _ => false,
        }
    }
}

impl<D: AsBuf> Eq for HostField<D> {}

impl<D: AsBuf> Hash for HostField<D> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        core::mem::discriminant(self).hash(state);
        if let Self::Authority(value) = self {
            value.hash(state);
        }
    }
}

impl HostField {
    /// Reads the `Host` line of `fields`; `None` when there is none.
    ///
    /// # Errors
    ///
    /// [`HostFieldError`] if there are several `Host` lines or the value is not
    /// an authority.
    pub fn from_fields<L: Field>(fields: &FieldSection<L>) -> Result<Option<Self>, HostFieldError> {
        Self::from_fields_with(fields, |value, _| value)
    }

    /// Reads the `Host` line and its indexing policy. An empty line still
    /// has a value and a policy. Returns `None` when there is no line.
    ///
    /// # Errors
    ///
    /// As [`HostField::from_fields`].
    pub fn from_indexed_fields<L: IndexedFieldLine>(
        fields: &FieldSection<L>,
    ) -> Result<Option<WithIndexing<Self>>, HostFieldError> {
        Self::from_fields_with(fields, |value, line| WithIndexing {
            value,
            indexing: *line.indexing_policy(),
        })
    }

    fn from_fields_with<L: Field, T>(
        fields: &FieldSection<L>,
        finish: impl FnOnce(Self, &L) -> T,
    ) -> Result<Option<T>, HostFieldError> {
        let name = HostKey::name();
        let lines = fields.iter().filter(|line| line.name() == &name);
        let Some(line) = single_host(lines)? else {
            return Ok(None);
        };
        let mut buf = line.value().as_buf();
        let value = Self::from_data(buf.copy_to_bytes(buf.remaining()))?;
        Ok(Some(finish(value, line)))
    }
}

impl<D: AsBuf> HostField<D> {
    /// Validates a single Host value without changing its storage or spelling.
    ///
    /// # Errors
    ///
    /// Returns [`HostFieldError::InvalidAuthority`] for a nonempty value
    /// that is not a valid authority.
    pub fn from_data(data: D) -> Result<Self, HostFieldError> {
        if data.as_buf().has_remaining() {
            Authority::from_data(data)
                .map(Self::Authority)
                .context(InvalidAuthoritySnafu)
        } else {
            Ok(Self::Empty)
        }
    }

    /// The authority; `None` when the value is empty.
    pub fn authority(&self) -> Option<&Authority<D>> {
        match self {
            Self::Empty => None,
            Self::Authority(authority) => Some(authority),
        }
    }

    /// The field value.
    pub fn to_field_value(&self) -> FieldValue {
        match self {
            Self::Empty => FieldValue::from_checked(Bytes::new()),
            // An authority holds no whitespace or control character.
            Self::Authority(authority) => FieldValue::from_checked(authority.to_bytes()),
        }
    }
}

/// The `Host` lines do not give one host (RFC 9110 §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum HostFieldError {
    /// There are several `Host` lines. `Host` is not a list (RFC 9110 §7.2,
    /// §5.3), and an HTTP/1.1 server must reject such a request ([RFC 9112
    /// §3.2]).
    ///
    /// [RFC 9112 §3.2]: https://www.rfc-editor.org/rfc/rfc9112.html#section-3.2
    #[snafu(display("there are several host lines"))]
    Repeated,
    /// The value is neither empty nor an authority.
    #[snafu(display("the host value is not an authority"))]
    InvalidAuthority {
        /// Why it is not.
        source: AuthorityError,
    },
}

#[cfg(test)]
mod tests;
