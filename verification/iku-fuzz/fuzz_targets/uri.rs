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
#![no_main]

use bytes::Bytes;
use iku_fuzz::{segmented, uri};
use iku_uri::{Authority, AuthorityError, Host, PathAndQuery, Scheme, SchemeError};
use libfuzzer_sys::fuzz_target;
use nitori_codec::prelude::*;
use nitori_io::KnownLen;

fn check_scheme(bytes: &[u8], c0: u8, c1: u8) {
    let ours = Scheme::new(Bytes::copy_from_slice(bytes));
    let chunked = Scheme::new(segmented(bytes, c0, c1));
    assert_eq!(ours.as_ref().err(), chunked.as_ref().err());
    assert_eq!(ours.is_ok(), uri::is_scheme(bytes), "{ours:?}");
    match ours {
        Ok(scheme) => {
            assert_eq!(scheme, chunked.unwrap());
            let lowercase = bytes.to_ascii_lowercase();
            let mut written = Vec::new();
            written.sync_encode_unpin(&scheme).unwrap();
            assert_eq!(written, lowercase);
            assert_eq!(scheme.known_len(), lowercase.len());
            assert_eq!(scheme.to_string().as_bytes(), lowercase);
            assert_eq!(Scheme::new(Bytes::from(written)).unwrap(), scheme);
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
    for written in [
        {
            let mut written = Vec::new();
            written.sync_encode_unpin(authority).unwrap();
            written
        },
        {
            let mut written = Vec::new();
            written.sync_encode_unpin(&chunked).unwrap();
            written
        },
    ] {
        assert_eq!(written, expected);
    }
    assert_eq!(authority.to_bytes(), expected);
    assert_eq!(chunked.to_bytes(), expected);
    assert_eq!(authority.known_len(), expected.len());
    assert_eq!(chunked.known_len(), expected.len());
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
    assert_eq!(path, chunked.unwrap());
    assert_eq!(path.is_empty(), bytes.is_empty());
    let mut parts = bytes.splitn(2, |&b| b == b'?');
    assert_eq!(Some(path.path()), parts.next());
    assert_eq!(path.query(), parts.next());
    let mut written = Vec::new();
    written.sync_encode_unpin(&path).unwrap();
    assert_eq!(written, bytes);
    assert_eq!(path.known_len(), bytes.len());
    assert_eq!(PathAndQuery::new(Bytes::from(written)).unwrap(), path);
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
