//! The members of a list or a dictionary over the lines of a field (RFC 9651
//! §4.2).

use crate::syntax::{ExpectedCommaSnafu, Parser, SyntaxError, TrailingCommaSnafu};
use core::iter::Peekable;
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

/// The members of a list or a dictionary over several field lines, parsed
/// one at a time, as if the lines were combined with commas (§4.2).
pub(crate) struct LineMembers<'a, D: AsBuf + 'a, I: Iterator<Item = &'a FieldValue<D>>, T> {
    lines: Peekable<I>,
    state: State<'a, D>,
    parse_member: fn(&mut Parser<'a, FieldValue<D>>) -> Result<T, SyntaxError>,
}

/// Where a [`LineMembers`] is in the lines.
enum State<'a, D: AsBuf + 'a> {
    /// Before a line: the first one, or the one after a line that has ended.
    BeforeLine {
        /// The index that the next line has, from 0.
        line: usize,
    },
    /// In a line that is not empty.
    InLine {
        /// The index of the line.
        line: usize,
        /// The rest of the line.
        parser: Parser<'a, FieldValue<D>>,
        /// Whether a member has been read from this line, so that a comma
        /// comes before the next one.
        after_member: bool,
    },
    /// After the last line, or after an error.
    Done,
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
        loop {
            match &mut self.state {
                State::Done => return None,
                State::BeforeLine { line } => {
                    let Some(value) = self.lines.next() else {
                        self.state = State::Done;
                        return None;
                    };
                    let line = *line;
                    if value.is_empty() {
                        // Combined with the other lines, an empty line leaves
                        // two commas together, or one at an end (§4.2).
                        if line > 0 || self.lines.peek().is_some() {
                            self.state = State::Done;
                            return Some(Err(FieldLinesError::EmptyLine { line }));
                        }
                        self.state = State::BeforeLine { line: line + 1 };
                        continue;
                    }
                    self.state = State::InLine {
                        line,
                        parser: Parser::new(value),
                        after_member: false,
                    };
                }
                State::InLine {
                    line,
                    parser,
                    after_member,
                } => {
                    let line = *line;
                    match next_member(parser, after_member, self.parse_member) {
                        Ok(Some(member)) => return Some(Ok(member)),
                        Ok(None) => self.state = State::BeforeLine { line: line + 1 },
                        Err(source) => {
                            self.state = State::Done;
                            return Some(Err(FieldLinesError::Syntax { line, source }));
                        }
                    }
                }
            }
        }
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
    state: OwnedState<D>,
    parse_member: fn(&mut Parser<'_, FieldValue<D>>) -> Result<T, SyntaxError>,
}

/// Where an [`OwnedLineMembers`] is in the lines.
enum OwnedState<D: AsBuf> {
    /// Before a line: the first one, or the one after a line that has ended.
    BeforeLine {
        /// The index that the next line has, from 0.
        line: usize,
    },
    /// In a line that is not empty.
    InLine {
        /// The index of the line.
        line: usize,
        /// The line.
        value: FieldValue<D>,
        /// Where the previous member ended, in bytes from the start of the
        /// line; 0 before the first member.
        offset: usize,
        /// Whether a member has been read from this line, so that a comma
        /// comes before the next one.
        after_member: bool,
    },
    /// After the last line, or after an error.
    Done,
}

impl<D: AsBuf, I: Iterator<Item = FieldValue<D>>, T> OwnedLineMembers<D, I, T> {
    pub(crate) fn new(
        lines: I,
        parse_member: fn(&mut Parser<'_, FieldValue<D>>) -> Result<T, SyntaxError>,
    ) -> Self {
        Self {
            lines: lines.peekable(),
            state: OwnedState::BeforeLine { line: 0 },
            parse_member,
        }
    }
}

impl<D: AsBuf, I: Iterator<Item = FieldValue<D>>, T> Iterator for OwnedLineMembers<D, I, T> {
    type Item = Result<T, FieldLinesError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match &mut self.state {
                OwnedState::Done => return None,
                OwnedState::BeforeLine { line } => {
                    let Some(value) = self.lines.next() else {
                        self.state = OwnedState::Done;
                        return None;
                    };
                    let line = *line;
                    if value.is_empty() {
                        // Combined with the other lines, an empty line leaves
                        // two commas together, or one at an end (§4.2).
                        if line > 0 || self.lines.peek().is_some() {
                            self.state = OwnedState::Done;
                            return Some(Err(FieldLinesError::EmptyLine { line }));
                        }
                        self.state = OwnedState::BeforeLine { line: line + 1 };
                        continue;
                    }
                    self.state = OwnedState::InLine {
                        line,
                        value,
                        offset: 0,
                        after_member: false,
                    };
                }
                OwnedState::InLine {
                    line,
                    value,
                    offset,
                    after_member,
                } => {
                    let line = *line;
                    // The parser, which borrows the line, ends with this block.
                    let (result, end) = {
                        let mut parser = Parser::resume(&*value, *offset);
                        let result = next_member(&mut parser, after_member, self.parse_member);
                        (result, parser.index())
                    };
                    match result {
                        Ok(Some(member)) => {
                            *offset = end;
                            return Some(Ok(member));
                        }
                        Ok(None) => self.state = OwnedState::BeforeLine { line: line + 1 },
                        Err(source) => {
                            self.state = OwnedState::Done;
                            return Some(Err(FieldLinesError::Syntax { line, source }));
                        }
                    }
                }
            }
        }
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
