use super::*;
use crate::field::{FieldIndexing, WithIndexing};
use crate::head::{IntoOwnedIndexing, IntoPlain};
use bytes::{Buf, Bytes, buf::Chain};
use core::ptr;

const MISSING_AUTHORITY: TargetUriError = TargetUriError::MissingAuthority {
    source: MissingAuthorityError,
};
const EMPTY_PATH: TargetUriError = TargetUriError::EmptyPath {
    source: EmptyPathError,
};
const DOUBLE_SLASH_PATH: TargetUriError = TargetUriError::DoubleSlashPath {
    source: DoubleSlashPathError,
};

fn authority(text: &str) -> Authority {
    Authority::new(text.as_bytes()).unwrap()
}

fn path(text: &'static str) -> PathAndQuery {
    PathAndQuery::new(Bytes::from_static(text.as_bytes())).unwrap()
}

#[test]
fn target_uri_accepts_http_with_an_authority() {
    let uri = TargetUri::new(Scheme::HTTP, Some(authority("example.com")), path("/a?b")).unwrap();
    assert_eq!(uri.scheme(), &Scheme::HTTP);
    assert_eq!(uri.authority(), Some(&authority("example.com")));
    assert_eq!(uri.path_and_query(), &path("/a?b"));
}

#[test]
fn target_uri_rejects_http_and_https_without_an_authority() {
    // RFC 9110 §4.2.1, §4.2.2.
    assert_eq!(
        TargetUri::new(Scheme::HTTP, None::<Authority>, PathAndQuery::ROOT),
        Err(MISSING_AUTHORITY)
    );
    assert_eq!(
        TargetUri::new(Scheme::HTTPS, None::<Authority>, PathAndQuery::ROOT),
        Err(MISSING_AUTHORITY)
    );
    // Scheme comparisons ignore ASCII case, including for the authority requirement.
    let upper = Scheme::from_static("HTTP").unwrap();
    assert_eq!(
        TargetUri::new(upper, None::<Authority>, PathAndQuery::ROOT),
        Err(MISSING_AUTHORITY)
    );
}

#[test]
fn target_uri_allows_another_scheme_without_an_authority() {
    let scheme = Scheme::from_static("urn").unwrap();
    let uri = TargetUri::new(scheme.clone(), None::<Authority>, path("/x")).unwrap();
    assert_eq!(uri.scheme(), &scheme);
    assert_eq!(uri.authority(), None);
}

#[test]
fn target_uri_allows_another_scheme_with_an_authority() {
    let scheme = Scheme::from_static("ftp").unwrap();
    assert!(TargetUri::new(scheme, Some(authority("h:21")), PathAndQuery::ROOT).is_ok());
}

#[test]
fn only_http_and_https_targets_need_a_path() {
    // RFC 9110 §4.2.3, RFC 9114 §4.3.1.
    for (scheme, expected) in [
        ("http", Err(EMPTY_PATH)),
        ("HTTPS", Err(EMPTY_PATH)),
        ("coap", Ok(())),
    ] {
        let scheme = Scheme::from_static(scheme).unwrap();
        for empty in [PathAndQuery::EMPTY, path("")] {
            let plain = TargetUri::new(scheme.clone(), Some(authority("h")), empty.clone());
            let indexed = IndexedTargetUri::new(
                WithIndexing {
                    value: scheme.clone(),
                    indexing: FieldIndexing::Never,
                },
                Some(WithIndexing {
                    value: authority("h"),
                    indexing: FieldIndexing::Allow,
                }),
                WithIndexing {
                    value: empty,
                    indexing: FieldIndexing::Allow,
                },
            );
            assert_eq!(plain.map(drop), expected);
            assert_eq!(indexed.map(drop), expected);
        }
    }
    // Without an authority either, that is what is reported.
    assert_eq!(
        TargetUri::new(Scheme::HTTP, None::<Authority>, PathAndQuery::EMPTY),
        Err(MISSING_AUTHORITY)
    );
}

#[test]
fn target_uri_errors_display_as_their_rule() {
    assert_eq!(
        alloc::format!("{MISSING_AUTHORITY}"),
        alloc::format!("{MissingAuthorityError}")
    );
    assert_eq!(
        alloc::format!("{EMPTY_PATH}"),
        "an http or https target URI has an empty path"
    );
    assert_eq!(
        alloc::format!("{DOUBLE_SLASH_PATH}"),
        alloc::format!("{DoubleSlashPathError}")
    );
    assert_eq!(
        alloc::format!("{DoubleSlashPathError}"),
        "a target URI without an authority has a path starting with //"
    );
}

#[test]
fn target_uri_into_parts_gives_the_components_back() {
    let uri = TargetUri::new(Scheme::HTTPS, Some(authority("a.example")), path("/p?q")).unwrap();
    let (scheme, auth, pq) = uri.into_parts();
    assert_eq!(scheme, Scheme::HTTPS);
    assert_eq!(auth, Some(authority("a.example")));
    assert_eq!(pq, path("/p?q"));
}

#[test]
fn request_target_variants_compare() {
    let uri = TargetUri::new(Scheme::HTTP, Some(authority("h")), PathAndQuery::ROOT).unwrap();
    let asterisk =
        RequestTarget::Asterisk(AsteriskTarget::new(Scheme::HTTP, Some(authority("h"))).unwrap());
    assert_eq!(asterisk, asterisk.clone());
    assert_ne!(asterisk, RequestTarget::Uri(uri));
    assert_eq!(
        RequestTarget::<Bytes, _, Bytes>::Authority(authority("h:1")),
        RequestTarget::Authority(authority("H:1"))
    );
}

#[test]
fn missing_authority_error_displays() {
    assert_eq!(
        alloc::format!("{MissingAuthorityError}"),
        "an http or https target URI has no authority"
    );
}

#[test]
fn asterisk_target_holds_the_scheme_and_the_authority() {
    let target = AsteriskTarget::new(Scheme::HTTPS, Some(authority("example.com:8443"))).unwrap();
    assert_eq!(target.scheme(), &Scheme::HTTPS);
    assert_eq!(target.authority(), Some(&authority("example.com:8443")));
    assert_eq!(
        target.into_parts(),
        (Scheme::HTTPS, Some(authority("example.com:8443")))
    );
}

#[test]
fn asterisk_target_rejects_http_and_https_without_an_authority() {
    assert_eq!(
        AsteriskTarget::new(Scheme::HTTP, None::<Authority>),
        Err(MissingAuthorityError)
    );
    assert_eq!(
        AsteriskTarget::new(Scheme::HTTPS, None::<Authority>),
        Err(MissingAuthorityError)
    );
}

#[test]
fn uri_view_borrows_each_component_from_the_source() {
    let uri = TargetUri::new(Scheme::HTTPS, Some(authority("h")), path("/a?b")).unwrap();
    let view = TargetUriRef::from(&uri);
    assert!(ptr::eq(view.scheme, uri.scheme()));
    assert!(ptr::eq(view.authority.unwrap(), uri.authority().unwrap()));
    assert!(ptr::eq(view.path_and_query, uri.path_and_query()));
    let no_authority = TargetUri::new(
        Scheme::from_static("other").unwrap(),
        None::<Authority>,
        path("/a"),
    )
    .unwrap();
    assert!(TargetUriRef::from(&no_authority).authority.is_none());
}

#[test]
fn http_views_preserve_asterisk_and_authority_forms() {
    use nitori_hetero::sum::get;
    let asterisk: RequestTarget =
        RequestTarget::Asterisk(AsteriskTarget::new(Scheme::HTTPS, Some(authority("h"))).unwrap());
    let view = HttpTargetRef::from(&asterisk);
    let target = get::<AsteriskTargetRef<'_>, _, _>(&view).unwrap();
    assert_eq!(target.scheme, &Scheme::HTTPS);
    assert_eq!(target.authority, Some(&authority("h")));
    let connect: RequestTarget = RequestTarget::Authority(authority("h:443"));
    let view = HttpTargetRef::from(&connect);
    assert_eq!(
        get::<&Authority, _, _>(&view).copied(),
        Some(&authority("h:443"))
    );
}

#[test]
fn indexed_uri_view_borrows_each_policy_and_projects_the_original_values() {
    use nitori_hetero::sum::{get, inject};

    let scheme = WithIndexing {
        value: Scheme::HTTPS,
        indexing: FieldIndexing::Allow,
    };
    let host = WithIndexing {
        value: authority("h"),
        indexing: FieldIndexing::NoInsert,
    };
    let path = WithIndexing {
        value: path("/a?b"),
        indexing: FieldIndexing::Never,
    };
    let view = IndexedTargetUriRef {
        scheme: &scheme,
        authority: Some(&host),
        path_and_query: &path,
    };
    assert_eq!(view.scheme.indexing, FieldIndexing::Allow);
    assert_eq!(view.authority.unwrap().indexing, FieldIndexing::NoInsert);
    assert_eq!(view.path_and_query.indexing, FieldIndexing::Never);
    let indexed: IndexedHttpTargetRef<'_> = inject(view);
    let plain: HttpTargetRef<'_> = indexed.into_plain();
    let projected = get::<TargetUriRef<'_>, _, _>(&plain).unwrap();
    assert!(ptr::eq(projected.scheme, &scheme.value));
    assert!(ptr::eq(projected.authority.unwrap(), &host.value));
    assert!(ptr::eq(projected.path_and_query, &path.value));
}

#[test]
fn indexed_fixed_targets_only_borrow_their_own_components() {
    use nitori_hetero::sum::{get, inject};

    let host = WithIndexing {
        value: authority("h:443"),
        indexing: FieldIndexing::Never,
    };
    let connect: IndexedHttpTargetRef<'_> = inject(&host);
    let plain: HttpTargetRef<'_> = connect.into_plain();
    assert!(core::ptr::eq(
        *get::<&Authority, _, _>(&plain).unwrap(),
        &host.value
    ));

    let scheme = WithIndexing {
        value: Scheme::from_static("other").unwrap(),
        indexing: FieldIndexing::Allow,
    };
    let path_indexing = FieldIndexing::NoInsert;
    let asterisk: IndexedAsteriskTargetRef<'_> = IndexedAsteriskTargetRef {
        scheme: &scheme,
        authority: None,
        path_indexing: &path_indexing,
    };
    assert!(core::ptr::eq(asterisk.path_indexing, &path_indexing));
    let plain = asterisk.into_plain();
    assert!(core::ptr::eq(plain.scheme, &scheme.value));
    assert_eq!(plain.authority, None);
}

#[test]
fn indexed_targets_check_the_scheme_even_when_it_is_never_indexed() {
    for scheme in [Scheme::HTTP, Scheme::HTTPS] {
        let scheme = WithIndexing {
            value: scheme,
            indexing: FieldIndexing::Never,
        };
        let root = WithIndexing {
            value: PathAndQuery::ROOT,
            indexing: FieldIndexing::Allow,
        };
        assert_eq!(
            IndexedTargetUri::new(scheme.clone(), None::<WithIndexing<Authority>>, root),
            Err(MISSING_AUTHORITY)
        );
        assert_eq!(
            IndexedAsteriskTarget::new(
                scheme,
                None::<WithIndexing<Authority>>,
                FieldIndexing::Allow,
            ),
            Err(MissingAuthorityError)
        );
    }
}

#[test]
fn indexed_target_policy_changes_preserve_the_checked_uri() {
    use crate::field::FieldIndexing::{Allow, Never, NoInsert};

    let plain = TargetUri::new(Scheme::HTTPS, Some(authority("h")), path("/p?q")).unwrap();
    let mut uri = IndexedTargetUri::from(plain.clone());
    let initial = uri.indexing_mut().into_owned();
    assert_eq!(initial.scheme, Allow);
    assert_eq!(initial.authority, Some(Allow));
    assert_eq!(initial.path_and_query, Allow);

    let policies = uri.indexing_mut();
    *policies.authority.unwrap() = NoInsert;
    *policies.path_and_query = Never;
    let view = IndexedTargetUriRef::from(&uri);
    assert_eq!(view.scheme.indexing, Allow);
    assert_eq!(view.authority.unwrap().indexing, NoInsert);
    assert_eq!(view.path_and_query.indexing, Never);
    assert_eq!(view.into_plain(), TargetUriRef::from(&plain));
    assert_eq!(uri.into_plain(), plain);
}

#[test]
fn absent_authority_has_no_policy_and_asterisk_keeps_its_own() {
    let scheme = WithIndexing {
        value: Scheme::from_static("other").unwrap(),
        indexing: FieldIndexing::NoInsert,
    };
    let path = WithIndexing {
        value: path("/p?q"),
        indexing: FieldIndexing::Never,
    };
    let mut uri: IndexedTargetUri = IndexedTargetUri::new(scheme.clone(), None, path).unwrap();
    assert!(uri.indexing_mut().into_owned().authority.is_none());
    assert!(IndexedTargetUriRef::from(&uri).authority.is_none());
    assert!(uri.into_plain().authority().is_none());

    let target: IndexedAsteriskTarget =
        IndexedAsteriskTarget::new(scheme, None, FieldIndexing::Never).unwrap();
    let view = IndexedAsteriskTargetRef::from(&target);
    assert!(view.authority.is_none());
    assert_eq!(view.scheme.indexing, FieldIndexing::NoInsert);
    assert_eq!(*view.path_indexing, FieldIndexing::Never);
    let plain: AsteriskTarget =
        AsteriskTarget::new(Scheme::from_static("other").unwrap(), None).unwrap();
    assert_eq!(view.into_plain(), AsteriskTargetRef::from(&plain));
    assert_eq!(target.into_plain(), plain);
    let fresh = IndexedAsteriskTarget::from(plain);
    let fresh = IndexedAsteriskTargetRef::from(&fresh);
    assert_eq!(*fresh.path_indexing, FieldIndexing::Allow);
    assert_eq!(fresh.scheme.indexing, FieldIndexing::Allow);
}

struct Segmented<'a>(&'a [u8], &'a [u8]);

impl AsBuf for Segmented<'_> {
    type Buf<'a>
        = Chain<&'a [u8], &'a [u8]>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.0.chain(self.1)
    }
}

#[test]
fn target_uri_strips_indexing_by_reference_and_by_value_with_borrowed_storage() {
    use nitori_hetero::sum::{get, inject};

    let scheme = *b"HTTPS";
    let host = *b"ExAmPlE:0443";
    let path = *b"/a?b";
    let scheme = Scheme::new(scheme.as_slice()).unwrap();
    let authority = Authority::from_data(Segmented(&host[..2], &host[2..])).unwrap();
    let path = PathAndQuery::new(Segmented(&path[..3], &path[3..])).unwrap();
    let mut indexed =
        IndexedTargetUri::from(TargetUri::new(scheme, Some(authority), path).unwrap());
    let policies = indexed.indexing_mut();
    *policies.authority.unwrap() = FieldIndexing::NoInsert;
    *policies.path_and_query = FieldIndexing::Never;

    let view = IndexedTargetUriRef::from(&indexed);
    let target: IndexedHttpTargetRef<'_, &[u8], Segmented<'_>, Segmented<'_>> = inject(view);
    let plain: HttpTargetRef<'_, &[u8], Segmented<'_>, Segmented<'_>> = target.into_plain();
    let projected = get::<TargetUriRef<'_, _, _, _>, _, _>(&plain).unwrap();
    assert!(ptr::eq(projected.scheme, &view.scheme.value));
    assert!(ptr::eq(
        projected.authority.unwrap(),
        &view.authority.unwrap().value,
    ));
    assert!(ptr::eq(
        projected.path_and_query,
        &view.path_and_query.value
    ));

    let plain = indexed.into_plain();
    let equivalent = TargetUri::new(
        Scheme::new(&b"https"[..]).unwrap(),
        Some(Authority::from_data(Segmented(b"example", b":443")).unwrap()),
        PathAndQuery::new(Segmented(b"/a", b"?b")).unwrap(),
    )
    .unwrap();
    assert_eq!(plain, equivalent);
}

#[test]
fn asterisk_target_strips_indexing_with_non_static_storage() {
    let scheme = *b"HTTPS";
    let host = *b"example:443";
    let target = AsteriskTarget::new(
        Scheme::new(Segmented(&scheme[..1], &scheme[1..])).unwrap(),
        Some(Authority::from_data(host.as_slice()).unwrap()),
    )
    .unwrap();
    let indexed = IndexedAsteriskTarget::from(target);
    let view = IndexedAsteriskTargetRef::from(&indexed);
    let plain = view.into_plain();
    assert!(ptr::eq(plain.scheme, &view.scheme.value));
    assert!(ptr::eq(
        plain.authority.unwrap(),
        &view.authority.unwrap().value,
    ));
    let (scheme, authority) = indexed.into_plain().into_parts();
    assert_eq!(scheme, Scheme::HTTPS);
    assert_eq!(authority.unwrap().as_buf(), host.as_slice());
}

#[test]
fn segmented_http_scheme_requires_an_authority() {
    let scheme = *b"HtTp";
    let scheme = || Scheme::new(Segmented(&scheme[..2], &scheme[2..])).unwrap();
    assert_eq!(
        TargetUri::new(scheme(), None::<Authority<&[u8]>>, PathAndQuery::ROOT),
        Err(MISSING_AUTHORITY)
    );
    assert_eq!(
        IndexedAsteriskTarget::new(
            WithIndexing {
                value: scheme(),
                indexing: FieldIndexing::Never,
            },
            None::<WithIndexing<Authority<&[u8]>>>,
            FieldIndexing::Allow,
        ),
        Err(MissingAuthorityError)
    );
}

#[test]
fn target_uri_without_authority_rejects_a_double_slash_path() {
    // RFC 3986 §3, §3.3.
    let scheme = Scheme::from_static("foo").unwrap();
    for rejected in ["//", "//evil.com/secret?k=1", "//?q=1"] {
        let pq = path(rejected);
        assert_eq!(
            TargetUri::new(scheme.clone(), None::<Authority>, pq.clone()),
            Err(DOUBLE_SLASH_PATH)
        );
        assert_eq!(
            IndexedTargetUri::new(
                WithIndexing {
                    value: scheme.clone(),
                    indexing: FieldIndexing::Allow,
                },
                None::<WithIndexing<Authority>>,
                WithIndexing {
                    value: pq,
                    indexing: FieldIndexing::Never,
                },
            ),
            Err(DOUBLE_SLASH_PATH)
        );
    }

    for allowed in ["", "/", "/a", "/a//b", "/?//"] {
        let pq = path(allowed);
        assert!(TargetUri::new(scheme.clone(), None::<Authority>, pq.clone()).is_ok());
        assert!(
            IndexedTargetUri::new(
                WithIndexing {
                    value: scheme.clone(),
                    indexing: FieldIndexing::Allow,
                },
                None::<WithIndexing<Authority>>,
                WithIndexing {
                    value: pq,
                    indexing: FieldIndexing::Allow,
                },
            )
            .is_ok()
        );
    }
}

#[test]
fn segmented_double_slash_path_without_authority_is_rejected_across_chunks() {
    let scheme = Scheme::from_static("foo").unwrap();
    for (first, second) in [(b"/".as_slice(), b"/evil".as_slice()), (b"", b"//evil")] {
        let plain_path = PathAndQuery::new(Segmented(first, second)).unwrap();
        assert_eq!(
            TargetUri::new(scheme.clone(), None::<Authority<&[u8]>>, plain_path),
            Err(DOUBLE_SLASH_PATH)
        );
        let indexed_path = PathAndQuery::new(Segmented(first, second)).unwrap();
        assert_eq!(
            IndexedTargetUri::new(
                WithIndexing {
                    value: scheme.clone(),
                    indexing: FieldIndexing::NoInsert,
                },
                None::<WithIndexing<Authority<&[u8]>>>,
                WithIndexing {
                    value: indexed_path,
                    indexing: FieldIndexing::Never,
                },
            ),
            Err(DOUBLE_SLASH_PATH)
        );
    }

    for (first, second) in [(b"/".as_slice(), b"a".as_slice()), (b"/", b"?//")] {
        let plain_path = PathAndQuery::new(Segmented(first, second)).unwrap();
        assert!(TargetUri::new(scheme.clone(), None::<Authority<&[u8]>>, plain_path).is_ok());
        let indexed_path = PathAndQuery::new(Segmented(first, second)).unwrap();
        assert!(
            IndexedTargetUri::new(
                WithIndexing {
                    value: scheme.clone(),
                    indexing: FieldIndexing::Allow,
                },
                None::<WithIndexing<Authority<&[u8]>>>,
                WithIndexing {
                    value: indexed_path,
                    indexing: FieldIndexing::Allow,
                },
            )
            .is_ok()
        );
    }

    let with_authority = PathAndQuery::new(Segmented(b"/", b"/a")).unwrap();
    assert!(
        TargetUri::new(
            scheme,
            Some(Authority::from_data(b"example.com".as_slice()).unwrap()),
            with_authority,
        )
        .is_ok()
    );
}

#[test]
fn double_slash_path_remains_allowed_with_authority_and_leaves_http_and_asterisk_unchanged() {
    for scheme in [
        Scheme::HTTP,
        Scheme::HTTPS,
        Scheme::from_static("foo").unwrap(),
    ] {
        let auth = authority("example.com");
        let pq = path("//a");
        assert!(TargetUri::new(scheme.clone(), Some(auth.clone()), pq.clone()).is_ok());
        assert!(
            IndexedTargetUri::new(
                WithIndexing {
                    value: scheme,
                    indexing: FieldIndexing::Allow,
                },
                Some(WithIndexing {
                    value: auth,
                    indexing: FieldIndexing::Allow,
                }),
                WithIndexing {
                    value: pq,
                    indexing: FieldIndexing::Allow,
                },
            )
            .is_ok()
        );
    }

    // Without an authority on http/https, MissingAuthority still takes precedence.
    for scheme in [Scheme::HTTP, Scheme::HTTPS] {
        assert_eq!(
            TargetUri::new(scheme.clone(), None::<Authority>, path("//a")),
            Err(MISSING_AUTHORITY)
        );
        assert_eq!(
            IndexedTargetUri::new(
                WithIndexing {
                    value: scheme,
                    indexing: FieldIndexing::Allow,
                },
                None::<WithIndexing<Authority>>,
                WithIndexing {
                    value: path("//a"),
                    indexing: FieldIndexing::Allow,
                },
            ),
            Err(MISSING_AUTHORITY)
        );
    }

    // OPTIONS * has no path component and keeps its existing authority checks.
    let other = Scheme::from_static("foo").unwrap();
    assert!(AsteriskTarget::new(other.clone(), None::<Authority>).is_ok());
    assert!(
        IndexedAsteriskTarget::new(
            WithIndexing {
                value: other,
                indexing: FieldIndexing::Allow,
            },
            None::<WithIndexing<Authority>>,
            FieldIndexing::Allow,
        )
        .is_ok()
    );
    assert_eq!(
        AsteriskTarget::new(Scheme::HTTPS, None::<Authority>),
        Err(MissingAuthorityError)
    );
}
