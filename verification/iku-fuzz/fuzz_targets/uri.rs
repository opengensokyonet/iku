//! The scheme, authority and path with query of `iku_uri`, compared with the
//! ABNF of RFC 3986 (`iku_fuzz::uri`).
//!
//! Input: `[kind, c0, c1, bytes...]`. `kind % 4` is a scheme, an authority,
//! a path with query, or two authorities separated by the first space, with
//! the scheme before the second space. `c0` and `c1` cut the bytes into the
//! three chunks of a segmented value.
//!
//! Checked: the same bytes are accepted as the grammar accepts, contiguous or
//! segmented, with the same error; an accepted value holds only the grammar's
//! characters; the scheme is written in lowercase (§3.1), the authority with
//! its host in lowercase and its port in the shortest form (§6.2), the path
//! with query as it is; what is written reads back as an equal value; the
//! host, its address, the port, the path and the query match an independent
//! split; and authorities are equal under a scheme as §6.2 normalizes them.
//! Both storage layouts must give the same cursor and owned bytes. Unchanged
//! encodings contained in one input chunk must share that range.
#![no_main]

use bytes::{Buf, BufMut, Bytes};
use iku_fuzz::{segmented, uri};
use iku_uri::{Authority, AuthorityError, Host, PathAndQuery, Scheme, SchemeError};
use libfuzzer_sys::fuzz_target;
use nitori_bytes::AsBuf;

fn check_encoding(mut cursor: impl Buf, len: usize, owned: &Bytes, expected: &[u8]) {
    assert_eq!(len, expected.len());
    assert_eq!(cursor.remaining(), len);
    let mut written = Vec::new();
    written.put(&mut cursor);
    assert_eq!(cursor.remaining(), 0);
    assert!(cursor.chunk().is_empty());
    assert_eq!(written, expected);
    assert_eq!(owned.as_ref(), written);
}

fn check_shared(value: &impl AsBuf, owned: &Bytes) {
    let input = value.as_buf();
    let first = input.chunk();
    if !owned.is_empty() && first.len() >= owned.len() {
        assert_eq!(owned.as_ptr(), first.as_ptr());
    }
}

fn check_scheme(bytes: &[u8], c0: u8, c1: u8) {
    let ours = Scheme::new(Bytes::copy_from_slice(bytes));
    let chunked = Scheme::new(segmented(bytes, c0, c1));
    assert_eq!(ours.as_ref().err(), chunked.as_ref().err());
    assert_eq!(ours.is_ok(), uri::is_scheme(bytes), "{ours:?}");
    match ours {
        Ok(scheme) => {
            let chunked = chunked.unwrap();
            assert_eq!(scheme, chunked);
            let lowercase = bytes.to_ascii_lowercase();
            let written = scheme.to_bytes();
            let chunks = chunked.to_bytes();
            check_encoding(scheme.encoded(), scheme.encoded_len(), &written, &lowercase);
            check_encoding(
                chunked.encoded(),
                chunked.encoded_len(),
                &chunks,
                &lowercase,
            );
            if bytes == lowercase {
                check_shared(&scheme, &written);
                check_shared(&chunked, &chunks);
            }
            assert_eq!(scheme.to_string().as_bytes(), lowercase);
            assert_eq!(Scheme::new(written).unwrap(), scheme);
            assert_eq!(scheme.default_port(), uri::default_port(bytes));
        }
        Err(SchemeError::Empty) => assert!(bytes.is_empty()),
        Err(SchemeError::InvalidCharacter { source }) => {
            let index = source.index();
            assert_eq!(bytes[index], source.byte());
            assert!(index == 0 || uri::is_scheme(&bytes[..index]));
            assert!(!uri::is_scheme(&bytes[..=index]));
        }
    }
}

fn check_authority(bytes: &[u8], c0: u8, c1: u8) -> Option<Authority> {
    let ours = Authority::new(bytes);
    let chunked = Authority::from_data(segmented(bytes, c0, c1));
    assert_eq!(ours.as_ref().err(), chunked.as_ref().err());
    let reference = uri::authority(bytes);
    assert_eq!(ours.is_ok(), reference.is_some(), "{ours:?} {reference:?}");
    let (Ok(authority), Some(reference)) = (&ours, reference) else {
        match ours {
            Err(AuthorityError::Userinfo { source }) => {
                assert_eq!(bytes.iter().position(|&b| b == b'@'), Some(source.index()));
            }
            Err(AuthorityError::HostNotUtf8 { source }) => {
                // The encoding of the first invalid character starts there.
                assert!(!bytes.contains(&b'@'));
                let (before, after) = bytes.split_at(source.index());
                assert!(std::str::from_utf8(&uri::decoded(before)).is_ok());
                let encoded = after
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .take_while(|c| c[0] == b'%' && c[1..].iter().all(u8::is_ascii_hexdigit))
                    .count();
                let decoded = uri::decoded(&after[..encoded * 3]);
                let error = std::str::from_utf8(&decoded).unwrap_err();
                assert_eq!(error.valid_up_to(), 0);
            }
            _ => assert!(!bytes.contains(&b'@')),
        }
        return None;
    };
    let chunked = chunked.unwrap();
    assert_eq!(*authority, chunked);
    assert_eq!(authority.port(), reference.port);
    assert_eq!(authority.host_bytes(), reference.text);
    let host = match authority.host() {
        Host::RegName(name) => uri::Host::RegName(name.to_vec()),
        Host::Ipv4(address) => uri::Host::Ipv4(address.octets()),
        Host::Ipv6(address) => uri::Host::Ipv6(address.segments()),
        Host::IpFuture(inner) => {
            let mut text = vec![b'['];
            text.extend_from_slice(inner);
            text.push(b']');
            uri::Host::IpFuture(text)
        }
    };
    assert_eq!(host, reference.host);

    let expected = reference.written();
    let written = authority.to_bytes();
    let chunks = chunked.to_bytes();
    check_encoding(
        authority.encoded(),
        authority.encoded_len(),
        &written,
        &expected,
    );
    check_encoding(chunked.encoded(), chunked.encoded_len(), &chunks, &expected);
    if bytes == expected || bytes.strip_suffix(b":") == Some(expected.as_slice()) {
        check_shared(authority, &written);
        check_shared(&chunked, &chunks);
    }
    assert_eq!(authority.to_string().as_bytes(), expected);
    assert_eq!(Authority::new(&expected).as_ref(), Ok(authority));
    ours.ok()
}

fn check_path(bytes: &[u8], c0: u8, c1: u8) {
    let ours = PathAndQuery::new(Bytes::copy_from_slice(bytes));
    let chunked = PathAndQuery::new(segmented(bytes, c0, c1));
    assert_eq!(ours.as_ref().err(), chunked.as_ref().err());
    assert_eq!(ours.is_ok(), uri::is_path_and_query(bytes), "{ours:?}");
    let Ok(path) = ours else {
        return;
    };
    let chunked = chunked.unwrap();
    assert_eq!(path, chunked);
    assert_eq!(path.is_empty(), bytes.is_empty());
    let mut parts = bytes.splitn(2, |&b| b == b'?');
    assert_eq!(Some(path.path()), parts.next());
    assert_eq!(path.query(), parts.next());
    let written = path.to_bytes();
    let chunks = chunked.to_bytes();
    check_encoding(path.encoded(), path.encoded_len(), &written, bytes);
    check_encoding(chunked.encoded(), chunked.encoded_len(), &chunks, bytes);
    check_shared(&path, &written);
    check_shared(&chunked, &chunks);
    assert_eq!(PathAndQuery::new(written).unwrap(), path);
}

fuzz_target!(|data: &[u8]| {
    let [kind, c0, c1, bytes @ ..] = data else {
        return;
    };
    match kind % 4 {
        0 => check_scheme(bytes, *c0, *c1),
        1 => {
            check_authority(bytes, *c0, *c1);
        }
        2 => check_path(bytes, *c0, *c1),
        _ => {
            let mut parts = bytes.splitn(3, |&b| b == b' ');
            let (Some(first), Some(second), Some(third)) =
                (parts.next(), parts.next(), parts.next())
            else {
                return;
            };
            let Ok(scheme) = Scheme::new(Bytes::copy_from_slice(second)) else {
                return;
            };
            let a = check_authority(first, *c0, *c1);
            let b = check_authority(third, *c1, *c0);
            if let (Some(a), Some(b)) = (a, b) {
                let expected = uri::equivalent(
                    &uri::authority(first).unwrap(),
                    &uri::authority(third).unwrap(),
                    second,
                );
                assert_eq!(a.eq_normalized(&b, &scheme), expected);
                assert_eq!(b.eq_normalized(&a, &scheme), expected);
                assert!(a != b || expected);
            }
        }
    }
});
