//! Field sections (RFC 9110 §5.2, §5.3).

use super::{Field, FieldIndexing, FieldLine, FieldLineWithoutIndexing, FieldName, FieldValue};
use alloc::vec::Vec;
use bytes::{BufMut, Bytes, BytesMut};
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// The field lines of a header or trailer section (RFC 9110 §5.2).
///
/// The lines keep the order they were received or appended in, and a name can
/// appear on several lines: the order of lines with the same name is
/// significant, and an intermediary does not change it when it forwards them
/// (§5.3). Some fields need more than that before they are forwarded: see
/// [`ContentLength::from_fields`] for repeated lengths and
/// [`connection`](crate::connection) for the connection-specific fields.
///
/// [`ContentLength::from_fields`]: crate::content_length::ContentLength::from_fields
///
/// Looking a name up goes through the lines in order. When a typed setter
/// replaces a field, its new lines occupy the first old occurrence's
/// position as a group. A previously absent field goes at the end.
/// For indexed lines, the built-in setters preserve the strictest indexing
/// policy among the replaced lines. Only a new field uses the name's default.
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

    /// Replaces all occurrences of one field with its prepared lines.
    /// The caller supplies lines of the same name, in their final order.
    fn replace_lines(&mut self, first: L, rest: Vec<L>) {
        let slot = self.replacement_slot(first.name(), |_| {});
        self.place_group(slot, first, rest);
    }

    fn replacement_slot(
        &mut self,
        name: &FieldName<L::NameData>,
        mut visit: impl FnMut(&L),
    ) -> Option<usize> {
        // Keep the first match as a slot so a single-line replacement
        // only moves unrelated lines if there were duplicate occurrences.
        let mut slot = None;
        let mut position = 0;
        self.lines.retain(|old| {
            if old.name() == name {
                visit(old);
                if slot.is_some() {
                    return false;
                }
                slot = Some(position);
            }
            position += 1;
            true
        });
        slot
    }

    /// The caller has dropped the other old lines, so `rest` must not panic.
    fn place_group(&mut self, slot: Option<usize>, first: L, rest: impl IntoIterator<Item = L>) {
        if let Some(index) = slot {
            self.lines[index] = first;
            self.lines.splice(index + 1..index + 1, rest);
        } else {
            self.lines.push(first);
            self.lines.extend(rest);
        }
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
    pub fn contains<D>(&self, name: &FieldName<D>) -> bool
    where
        FieldName<L::NameData>: PartialEq<FieldName<D>>,
    {
        self.lines.iter().any(|line| line.name() == name)
    }

    /// The values of the lines with `name`, in order, without splitting or
    /// combining them. The field's grammar determines how to read each value.
    ///
    /// The iterator borrows both the section and the lookup name. Each value
    /// it yields borrows only the section, so the name can be local to a lookup.
    ///
    /// ```
    /// use iku_semantics::field::{FieldName, FieldSection, FieldValue};
    ///
    /// fn first_cookie(fields: &FieldSection) -> Option<&FieldValue> {
    ///     let name = FieldName::COOKIE;
    ///     fields.get_all(&name).next()
    /// }
    /// # assert!(first_cookie(&FieldSection::new()).is_none());
    /// ```
    ///
    /// Continuing the search still requires the name.
    ///
    /// ```compile_fail,E0597
    /// use iku_semantics::field::{FieldName, FieldSection};
    ///
    /// let fields: FieldSection = FieldSection::new();
    /// let mut values = {
    ///     let name = FieldName::COOKIE;
    ///     fields.get_all(&name)
    /// };
    /// let _ = values.next();
    /// ```
    pub fn get_all<'a, D>(
        &'a self,
        name: &FieldName<D>,
    ) -> impl Iterator<Item = &'a FieldValue<L::ValueData>>
    where
        FieldName<L::NameData>: PartialEq<FieldName<D>>,
    {
        self.lines
            .iter()
            .filter(move |line| line.name() == name)
            .map(Field::value)
    }

    /// The combined field value of `name`: the values of its lines in order,
    /// separated by commas (RFC 9110 §5.3); `None` when no line has `name`.
    ///
    /// A single line is returned without copying.
    ///
    /// Use this only for fields that allow comma-separated values. For
    /// `Cookie`, the comma would change the meaning of the field. When
    /// leaving HTTP/2 or HTTP/3, use [`RequestHead::try_into_plain`] or
    /// [`ResponseHead::try_into_plain`] to join Cookie lines with `"; "`
    /// (RFC 9113 §8.2.3, RFC 9114 §4.2.1).
    ///
    /// [`RequestHead::try_into_plain`]: crate::head::RequestHead::try_into_plain
    /// [`ResponseHead::try_into_plain`]: crate::head::ResponseHead::try_into_plain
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

impl FieldSection<FieldLineWithoutIndexing> {
    /// Sets the field `name` to the lines with the values `first` and then
    /// `rest`, in order, as the typed setters do ([`SetField`]).
    ///
    /// The new lines take the place of the first old line of the field, and
    /// the other old lines of it go; unrelated lines keep their content and
    /// order. A field that was absent goes at the end. To remove a field, use
    /// [`remove_all`](Self::remove_all).
    ///
    /// `rest` is read to its end before the section changes, so a panic of its
    /// iterator leaves the section as it was.
    ///
    /// [`SetField`]: super::SetField
    pub fn replace_group(
        &mut self,
        name: FieldName,
        first: FieldValue,
        rest: impl IntoIterator<Item = FieldValue>,
    ) {
        let line = |value| FieldLineWithoutIndexing {
            name: name.clone(),
            value,
        };
        let rest = rest.into_iter().map(line).collect();
        self.replace_lines(line(first), rest);
    }
}

impl FieldSection {
    /// Sets the field `name` to the lines with the values `first` and then
    /// `rest`, in order, as the typed setters do ([`SetField`]).
    ///
    /// The new lines take the place of the first old line of the field, and
    /// the other old lines of it go; unrelated lines keep their content,
    /// order and policy. A field that was absent goes at the end. Every new
    /// line takes the strictest policy among the old lines of the field
    /// (`Never`, then `NoInsert`, then `Allow`), or the default policy of the
    /// name ([`FieldIndexing::default_for`]) when the field was absent. To
    /// remove a field, use [`remove_all`](Self::remove_all).
    ///
    /// `rest` is read to its end before the section changes, so a panic of its
    /// iterator leaves the section as it was.
    ///
    /// [`SetField`]: super::SetField
    pub fn replace_indexed_group(
        &mut self,
        name: FieldName,
        first: FieldValue,
        rest: impl IntoIterator<Item = FieldValue>,
    ) {
        use FieldIndexing::{Allow, Never, NoInsert};

        // Without other values, this allocates nothing.
        let rest: Vec<FieldValue> = rest.into_iter().collect();
        // Observe all the matches, including duplicates that will be
        // discarded, in one pass.
        let mut indexing = Allow;
        let slot = self.replacement_slot(&name, |old| {
            indexing = match (indexing, old.indexing) {
                (Never, _) | (_, Never) => Never,
                (NoInsert, _) | (_, NoInsert) => NoInsert,
                (Allow, Allow) => Allow,
            };
        });
        if slot.is_none() {
            indexing = FieldIndexing::default_for(&name);
        }
        let line = |value| FieldLine {
            name: name.clone(),
            value,
            indexing,
        };
        self.place_group(slot, line(first), rest.into_iter().map(line));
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
