//! Conversion from a head with compression metadata to a plain HTTP head.

use super::{HeadTypes, IndexedHeadTypes, RequestHead, ResponseHead};
use crate::field::{
    Field, FieldLine, FieldName, FieldSection, FieldValue, FieldValueError, IndexedFieldLine,
    PlainFieldLine, WithIndexing,
};
use alloc::vec::Vec;
use nitori_bytes::{AsBuf, Join};
use snafu::{ResultExt, Snafu};

/// Remove the indexing policies of a control value without changing its
/// meaning. For a sum, the result occupies the same alternative.
pub trait IntoPlain {
    /// The corresponding control data without compression metadata.
    type Plain;

    /// Consumes the control data, discarding its indexing policies.
    fn into_plain(self) -> Self::Plain;
}

impl<'a, T> IntoPlain for &'a WithIndexing<T> {
    type Plain = &'a T;

    fn into_plain(self) -> Self::Plain {
        &self.value
    }
}

impl<T> IntoPlain for WithIndexing<T> {
    type Plain = T;

    fn into_plain(self) -> Self::Plain {
        self.value
    }
}

type NameData<T> = <<T as HeadTypes>::FieldLine as Field>::NameData;
type ValueData<T> = <<T as HeadTypes>::FieldLine as Field>::ValueData;

// Each head needs only its own control data to be convertible.
macro_rules! plain_head {
    ($head:ident, $control:ident) => {
        impl<T: IndexedHeadTypes> $head<T>
        where
            T::$control: IntoPlain<Plain = <T::Plain as HeadTypes>::$control>,
            T::FieldLine: IndexedFieldLine + Into<FieldLine<NameData<T>, ValueData<T>>>,
            <T::Plain as HeadTypes>::FieldLine:
                PlainFieldLine<NameData = NameData<T>, ValueData = ValueData<T>>,
            ValueData<T>: Join<'static>,
        {
            /// Consumes the head for use outside HTTP/2 and HTTP/3. Drops
            /// indexing policies and joins repeated Cookie lines at the
            /// first one's position. Set-Cookie lines stay separate.
            ///
            /// Keep the indexed head when forwarding with compression:
            /// this conversion discards even never-indexed policies.
            ///
            /// # Errors
            ///
            /// [`PlainHeadError`] if the joined Cookie value is invalid.
            pub fn try_into_plain(self) -> Result<$head<T::Plain>, PlainHeadError> {
                Ok($head {
                    fields: fields(self.fields)?,
                    control: self.control.into_plain(),
                })
            }
        }
    };
}

plain_head!(RequestHead, RequestControl);
plain_head!(ResponseHead, ResponseControl);

/// Joining the Cookie lines produced an invalid field value.
///
/// In particular, a final empty line leaves the space of the delimiter at
/// the end of the joined value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("cannot combine the cookie lines into a field value"))]
pub struct PlainHeadError {
    source: FieldValueError,
}

/// When leaving HTTP/2 or HTTP/3, join Cookie lines with a semicolon and
/// a space (RFC 9113 §8.2.3, RFC 9114 §4.2.1). Keep every other line,
/// including each Set-Cookie line, in its original order.
fn fields<N, V, L, P>(fields: FieldSection<L>) -> Result<FieldSection<P>, PlainHeadError>
where
    N: AsBuf,
    V: AsBuf + Join<'static>,
    L: IndexedFieldLine<NameData = N, ValueData = V> + Into<FieldLine<N, V>>,
    P: PlainFieldLine<NameData = N, ValueData = V>,
{
    let mut output = Vec::with_capacity(fields.len());
    let mut lines = fields.into_iter().map(Into::into);
    for line in lines.by_ref() {
        if line.name != FieldName::COOKIE {
            output.push(P::new(line.name, line.value));
            continue;
        }

        // Keep the first Cookie's name and position. Feed the remaining
        // values to Join in one pass, moving unrelated lines along the way.
        let index = output.len();
        let mut rest = lines
            .filter_map(|other| {
                if other.name == FieldName::COOKIE {
                    Some(other.value.into_bytes())
                } else {
                    output.push(P::new(other.name, other.value));
                    None
                }
            })
            .peekable();
        let value = if rest.peek().is_some() {
            let data = line.value.into_bytes().join(b"; ", rest);
            FieldValue::new(data).context(PlainHeadSnafu)?
        } else {
            line.value
        };
        output.insert(index, P::new(line.name, value));
        break;
    }
    Ok(output.into_iter().collect())
}

#[cfg(test)]
mod tests;
