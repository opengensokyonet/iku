//! The WT-Protocol field (draft-ietf-webtrans-http3-17 §3.3).

use bytes::Bytes;
use iku_semantics::field::{
    Field, FieldDefinition, FieldLine, FieldLineWithoutIndexing, FieldName, FieldSection,
    FieldValue, ParseField, ReadField, SetField,
};
use iku_structured_fields::{BareItem, Item, ItemFieldError};
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// Selects the [`SelectedProtocol`] of the `WT-Protocol` line.
///
/// A server that accepts a session may send the field in its successful
/// response to say which of the client's protocols it chose (HTTP/3 §3.3; the
/// HTTP/2 draft refers to the same definition).
#[doc(alias = "WT-Protocol")]
pub struct SelectedProtocolKey;

impl FieldDefinition for SelectedProtocolKey {
    fn name() -> FieldName {
        // Invariant: the text is a lowercase token.
        FieldName::from_static("wt-protocol").expect("wt-protocol is a field name")
    }

    type Value<D: AsBuf> = SelectedProtocol;
    type Error = SelectedProtocolError;
}

impl<D: AsBuf> ParseField<D> for SelectedProtocolKey {
    /// Reads the one line as a structured field item that is a String.
    ///
    /// Parameters are ignored. Several lines are not one item (RFC 9651
    /// §4.2).
    fn parse_field(
        mut values: impl Iterator<Item = FieldValue<D>>,
    ) -> Result<Option<SelectedProtocol>, SelectedProtocolError> {
        let Some(value) = values.next() else {
            return Ok(None);
        };
        if values.next().is_some() {
            return Err(SelectedProtocolError::NotItem {
                source: ItemFieldError::SeveralLines,
            });
        }
        let item =
            Item::from_field_value(&value).map_err(|source| SelectedProtocolError::NotItem {
                source: ItemFieldError::Syntax { source },
            })?;
        match item.into_parts().bare_item {
            BareItem::String(protocol) => Ok(Some(SelectedProtocol(protocol))),
            _ => Err(SelectedProtocolError::NotString),
        }
    }
}

impl<L: Field> ReadField<SelectedProtocolKey> for FieldSection<L> {
    type Data<'a>
        = Bytes
    where
        Self: 'a;
    type Output<'a>
        = SelectedProtocol
    where
        Self: 'a;

    fn read_field(
        &self,
        _: SelectedProtocolKey,
    ) -> Result<Option<SelectedProtocol>, SelectedProtocolError> {
        let name = SelectedProtocolKey::name();
        SelectedProtocolKey::parse_field(self.get_all(&name).map(FieldValue::from))
    }
}

impl SetField<SelectedProtocolKey> for FieldSection<FieldLine> {
    type Error = !;

    /// Replaces the lines of the field with one line, at the place of the
    /// first old line.
    fn set_field(&mut self, _: SelectedProtocolKey, value: SelectedProtocol) -> Result<(), !> {
        self.replace_indexed_group(SelectedProtocolKey::name(), value.to_field_value(), []);
        Ok(())
    }
}

impl SetField<SelectedProtocolKey> for FieldSection<FieldLineWithoutIndexing> {
    type Error = !;

    /// Replaces the lines of the field with one line, at the place of the
    /// first old line.
    fn set_field(&mut self, _: SelectedProtocolKey, value: SelectedProtocol) -> Result<(), !> {
        self.replace_group(SelectedProtocolKey::name(), value.to_field_value(), []);
        Ok(())
    }
}

/// The application protocol that a server selects for a session (HTTP/3
/// §3.3).
///
/// The value of the `WT-Protocol` field, one String with no parameters. It
/// must be one of the protocols that the client listed in
/// `WT-Available-Protocols` (§3.3); a client that receives another closes the
/// session with WT_ALPN_ERROR. This type does not know the client's list:
/// checking that the protocol is in it is for the client, by looking in
/// [`AvailableProtocols::protocols`](crate::AvailableProtocols::protocols).
#[doc(alias = "WT-Protocol")]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SelectedProtocol(iku_structured_fields::String);

impl SelectedProtocol {
    /// The selected `protocol`.
    pub const fn new(protocol: iku_structured_fields::String) -> Self {
        Self(protocol)
    }

    /// The protocol.
    pub const fn protocol(&self) -> &iku_structured_fields::String {
        &self.0
    }

    /// The protocol.
    pub fn into_protocol(self) -> iku_structured_fields::String {
        self.0
    }

    /// The field value: the protocol as a String, without parameters.
    pub fn to_field_value(&self) -> FieldValue {
        Item::new(BareItem::String(self.0.clone())).to_field_value()
    }
}

impl From<iku_structured_fields::String> for SelectedProtocol {
    fn from(protocol: iku_structured_fields::String) -> Self {
        Self(protocol)
    }
}

/// The `WT-Protocol` lines are not one String (HTTP/3 §3.3).
///
/// §3.3 treats such a field as ignored, so that the negotiation stays
/// optional: a client that requires the negotiation closes the session with
/// WT_ALPN_ERROR, as it does when the field is absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum SelectedProtocolError {
    /// The lines are not one item (RFC 9651 §4.2): there are several, or the
    /// line is not an item.
    #[snafu(display("the lines are not one structured field item"))]
    NotItem {
        /// Which rule.
        source: ItemFieldError,
    },
    /// The item is not a String.
    #[snafu(display("the item is not a string"))]
    NotString,
}

#[cfg(test)]
mod tests;
