//! The cursor that the parsers share (RFC 9651 §4.2), and the syntax errors
//! they report.

use bytes::{Buf, Bytes};
use core::ops::Range;
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// Two forward-only cursors over one field line. The scanner locates syntax
/// boundaries. The other cursor extracts the non-overlapping ranges that
/// need to be retained or decoded, without rescanning the line from its start.
pub(crate) struct Parser<'a, D: AsBuf + 'a> {
    scan: D::Buf<'a>,
    retain: D::Buf<'a>,
    len: usize,
}

impl<'a, D: AsBuf> Parser<'a, D> {
    pub(crate) fn new(source: &'a D) -> Self {
        let scan = source.as_buf();
        Self {
            len: scan.remaining(),
            scan,
            retain: source.as_buf(),
        }
    }

    /// A cursor at byte `index` of `source`, as if the bytes before it had
    /// been scanned: `index` is the position that [`Parser::index`] reported
    /// when parsing stopped. Resuming a line this way lets the caller drop
    /// the cursor, which borrows `source`, between two members.
    pub(crate) fn resume(source: &'a D, index: usize) -> Self {
        let mut parser = Self::new(source);
        parser.scan.advance(index);
        parser
    }

    /// Byte offset from the start of the field line, across chunks.
    pub(crate) fn index(&self) -> usize {
        self.len - self.scan.remaining()
    }

    pub(crate) fn peek(&self) -> Option<u8> {
        self.scan.chunk().first().copied()
    }

    pub(crate) fn is_empty(&self) -> bool {
        !self.scan.has_remaining()
    }

    pub(crate) fn advance(&mut self) {
        if self.scan.has_remaining() {
            self.scan.advance(1);
        }
    }

    pub(crate) fn next_byte(&mut self) -> Option<u8> {
        self.scan.has_remaining().then(|| self.scan.get_u8())
    }

    pub(crate) fn advance_while(&mut self, keep: impl Fn(u8) -> bool) {
        while self.scan.has_remaining() {
            let chunk = self.scan.chunk();
            if let Some(index) = chunk.iter().position(|&byte| !keep(byte)) {
                self.scan.advance(index);
                break;
            }
            self.scan.advance(chunk.len());
        }
    }

    pub(crate) fn skip_sp(&mut self) {
        self.advance_while(|byte| byte == b' ');
    }

    pub(crate) fn skip_ows(&mut self) {
        self.advance_while(|byte| byte == b' ' || byte == b'\t');
    }

    /// A previously scanned range. Callers request disjoint ranges in order.
    pub(crate) fn range(&mut self, range: Range<usize>) -> impl Buf + '_ {
        let previous = self.len - self.retain.remaining();
        debug_assert!(
            previous <= range.start && range.start <= range.end && range.end <= self.index()
        );
        self.retain.advance(range.start - previous);
        (&mut self.retain).take(range.len())
    }

    /// Retain just this range, sharing storage when the cursor supports it.
    pub(crate) fn bytes(&mut self, range: Range<usize>) -> Bytes {
        let n = range.len();
        self.range(range).copy_to_bytes(n)
    }

    #[cfg(test)]
    pub(crate) fn into_rest(mut self) -> Bytes {
        self.scan.copy_to_bytes(self.scan.remaining())
    }

    #[cfg(test)]
    pub(crate) fn skip(&mut self, count: usize) {
        self.scan.advance(count);
    }
}

/// A field line is not a structured field of the expected type (RFC 9651
/// §4.2).
///
/// Each variant holds `index`: where in the line the rule breaks, counted in
/// bytes from the start of the line. An index equal to the length of the line
/// means that the line ends too soon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SyntaxError {
    /// A list or a dictionary ends right after a comma (§4.2.1, §4.2.2).
    #[snafu(display("the list ends after a comma at byte {index}"))]
    TrailingComma {
        /// Where the line ends.
        index: usize,
    },
    /// A member of a list or a dictionary is followed by something other than
    /// a comma (§4.2.1, §4.2.2).
    #[snafu(display("expected a comma at byte {index}"))]
    ExpectedComma {
        /// The byte that is not a comma.
        index: usize,
    },
    /// An item is followed by more than spaces (§4.2).
    #[snafu(display("unexpected bytes after the item at byte {index}"))]
    TrailingCharacters {
        /// The first byte after the item.
        index: usize,
    },
    /// No bare item starts here (§4.2.3.1).
    #[snafu(display("no bare item starts at byte {index}"))]
    InvalidBareItemStart {
        /// The byte, or the end of the line.
        index: usize,
    },
    /// No key starts here: a key starts with a lowercase letter or `*`
    /// (§4.2.3.3).
    #[snafu(display("no key starts at byte {index}"))]
    InvalidKeyStart {
        /// The byte, or the end of the line.
        index: usize,
    },
    /// An inner list has no closing parenthesis (§4.2.1.2).
    #[snafu(display("the inner list that opens at byte {index} is not closed"))]
    UnclosedInnerList {
        /// The opening parenthesis.
        index: usize,
    },
    /// An item of an inner list is followed by something other than a space
    /// or the closing parenthesis (§4.2.1.2).
    #[snafu(display("expected a space or `)` in the inner list at byte {index}"))]
    ExpectedInnerListDelimiter {
        /// The byte that is neither.
        index: usize,
    },
    /// A `-` is not followed by a digit (§4.2.4).
    #[snafu(display("expected a digit at byte {index}"))]
    MissingDigit {
        /// The byte that is not a digit, or the end of the line.
        index: usize,
    },
    /// A number has more than 15 digits before any decimal point (§4.2.4):
    /// too long for an integer, and for a decimal too.
    #[snafu(display("the number has more than 15 digits at byte {index}"))]
    IntegerTooLong {
        /// The sixteenth digit.
        index: usize,
    },
    /// A decimal has more than 12 digits before its point (§4.2.4).
    #[snafu(display("the decimal has more than 12 integer digits at byte {index}"))]
    IntegerPartTooLong {
        /// The decimal point.
        index: usize,
    },
    /// A decimal has more than 3 digits after its point (§4.2.4).
    #[snafu(display("the decimal has more than 3 fractional digits at byte {index}"))]
    FractionTooLong {
        /// The fourth fractional digit.
        index: usize,
    },
    /// A decimal point is not followed by a digit (§4.2.4).
    #[snafu(display("the decimal point at byte {index} has no digit after it"))]
    EmptyFraction {
        /// The decimal point.
        index: usize,
    },
    /// A string has no closing quote (§4.2.5).
    #[snafu(display("the string that opens at byte {index} is not closed"))]
    UnclosedString {
        /// The opening quote.
        index: usize,
    },
    /// A backslash in a string escapes something other than `"` or `\`
    /// (§4.2.5).
    #[snafu(display("invalid escape in a string at byte {index}"))]
    InvalidStringEscape {
        /// The byte after the backslash.
        index: usize,
    },
    /// A string holds a byte that is not visible ASCII or a space (§4.2.5).
    #[snafu(display("invalid byte in a string at byte {index}"))]
    InvalidStringCharacter {
        /// The byte.
        index: usize,
    },
    /// A byte sequence has no closing colon (§4.2.7).
    #[snafu(display("the byte sequence that opens at byte {index} is not closed"))]
    UnclosedByteSequence {
        /// The opening colon.
        index: usize,
    },
    /// A byte sequence holds a byte outside the base64 alphabet (§4.2.7).
    #[snafu(display("invalid base64 byte at byte {index}"))]
    InvalidBase64Character {
        /// The byte.
        index: usize,
    },
    /// A byte sequence holds `=` before its end, or more than two (§4.2.7,
    /// RFC 4648 §4).
    #[snafu(display("misplaced base64 padding at byte {index}"))]
    MisplacedBase64Padding {
        /// The first `=` that is out of place.
        index: usize,
    },
    /// A byte sequence holds a number of base64 digits that no bytes encode
    /// to: one more than a multiple of four (RFC 4648 §4).
    #[snafu(display("the byte sequence at byte {index} has an impossible length"))]
    InvalidBase64Length {
        /// The opening colon.
        index: usize,
    },
    /// A `?` is not followed by `0` or `1` (§4.2.8).
    #[snafu(display("expected `0` or `1` at byte {index}"))]
    InvalidBoolean {
        /// The byte after `?`, or the end of the line.
        index: usize,
    },
    /// A date is a decimal, not an integer (§4.2.9).
    #[snafu(display("the date at byte {index} is not an integer"))]
    DecimalDate {
        /// The first byte of the number.
        index: usize,
    },
    /// A `%` that starts a display string is not followed by `"` (§4.2.10).
    #[snafu(display("expected `\"` at byte {index}"))]
    ExpectedDisplayStringQuote {
        /// The byte after `%`, or the end of the line.
        index: usize,
    },
    /// A display string has no closing quote (§4.2.10).
    #[snafu(display("the display string that opens at byte {index} is not closed"))]
    UnclosedDisplayString {
        /// The `%` that starts it.
        index: usize,
    },
    /// A display string holds a byte that is not visible ASCII or a space
    /// (§4.2.10).
    #[snafu(display("invalid byte in a display string at byte {index}"))]
    InvalidDisplayStringCharacter {
        /// The byte.
        index: usize,
    },
    /// A `%` in a display string is not followed by two lowercase
    /// hexadecimal digits (§4.2.10).
    #[snafu(display("invalid percent-encoding at byte {index}"))]
    InvalidPercentEncoding {
        /// The `%`.
        index: usize,
    },
    /// A display string decodes to bytes that are not UTF-8 (§4.2.10).
    #[snafu(display("the display string at byte {index} is not UTF-8"))]
    InvalidUtf8 {
        /// The `%` that starts it.
        index: usize,
    },
}

impl SyntaxError {
    /// Where in the line the rule breaks, in bytes from its start.
    pub const fn index(self) -> usize {
        match self {
            Self::TrailingComma { index }
            | Self::ExpectedComma { index }
            | Self::TrailingCharacters { index }
            | Self::InvalidBareItemStart { index }
            | Self::InvalidKeyStart { index }
            | Self::UnclosedInnerList { index }
            | Self::ExpectedInnerListDelimiter { index }
            | Self::MissingDigit { index }
            | Self::IntegerTooLong { index }
            | Self::IntegerPartTooLong { index }
            | Self::FractionTooLong { index }
            | Self::EmptyFraction { index }
            | Self::UnclosedString { index }
            | Self::InvalidStringEscape { index }
            | Self::InvalidStringCharacter { index }
            | Self::UnclosedByteSequence { index }
            | Self::InvalidBase64Character { index }
            | Self::MisplacedBase64Padding { index }
            | Self::InvalidBase64Length { index }
            | Self::InvalidBoolean { index }
            | Self::DecimalDate { index }
            | Self::ExpectedDisplayStringQuote { index }
            | Self::UnclosedDisplayString { index }
            | Self::InvalidDisplayStringCharacter { index }
            | Self::InvalidPercentEncoding { index }
            | Self::InvalidUtf8 { index } => index,
        }
    }
}
