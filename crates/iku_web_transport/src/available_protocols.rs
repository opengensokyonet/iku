//! The WT-Available-Protocols field (draft-ietf-webtrans-http3-17 §3.3).

use alloc::vec::Vec;
use bytes::Bytes;
use iku_semantics::field::{
    Field, FieldDefinition, FieldLine, FieldLineWithoutIndexing, FieldName, FieldSection,
    FieldValue, ParseField, ReadField, SetField,
};
use iku_structured_fields::{BareItem, FieldLinesError, Item, List, ListMember};
use nitori_bytes::AsBuf;
use snafu::{ResultExt, Snafu};

/// Selects the [`AvailableProtocols`] of the `WT-Available-Protocols` lines.
///
/// A client sends the field in its CONNECT request to list the application
/// protocols that it can use over the session, in order of preference
/// (HTTP/3 §3.3; the HTTP/2 draft refers to the same definition).
#[doc(alias = "WT-Available-Protocols")]
pub struct AvailableProtocolsKey;

impl FieldDefinition for AvailableProtocolsKey {
    fn name() -> FieldName {
        // Invariant: the text is a lowercase token.
        FieldName::from_static("wt-available-protocols")
            .expect("wt-available-protocols is a field name")
    }

    type Value<D: AsBuf> = AvailableProtocols;
    type Error = AvailableProtocolsError;
}

impl<D: AsBuf> ParseField<D> for AvailableProtocolsKey {
    /// Reads the lines as a structured field list of Strings.
    ///
    /// Parameters of the members are ignored. Each line is a part of the one
    /// list that all the lines make when joined with commas, as for any list
    /// field (RFC 9651 §4.2), and a line can have several members. The first
    /// failure is the one reported.
    fn parse_field(
        values: impl Iterator<Item = FieldValue<D>>,
    ) -> Result<Option<AvailableProtocols>, AvailableProtocolsError> {
        let mut values = values.peekable();
        if values.peek().is_none() {
            return Ok(None);
        }
        collect_protocols(List::members_from_values(values)).map(Some)
    }
}

fn collect_protocols(
    members: impl Iterator<Item = Result<ListMember, FieldLinesError>>,
) -> Result<AvailableProtocols, AvailableProtocolsError> {
    let mut protocols = Vec::new();
    for (member, parsed) in members.enumerate() {
        match parsed.context(NotListSnafu)? {
            ListMember::Item(item) => match item.into_parts().bare_item {
                BareItem::String(protocol) => protocols.push(protocol),
                _ => return MemberNotStringSnafu { member }.fail(),
            },
            ListMember::InnerList(_) => return MemberNotStringSnafu { member }.fail(),
        }
    }
    Ok(AvailableProtocols(protocols))
}

impl<L: Field> ReadField<AvailableProtocolsKey> for FieldSection<L> {
    type Data<'a>
        = Bytes
    where
        Self: 'a;
    type Output<'a>
        = AvailableProtocols
    where
        Self: 'a;

    fn read_field(
        &self,
        _: AvailableProtocolsKey,
    ) -> Result<Option<AvailableProtocols>, AvailableProtocolsError> {
        let name = AvailableProtocolsKey::name();
        if !self.contains(&name) {
            return Ok(None);
        }
        collect_protocols(List::members(self, &name)).map(Some)
    }
}

impl SetField<AvailableProtocolsKey> for FieldSection<FieldLine> {
    type Error = !;

    /// Replaces the lines of the field with one line, at the place of the
    /// first old line, or removes them if the list is empty.
    fn set_field(&mut self, _: AvailableProtocolsKey, value: AvailableProtocols) -> Result<(), !> {
        let name = AvailableProtocolsKey::name();
        match value.to_field_value() {
            Some(line) => self.replace_indexed_group(name, line, []),
            None => {
                self.remove_all(&name);
            }
        }
        Ok(())
    }
}

impl SetField<AvailableProtocolsKey> for FieldSection<FieldLineWithoutIndexing> {
    type Error = !;

    /// Replaces the lines of the field with one line, at the place of the
    /// first old line, or removes them if the list is empty.
    fn set_field(&mut self, _: AvailableProtocolsKey, value: AvailableProtocols) -> Result<(), !> {
        let name = AvailableProtocolsKey::name();
        match value.to_field_value() {
            Some(line) => self.replace_group(name, line, []),
            None => {
                self.remove_all(&name);
            }
        }
        Ok(())
    }
}

/// The application protocols that a client offers for a session, in order of
/// preference, the most preferred first (HTTP/3 §3.3).
///
/// The value of the `WT-Available-Protocols` field, a list of Strings with no
/// parameters. What a protocol is called is for the WebTransport resource to
/// say; the names need not be in IANA's registry of ALPN protocol IDs. The
/// list can be empty, which is a field with no members; it is written as no
/// field.
///
/// The type does not choose among the protocols, and does not check that the
/// protocol of a response is in it: a client does that by looking in
/// [`AvailableProtocols::protocols`].
#[doc(alias = "WT-Available-Protocols")]
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct AvailableProtocols(Vec<iku_structured_fields::String>);

impl AvailableProtocols {
    /// The protocols in order of preference.
    pub fn protocols(&self) -> &[iku_structured_fields::String] {
        &self.0
    }

    /// The protocols in order of preference.
    pub fn into_protocols(self) -> Vec<iku_structured_fields::String> {
        self.0
    }

    /// The field value: a list of the protocols as Strings, without
    /// parameters. `None` for an empty list, which is sent by leaving the
    /// field out (RFC 9651 §4.1).
    pub fn to_field_value(&self) -> Option<FieldValue> {
        self.0
            .iter()
            .map(|protocol| ListMember::Item(Item::new(BareItem::String(protocol.clone()))))
            .collect::<List>()
            .to_field_value()
    }
}

impl From<Vec<iku_structured_fields::String>> for AvailableProtocols {
    fn from(protocols: Vec<iku_structured_fields::String>) -> Self {
        Self(protocols)
    }
}

impl FromIterator<iku_structured_fields::String> for AvailableProtocols {
    fn from_iter<I: IntoIterator<Item = iku_structured_fields::String>>(protocols: I) -> Self {
        Self(protocols.into_iter().collect())
    }
}

/// The `WT-Available-Protocols` lines are not a list of Strings (HTTP/3
/// §3.3).
///
/// §3.3 treats such a field as ignored, so that the negotiation stays
/// optional: a server that does not require it goes on as if the client had
/// sent no field, and one that requires it may reject the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum AvailableProtocolsError {
    /// The lines are not a list (RFC 9651 §4.2).
    #[snafu(display("the lines are not a structured field list"))]
    NotList {
        /// Which line and which rule.
        source: FieldLinesError,
    },
    /// A member is not a String: another type of item, or an inner list.
    #[snafu(display("member {member} of the list is not a string"))]
    MemberNotString {
        /// Which member, counting from 0 over all the lines.
        member: usize,
    },
}

#[cfg(test)]
mod tests;
