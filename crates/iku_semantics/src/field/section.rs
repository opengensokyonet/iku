//! Field sections (RFC 9110 §5.2, §5.3).

use super::{Field, FieldLine, FieldName, FieldValue, list};
use alloc::vec::Vec;
use bytes::{Buf, BufMut, Bytes, BytesMut, buf::Take};
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// The field lines of a header or trailer section (RFC 9110 §5.2).
///
/// The lines keep the order they were received or appended in, and a name can
/// appear on several lines: the order of lines with the same name is
/// significant, and an intermediary forwards them as they are (§5.3).
/// Looking a name up goes through the lines in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSection<L: Field = FieldLine> {
    lines: Vec<L>,
}

impl<L: Field> Default for FieldSection<L> {
    fn default() -> Self {
        Self::new()
    }
}

impl<L: Field> FieldSection<L> {
    /// A section without lines.
    pub const fn new() -> Self {
        Self { lines: Vec::new() }
    }

    /// A section without lines, with room for `capacity` lines.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            lines: Vec::with_capacity(capacity),
        }
    }

    /// The number of lines.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether the section has no lines.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Adds a line after the others.
    pub fn append(&mut self, line: L) {
        self.lines.push(line);
    }

    /// The lines in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &L> {
        self.lines.iter()
    }

    /// The lines in order, to change.
    pub fn iter_mut(&mut self) -> impl ExactSizeIterator<Item = &mut L> {
        self.lines.iter_mut()
    }

    /// Whether a line has `name`.
    pub fn contains<D: AsBuf>(&self, name: &FieldName<D>) -> bool {
        self.lines.iter().any(|line| line.name() == name)
    }

    /// The values of the lines with `name`, in order.
    pub fn get_all<'a, D: AsBuf>(
        &'a self,
        name: &'a FieldName<D>,
    ) -> impl Iterator<Item = &'a FieldValue<L::ValueData>> {
        self.lines
            .iter()
            .filter(move |line| line.name() == name)
            .map(Field::value)
    }

    /// The non-empty members of the list-based field `name`, over all its lines
    /// in order (RFC 9110 §5.6.1, §5.3).
    ///
    /// This iterator borrows each member directly from a contiguous value.
    pub fn list_members<'a, D: AsBuf>(
        &'a self,
        name: &'a FieldName<D>,
    ) -> impl Iterator<Item = &'a [u8]>
    where
        L::ValueData: AsBuf<Buf<'a> = &'a [u8]> + 'a,
    {
        self.get_all(name)
            .flat_map(|value| list::members(value.as_bytes()))
    }

    // Scan and read independently so a member can cross any number of
    // chunks. Keep the reader moving forward even if the visitor stops
    // reading a member before its end.
    pub(crate) fn try_for_each_member_buf<'a, D: AsBuf, E>(
        &'a self,
        name: &'a FieldName<D>,
        mut visit: impl FnMut(Take<&mut <L::ValueData as AsBuf>::Buf<'a>>) -> Result<(), E>,
    ) -> Result<(), E>
    where
        L::ValueData: 'a,
    {
        for value in self.get_all(name) {
            let mut scan = value.as_buf();
            let mut reader = value.as_buf();
            while let Some(range) = list::next_member(&mut scan) {
                reader.advance(range.start);
                visit((&mut reader).take(range.len()))?;
                reader.advance(reader.remaining() - scan.remaining());
            }
        }
        Ok(())
    }

    /// The combined field value of `name`: the values of its lines in order,
    /// separated by commas (RFC 9110 §5.3); `None` when no line has `name`.
    ///
    /// A single line is returned without copying.
    ///
    /// # Errors
    ///
    /// [`SetCookieNotCombinableError`] for `set-cookie`, whose lines cannot be
    /// combined (§5.3).
    pub fn combined<D: AsBuf>(
        &self,
        name: &FieldName<D>,
    ) -> Result<Option<FieldValue>, SetCookieNotCombinableError>
    where
        L: Field<ValueData = Bytes>,
    {
        if *name == FieldName::SET_COOKIE {
            return SetCookieNotCombinableSnafu.fail();
        }
        let mut values = self.get_all(name);
        let Some(first) = values.next() else {
            return Ok(None);
        };
        let Some(second) = values.next() else {
            return Ok(Some(first.clone()));
        };
        let mut combined = BytesMut::new();
        combined.put_slice(first.as_bytes());
        for value in core::iter::once(second).chain(values) {
            // Without a space after the comma, an empty last value does not
            // leave trailing whitespace.
            combined.put_u8(b',');
            combined.put_slice(value.as_bytes());
        }
        // The values hold no control character, the first starts without
        // whitespace and the last ends without it, and a comma is visible.
        Ok(Some(FieldValue::from_checked(combined.freeze())))
    }

    /// Removes the lines with `name` and gives how many there were.
    pub fn remove_all<D: AsBuf>(&mut self, name: &FieldName<D>) -> usize {
        let before = self.lines.len();
        self.lines.retain(|line| line.name() != name);
        before - self.lines.len()
    }

    /// Keeps only the lines for which `keep` is true, in order.
    pub fn retain(&mut self, keep: impl FnMut(&L) -> bool) {
        self.lines.retain(keep);
    }
}

impl<L: Field> IntoIterator for FieldSection<L> {
    type Item = L;
    type IntoIter = alloc::vec::IntoIter<L>;

    fn into_iter(self) -> Self::IntoIter {
        self.lines.into_iter()
    }
}

impl<'a, L: Field> IntoIterator for &'a FieldSection<L> {
    type Item = &'a L;
    type IntoIter = core::slice::Iter<'a, L>;

    fn into_iter(self) -> Self::IntoIter {
        self.lines.iter()
    }
}

impl<'a, L: Field> IntoIterator for &'a mut FieldSection<L> {
    type Item = &'a mut L;
    type IntoIter = core::slice::IterMut<'a, L>;

    fn into_iter(self) -> Self::IntoIter {
        self.lines.iter_mut()
    }
}

impl<L: Field> FromIterator<L> for FieldSection<L> {
    fn from_iter<I: IntoIterator<Item = L>>(lines: I) -> Self {
        Self {
            lines: lines.into_iter().collect(),
        }
    }
}

impl<L: Field> Extend<L> for FieldSection<L> {
    fn extend<I: IntoIterator<Item = L>>(&mut self, lines: I) {
        self.lines.extend(lines);
    }
}

/// The lines of `set-cookie` cannot be combined into one value (RFC 9110
/// §5.3): each is one cookie, and a cookie can hold a comma.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("the lines of set-cookie cannot be combined"))]
pub struct SetCookieNotCombinableError;

#[cfg(test)]
mod tests;
