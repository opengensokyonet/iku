//! A reference reading and writing of structured field values, following the
//! algorithms of RFC 9651 §4.1 and §4.2 over one byte string.
//!
//! Where §4.2.7 leaves a choice to the parser, it takes the one iku documents:
//! missing `=` padding of a byte sequence is supplied, spare bits are
//! ignored, and padding beyond a multiple of four is refused.

/// A bare item (§3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bare {
    Integer(i64),
    /// In thousandths.
    Decimal(i64),
    String(Vec<u8>),
    Token(Vec<u8>),
    ByteSequence(Vec<u8>),
    Boolean(bool),
    Date(i64),
    DisplayString(String),
}

pub type Parameters = Vec<(Vec<u8>, Bare)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub bare: Bare,
    pub parameters: Parameters,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Member {
    Item(Item),
    InnerList(Vec<Item>, Parameters),
}

/// The members of one line, up to the first failure.
#[derive(Debug)]
pub struct Line<T> {
    pub members: Vec<T>,
    pub whole: bool,
}

/// Sets `key` in an ordered map: in its place if it is there (§4.2.2,
/// §4.2.3.2).
pub fn put<V>(map: &mut Vec<(Vec<u8>, V)>, key: Vec<u8>, value: V) {
    match map.iter_mut().find(|(name, _)| *name == key) {
        Some(entry) => entry.1 = value,
        None => map.push((key, value)),
    }
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
}

type Parsed<T> = Result<T, ()>;

impl Input<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn next(&mut self) -> Parsed<u8> {
        let byte = self.peek().ok_or(())?;
        self.at += 1;
        Ok(byte)
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> Vec<u8> {
        let start = self.at;
        while self.peek().is_some_and(&keep) {
            self.at += 1;
        }
        self.bytes[start..self.at].to_vec()
    }

    fn end(&self) -> bool {
        self.at == self.bytes.len()
    }

    fn number(&mut self) -> Parsed<Bare> {
        let sign = if self.eat(b'-') { -1 } else { 1 };
        let whole = self.take_while(|b| b.is_ascii_digit());
        if whole.is_empty() {
            return Err(());
        }
        let value = |digits: &[u8]| {
            digits
                .iter()
                .fold(0i64, |n, &d| n * 10 + i64::from(d - b'0'))
        };
        if !self.eat(b'.') {
            if whole.len() > 15 {
                return Err(());
            }
            return Ok(Bare::Integer(sign * value(&whole)));
        }
        let fraction = self.take_while(|b| b.is_ascii_digit());
        if whole.len() > 12 || fraction.is_empty() || fraction.len() > 3 {
            return Err(());
        }
        let mut thousandths = fraction.clone();
        thousandths.resize(3, b'0');
        Ok(Bare::Decimal(
            sign * (value(&whole) * 1000 + value(&thousandths)),
        ))
    }

    fn string(&mut self) -> Parsed<Bare> {
        let mut out = Vec::new();
        loop {
            match self.next()? {
                b'\\' => match self.next()? {
                    escaped @ (b'"' | b'\\') => out.push(escaped),
                    _ => return Err(()),
                },
                b'"' => return Ok(Bare::String(out)),
                byte @ 0x20..=0x7e => out.push(byte),
                _ => return Err(()),
            }
        }
    }

    fn byte_sequence(&mut self) -> Parsed<Bare> {
        let content = self.take_while(|b| b != b':');
        if !self.eat(b':') {
            return Err(());
        }
        base64_decode(&content).map(Bare::ByteSequence)
    }

    fn display_string(&mut self) -> Parsed<Bare> {
        if !self.eat(b'"') {
            return Err(());
        }
        let mut out = Vec::new();
        loop {
            match self.next()? {
                b'"' => break,
                b'%' => {
                    let mut octet = 0;
                    for _ in 0..2 {
                        let digit = match self.next()? {
                            d @ b'0'..=b'9' => d - b'0',
                            d @ b'a'..=b'f' => d - b'a' + 10,
                            _ => return Err(()),
                        };
                        octet = octet * 16 + digit;
                    }
                    out.push(octet);
                }
                byte @ 0x20..=0x7e => out.push(byte),
                _ => return Err(()),
            }
        }
        String::from_utf8(out)
            .map(Bare::DisplayString)
            .map_err(|_| ())
    }

    fn bare(&mut self) -> Parsed<Bare> {
        match self.peek().ok_or(())? {
            b'-' | b'0'..=b'9' => self.number(),
            b'"' => {
                self.at += 1;
                self.string()
            }
            b'*' | b'A'..=b'Z' | b'a'..=b'z' => Ok(Bare::Token(self.take_while(is_token_byte))),
            b':' => {
                self.at += 1;
                self.byte_sequence()
            }
            b'?' => {
                self.at += 1;
                match self.next()? {
                    b'0' => Ok(Bare::Boolean(false)),
                    b'1' => Ok(Bare::Boolean(true)),
                    _ => Err(()),
                }
            }
            b'@' => {
                self.at += 1;
                match self.number()? {
                    Bare::Integer(seconds) => Ok(Bare::Date(seconds)),
                    _ => Err(()),
                }
            }
            b'%' => {
                self.at += 1;
                self.display_string()
            }
            _ => Err(()),
        }
    }

    fn key(&mut self) -> Parsed<Vec<u8>> {
        if !self.peek().is_some_and(is_key_start) {
            return Err(());
        }
        Ok(self.take_while(is_key_byte))
    }

    fn parameters(&mut self) -> Parsed<Parameters> {
        let mut parameters = Vec::new();
        while self.eat(b';') {
            self.take_while(|b| b == b' ');
            let key = self.key()?;
            let value = if self.eat(b'=') {
                self.bare()?
            } else {
                Bare::Boolean(true)
            };
            put(&mut parameters, key, value);
        }
        Ok(parameters)
    }

    fn item(&mut self) -> Parsed<Item> {
        let bare = self.bare()?;
        let parameters = self.parameters()?;
        Ok(Item { bare, parameters })
    }

    fn member(&mut self) -> Parsed<Member> {
        if !self.eat(b'(') {
            return self.item().map(Member::Item);
        }
        let mut items = Vec::new();
        loop {
            self.take_while(|b| b == b' ');
            if self.eat(b')') {
                return Ok(Member::InnerList(items, self.parameters()?));
            }
            items.push(self.item()?);
            if !matches!(self.peek(), Some(b' ' | b')')) {
                return Err(());
            }
        }
    }

    fn entry(&mut self) -> Parsed<(Vec<u8>, Member)> {
        let key = self.key()?;
        let member = if self.eat(b'=') {
            self.member()?
        } else {
            Member::Item(Item {
                bare: Bare::Boolean(true),
                parameters: self.parameters()?,
            })
        };
        Ok((key, member))
    }

    /// §4.2.1 and §4.2.2, after the leading spaces of §4.2.
    fn members<T>(mut self, member: fn(&mut Self) -> Parsed<T>) -> Line<T> {
        let mut members = Vec::new();
        self.take_while(|b| b == b' ');
        while !self.end() {
            let Ok(next) = member(&mut self) else {
                return Line {
                    members,
                    whole: false,
                };
            };
            members.push(next);
            self.take_while(is_ows);
            if self.end() {
                break;
            }
            let comma = self.eat(b',');
            self.take_while(is_ows);
            if !comma || self.end() {
                return Line {
                    members,
                    whole: false,
                };
            }
        }
        Line {
            members,
            whole: true,
        }
    }
}

const fn is_ows(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

pub fn is_token_start(byte: u8) -> bool {
    byte == b'*' || byte.is_ascii_alphabetic()
}

pub fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~:/".contains(&byte)
}

pub fn is_key_start(byte: u8) -> bool {
    byte == b'*' || byte.is_ascii_lowercase()
}

pub fn is_key_byte(byte: u8) -> bool {
    is_key_start(byte) || byte.is_ascii_digit() || b"_-.".contains(&byte)
}

/// One line as an item field (§4.2).
pub fn item(bytes: &[u8]) -> Option<Item> {
    let mut input = Input { bytes, at: 0 };
    input.take_while(|b| b == b' ');
    let item = input.item().ok()?;
    input.take_while(|b| b == b' ');
    input.end().then_some(item)
}

/// The members of one line of a list field.
pub fn list(bytes: &[u8]) -> Line<Member> {
    Input { bytes, at: 0 }.members(Input::member)
}

/// The members of one line of a dictionary field, repeated keys and all.
pub fn dictionary(bytes: &[u8]) -> Line<(Vec<u8>, Member)> {
    Input { bytes, at: 0 }.members(Input::entry)
}

const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_decode(content: &[u8]) -> Parsed<Vec<u8>> {
    let digits = content.len() - content.iter().rev().take_while(|&&b| b == b'=').count();
    let padding = content.len() - digits;
    if digits % 4 == 1 || padding > (4 - digits % 4) % 4 {
        return Err(());
    }
    let mut bits = Vec::new();
    for byte in &content[..digits] {
        let value = ALPHABET.iter().position(|a| a == byte).ok_or(())?;
        bits.extend((0..6).rev().map(|i| value >> i & 1));
    }
    let (octets, _) = bits.as_chunks::<8>();
    Ok(octets
        .iter()
        .map(|octet| octet.iter().fold(0u8, |n, &bit| n * 2 + bit as u8))
        .collect())
}

fn base64_encode(bytes: &[u8], out: &mut Vec<u8>) {
    let bits: Vec<usize> = bytes
        .iter()
        .flat_map(|&b| (0..8).rev().map(move |i| usize::from(b >> i & 1)))
        .collect();
    let start = out.len();
    for sextet in bits.chunks(6) {
        let value = (0..6).fold(0, |n, i| n * 2 + sextet.get(i).copied().unwrap_or(0));
        out.push(ALPHABET[value]);
    }
    while (out.len() - start) % 4 != 0 {
        out.push(b'=');
    }
}

fn write_bare(bare: &Bare, out: &mut Vec<u8>) {
    match bare {
        Bare::Integer(n) => out.extend(n.to_string().bytes()),
        Bare::Decimal(n) => {
            let (sign, n) = (if *n < 0 { "-" } else { "" }, n.unsigned_abs());
            let fraction = format!("{:03}", n % 1000);
            let fraction = fraction.trim_end_matches('0');
            let fraction = if fraction.is_empty() { "0" } else { fraction };
            out.extend(format!("{sign}{}.{fraction}", n / 1000).bytes());
        }
        Bare::String(bytes) => {
            out.push(b'"');
            for &byte in bytes {
                if byte == b'"' || byte == b'\\' {
                    out.push(b'\\');
                }
                out.push(byte);
            }
            out.push(b'"');
        }
        Bare::Token(bytes) => out.extend_from_slice(bytes),
        Bare::ByteSequence(bytes) => {
            out.push(b':');
            base64_encode(bytes, out);
            out.push(b':');
        }
        Bare::Boolean(value) => out.extend_from_slice(if *value { b"?1" } else { b"?0" }),
        Bare::Date(seconds) => out.extend(format!("@{seconds}").bytes()),
        Bare::DisplayString(text) => {
            out.extend_from_slice(b"%\"");
            for byte in text.bytes() {
                if byte == b'%' || byte == b'"' || !(0x20..=0x7e).contains(&byte) {
                    out.extend(format!("%{byte:02x}").bytes());
                } else {
                    out.push(byte);
                }
            }
            out.push(b'"');
        }
    }
}

fn write_parameters(parameters: &Parameters, out: &mut Vec<u8>) {
    for (key, value) in parameters {
        out.push(b';');
        out.extend_from_slice(key);
        if *value != Bare::Boolean(true) {
            out.push(b'=');
            write_bare(value, out);
        }
    }
}

/// §4.1.3.
pub fn write_item(item: &Item, out: &mut Vec<u8>) {
    write_bare(&item.bare, out);
    write_parameters(&item.parameters, out);
}

fn write_member(member: &Member, out: &mut Vec<u8>) {
    match member {
        Member::Item(item) => write_item(item, out),
        Member::InnerList(items, parameters) => {
            out.push(b'(');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b' ');
                }
                write_item(item, out);
            }
            out.push(b')');
            write_parameters(parameters, out);
        }
    }
}

/// §4.1.1; `None` for the empty list, which is not sent.
pub fn write_list(members: &[Member]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for (index, member) in members.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(b", ");
        }
        write_member(member, &mut out);
    }
    (!members.is_empty()).then_some(out)
}

/// §4.1.2.
pub fn write_dictionary(entries: &[(Vec<u8>, Member)]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for (index, (key, member)) in entries.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(b", ");
        }
        out.extend_from_slice(key);
        match member {
            Member::Item(item) if item.bare == Bare::Boolean(true) => {
                write_parameters(&item.parameters, &mut out);
            }
            _ => {
                out.push(b'=');
                write_member(member, &mut out);
            }
        }
    }
    (!entries.is_empty()).then_some(out)
}
