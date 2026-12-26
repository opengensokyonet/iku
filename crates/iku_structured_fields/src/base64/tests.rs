use super::*;
use alloc::vec;

fn decode(input: &[u8]) -> Result<Vec<u8>, SyntaxError> {
    // The opening colon follows "a, " in the field line.
    super::decode(input, 3)
}

fn encoded(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    encode(input, &mut out);
    out
}

#[test]
fn encodes_the_vectors_of_rfc_4648() {
    for (plain, text) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(encoded(plain.as_bytes()), text.as_bytes(), "{plain}");
    }
}

#[test]
fn encodes_with_the_standard_alphabet() {
    assert_eq!(encoded(&[0xfb, 0xff, 0xbf]), b"+/+/");
    assert_eq!(encoded(&[0x00]), b"AA==");
    assert_eq!(encoded(&[0xff]), b"/w==");
    assert_eq!(encoded(&[0x00, 0x10, 0x83]), b"ABCD");
}

#[test]
fn encode_appends_to_the_output() {
    let mut out = b"x".to_vec();
    encode(b"f", &mut out);
    assert_eq!(out, b"xZg==");
}

#[test]
fn decodes_the_vectors_of_rfc_4648() {
    for (plain, text) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(decode(text.as_bytes()).unwrap(), plain.as_bytes(), "{text}");
    }
}

#[test]
fn decodes_the_standard_alphabet() {
    assert_eq!(decode(b"+/+/").unwrap(), vec![0xfb, 0xff, 0xbf]);
    assert_eq!(decode(b"/w==").unwrap(), vec![0xff]);
}

#[test]
fn missing_padding_is_accepted() {
    assert_eq!(decode(b"Zg").unwrap(), b"f");
    assert_eq!(decode(b"Zm8").unwrap(), b"fo");
    assert_eq!(decode(b"Zm9vYg").unwrap(), b"foob");
    assert_eq!(decode(b"Zm9vYmE").unwrap(), b"fooba");
    // Partial padding too.
    assert_eq!(decode(b"Zg=").unwrap(), b"f");
}

#[test]
fn non_zero_pad_bits_are_accepted() {
    // `Zh` is `Zg` with a one in the unused bits.
    assert_eq!(decode(b"Zh==").unwrap(), b"f");
    assert_eq!(decode(b"Zh").unwrap(), b"f");
    assert_eq!(decode(b"Zm9=").unwrap(), b"fo");
    assert_eq!(
        decode(b"/").unwrap_err(),
        SyntaxError::InvalidBase64Length { index: 3 }
    );
    assert_eq!(decode(b"//").unwrap(), vec![0xff]);
    assert_eq!(decode(b"///").unwrap(), vec![0xff, 0xff]);
}

#[test]
fn characters_outside_the_alphabet_fail() {
    for (text, index) in [
        (&b"Zm9v*"[..], 8),
        (b"-_", 4),
        (b"Zm 9v", 6),
        (b"Zm9v\n", 8),
        (b"Zm\xc3", 6),
        // A bad character after padding is reported where it is.
        (b"Zg=*", 7),
    ] {
        assert_eq!(
            decode(text).unwrap_err(),
            SyntaxError::InvalidBase64Character { index },
            "{text:?}"
        );
    }
}

#[test]
fn padding_in_the_wrong_place_fails() {
    for (text, index) in [
        ("Zg=a", 6),
        ("Zg===", 8),
        ("Zm9v=", 8),
        ("Zm8==", 8),
        ("====", 4),
        ("=Zg", 4),
        ("Zg==Zg==", 6),
    ] {
        assert_eq!(
            decode(text.as_bytes()).unwrap_err(),
            SyntaxError::MisplacedBase64Padding { index },
            "{text}"
        );
    }
}

#[test]
fn one_digit_too_many_fails() {
    for text in ["Z", "Zm9vY", "Zm9vYmFyY", "Z=", "Z==", "Z==="] {
        assert_eq!(
            decode(text.as_bytes()).unwrap_err(),
            SyntaxError::InvalidBase64Length { index: 3 },
            "{text}"
        );
    }
}

#[test]
fn round_trips_every_length() {
    for length in 0..=40usize {
        let input: Vec<u8> = (0..length).map(|n| (n * 37 + 11) as u8).collect();
        let text = encoded(&input);
        assert_eq!(text.len() % 4, 0);
        assert_eq!(decode(&text).unwrap(), input, "{length}");
    }
}

#[test]
fn round_trips_every_byte_value() {
    let input: Vec<u8> = (0..=255).collect();
    assert_eq!(decode(&encoded(&input)).unwrap(), input);
}
