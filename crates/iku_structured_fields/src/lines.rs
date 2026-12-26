//! The members of a list or a dictionary over the lines of a field (RFC 9651
//! §4.2).

use crate::syntax::{ExpectedCommaSnafu, Parser, SyntaxError, TrailingCommaSnafu};
use core::{borrow::Borrow, iter::Peekable};
use iku_semantics::field::FieldValue;
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// Parses the next member of a list or a dictionary in `parser` (§4.2.1,
/// §4.2.2): `None` at the end of the line. `after_member` tells whether a
/// member has been read from this line, so that a comma comes first.
pub(crate) fn next_member<'a, D: AsBuf, T>(
    parser: &mut Parser<'a, D>,
    after_member: &mut bool,
    parse_member: fn(&mut Parser<'a, D>) -> Result<T, SyntaxError>,
) -> Result<Option<T>, SyntaxError> {
    if *after_member {
        parser.skip_ows();
        if parser.is_empty() {
            return Ok(None);
        }
        if parser.peek() != Some(b',') {
            return ExpectedCommaSnafu {
                index: parser.index(),
            }
            .fail();
        }
        parser.advance();
        parser.skip_ows();
        if parser.is_empty() {
            return TrailingCommaSnafu {
                index: parser.index(),
            }
            .fail();
        }
    } else {
        parser.skip_sp();
        if parser.is_empty() {
            return Ok(None);
        }
    }
    let member = parse_member(parser)?;
    *after_member = true;
    Ok(Some(member))
}

/// Both iterators follow the same line boundaries. Only the cursor kept
/// between members differs.
enum State<C> {
    BeforeLine {
        /// The index of the next line, from 0.
        line: usize,
    },
    InLine {
        line: usize,
        cursor: C,
        after_member: bool,
    },
    /// After the last line, or after an error.
    Done,
}

impl<C> State<C> {
    fn next<D: AsBuf, I: Iterator<Item: Borrow<FieldValue<D>>>, T>(
        &mut self,
        lines: &mut Peekable<I>,
        start: impl Fn(I::Item) -> C,
        read: impl Fn(&mut C, &mut bool) -> Result<Option<T>, SyntaxError>,
    ) -> Option<Result<T, FieldLinesError>> {
        loop {
            match self {
                Self::Done => return None,
                Self::BeforeLine { line } => {
                    let Some(value) = lines.next() else {
                        *self = Self::Done;
                        return None;
                    };
                    let line = *line;
                    if value.borrow().is_empty() {
                        // Combined with other lines, an empty line leaves
                        // two commas together, or one at an end (§4.2).
                        *self = Self::Done;
                        return (line > 0 || lines.peek().is_some())
                            .then_some(Err(FieldLinesError::EmptyLine { line }));
                    }
                    *self = Self::InLine {
                        line,
                        cursor: start(value),
                        after_member: false,
                    };
                }
                Self::InLine {
                    line,
                    cursor,
                    after_member,
                } => {
                    let line = *line;
                    match read(cursor, after_member) {
                        Ok(Some(member)) => return Some(Ok(member)),
                        Ok(None) => *self = Self::BeforeLine { line: line + 1 },
                        Err(source) => {
                            *self = Self::Done;
                            return Some(Err(FieldLinesError::Syntax { line, source }));
                        }
                    }
                }
            }
        }
    }
}

/// The members of a list or a dictionary over several field lines, parsed
/// one at a time, as if the lines were combined with commas (§4.2).
pub(crate) struct LineMembers<'a, D: AsBuf + 'a, I: Iterator<Item = &'a FieldValue<D>>, T> {
    lines: Peekable<I>,
    state: State<Parser<'a, FieldValue<D>>>,
    parse_member: fn(&mut Parser<'a, FieldValue<D>>) -> Result<T, SyntaxError>,
}

impl<'a, D: AsBuf + 'a, I: Iterator<Item = &'a FieldValue<D>>, T> LineMembers<'a, D, I, T> {
    pub(crate) fn new(
        lines: I,
        parse_member: fn(&mut Parser<'a, FieldValue<D>>) -> Result<T, SyntaxError>,
    ) -> Self {
        Self {
            lines: lines.peekable(),
            state: State::BeforeLine { line: 0 },
            parse_member,
        }
    }
}

impl<'a, D: AsBuf + 'a, I: Iterator<Item = &'a FieldValue<D>>, T> Iterator
    for LineMembers<'a, D, I, T>
{
    type Item = Result<T, FieldLinesError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.state
            .next(&mut self.lines, Parser::new, |parser, after_member| {
                next_member(parser, after_member, self.parse_member)
            })
    }
}

/// The members of a list or a dictionary over several field lines that the
/// iterator hands over by value, parsed one at a time, as if the lines were
/// combined with commas (§4.2). It gives what [`LineMembers`] gives over the
/// same lines.
///
/// A line is held while its members are read. The parser borrows the line,
/// so it cannot be kept between two members: each member resumes the line at
/// the byte where the previous one ended.
pub(crate) struct OwnedLineMembers<D: AsBuf, I: Iterator<Item = FieldValue<D>>, T> {
    lines: Peekable<I>,
    state: State<OwnedLine<D>>,
    parse_member: fn(&mut Parser<'_, FieldValue<D>>) -> Result<T, SyntaxError>,
}

struct OwnedLine<D> {
    value: FieldValue<D>,
    /// Byte offset just after the previous member, or 0 at the start.
    offset: usize,
}

impl<D: AsBuf, I: Iterator<Item = FieldValue<D>>, T> OwnedLineMembers<D, I, T> {
    pub(crate) fn new(
        lines: I,
        parse_member: fn(&mut Parser<'_, FieldValue<D>>) -> Result<T, SyntaxError>,
    ) -> Self {
        Self {
            lines: lines.peekable(),
            state: State::BeforeLine { line: 0 },
            parse_member,
        }
    }
}

impl<D: AsBuf, I: Iterator<Item = FieldValue<D>>, T> Iterator for OwnedLineMembers<D, I, T> {
    type Item = Result<T, FieldLinesError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.state.next(
            &mut self.lines,
            |value| OwnedLine { value, offset: 0 },
            |line, after_member| {
                let mut parser = Parser::resume(&line.value, line.offset);
                let member = next_member(&mut parser, after_member, self.parse_member)?;
                if member.is_some() {
                    line.offset = parser.index();
                }
                Ok(member)
            },
        )
    }
}

/// The lines of a field are not a list or a dictionary (RFC 9651 §4.2).
///
/// `line` is the index of the line among the lines of the field, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum FieldLinesError {
    /// A line is not well-formed.
    #[snafu(display("field line {line} is not well-formed"))]
    Syntax {
        /// Which line.
        line: usize,
        /// Which rule it breaks, and where.
        source: SyntaxError,
    },
    /// One of several lines is empty, so the combined value has a comma with
    /// no member on one side of it.
    #[snafu(display("field line {line} is empty, one of several"))]
    EmptyLine {
        /// Which line.
        line: usize,
    },
}

#[cfg(test)]
mod tests;
