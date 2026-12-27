//! Parameters (RFC 9651 §3.1.2).

use crate::bare_item::BareItem;
use crate::key::Key;
use crate::keyed_members::{KeyedMember, KeyedMembers};
use crate::syntax::{Parser, SyntaxError};
use alloc::vec::Vec;
use nitori_bytes::AsBuf;

/// The parameters of an item or an inner list: an ordered map from keys to
/// bare items (RFC 9651 §3.1.2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Parameters(Vec<KeyedMember<BareItem>>);

impl Parameters {
    /// No parameters.
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// How many parameters there are.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The value of `key`.
    pub fn get(&self, key: &str) -> Option<&BareItem> {
        self.0
            .iter()
            .find(|member| member.key.as_str() == key)
            .map(|member| &member.value)
    }

    /// Sets `key` to `value`: in its place when `key` is there, returning the
    /// old value, and last otherwise.
    pub fn insert(&mut self, key: Key, value: BareItem) -> Option<BareItem> {
        match self.0.iter_mut().find(|member| member.key == key) {
            Some(member) => Some(core::mem::replace(&mut member.value, value)),
            None => {
                self.0.push(KeyedMember { key, value });
                None
            }
        }
    }

    /// Borrows each [`KeyedMember`] in order of its first occurrence.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &KeyedMember<BareItem>> {
        self.0.iter()
    }

    /// Parses the parameters (§4.2.3.2). A key that is already there gets the
    /// later value and keeps its place.
    pub(crate) fn parse(parser: &mut Parser<'_, impl AsBuf>) -> Result<Self, SyntaxError> {
        let mut parameters = KeyedMembers::new();
        while parser.peek() == Some(b';') {
            parser.advance();
            parser.skip_sp();
            let key = Key::parse(parser)?;
            let value = if parser.peek() == Some(b'=') {
                parser.advance();
                BareItem::parse(parser)?
            } else {
                BareItem::Boolean(true)
            };
            parameters.push(KeyedMember { key, value });
        }
        Ok(Self(parameters.into_members()))
    }

    /// Writes `;key` for a true boolean and `;key=value` otherwise (§4.1.1.2).
    pub(crate) fn serialize(&self, out: &mut Vec<u8>) {
        for KeyedMember { key, value } in &self.0 {
            out.push(b';');
            key.serialize(out);
            if *value != BareItem::Boolean(true) {
                out.push(b'=');
                value.serialize(out);
            }
        }
    }
}

impl FromIterator<KeyedMember<BareItem>> for Parameters {
    /// Collects the parameters; a later value of a key replaces the earlier
    /// one in its place.
    fn from_iter<I: IntoIterator<Item = KeyedMember<BareItem>>>(iter: I) -> Self {
        Self(iter.into_iter().collect::<KeyedMembers<_>>().into_members())
    }
}

#[cfg(test)]
mod tests;
