use super::*;
use bytes::Bytes;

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
        TargetUri::new(Scheme::HTTP, None, PathAndQuery::ROOT),
        Err(MissingAuthorityError)
    );
    assert_eq!(
        TargetUri::new(Scheme::HTTPS, None, PathAndQuery::ROOT),
        Err(MissingAuthorityError)
    );
    // The scheme is lowercased on construction, so HTTP spelled in capitals is the same.
    let upper = Scheme::from_static("HTTP").unwrap();
    assert_eq!(
        TargetUri::new(upper, None, PathAndQuery::ROOT),
        Err(MissingAuthorityError)
    );
}

#[test]
fn target_uri_allows_another_scheme_without_an_authority() {
    let scheme = Scheme::from_static("urn").unwrap();
    let uri = TargetUri::new(scheme.clone(), None, path("/x")).unwrap();
    assert_eq!(uri.scheme(), &scheme);
    assert_eq!(uri.authority(), None);
}

#[test]
fn target_uri_allows_another_scheme_with_an_authority() {
    let scheme = Scheme::from_static("ftp").unwrap();
    assert!(TargetUri::new(scheme, Some(authority("h:21")), PathAndQuery::ROOT).is_ok());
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
        RequestTarget::Authority(authority("h:1")),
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
        AsteriskTarget::new(Scheme::HTTP, None),
        Err(MissingAuthorityError)
    );
    assert_eq!(
        AsteriskTarget::new(Scheme::HTTPS, None),
        Err(MissingAuthorityError)
    );
}

#[test]
fn uri_view_borrows_each_component_from_the_source() {
    use core::ptr;
    let uri = TargetUri::new(Scheme::HTTPS, Some(authority("h")), path("/a?b")).unwrap();
    let view = TargetUriRef::from(&uri);
    assert!(ptr::eq(view.scheme, uri.scheme()));
    assert!(ptr::eq(view.authority.unwrap(), uri.authority().unwrap()));
    assert!(ptr::eq(view.path_and_query, uri.path_and_query()));
    let no_authority =
        TargetUri::new(Scheme::from_static("other").unwrap(), None, path("/a")).unwrap();
    assert!(TargetUriRef::from(&no_authority).authority.is_none());
}

#[test]
fn http_views_preserve_asterisk_and_authority_forms() {
    use nitori_hetero::sum::get;
    let asterisk =
        RequestTarget::Asterisk(AsteriskTarget::new(Scheme::HTTPS, Some(authority("h"))).unwrap());
    let view = HttpTargetRef::from(&asterisk);
    let target = get::<AsteriskTargetRef<'_>, _, _>(&view).unwrap();
    assert_eq!(target.scheme, &Scheme::HTTPS);
    assert_eq!(target.authority, Some(&authority("h")));
    let connect = RequestTarget::Authority(authority("h:443"));
    let view = HttpTargetRef::from(&connect);
    assert_eq!(
        get::<&Authority, _, _>(&view).copied(),
        Some(&authority("h:443"))
    );
}

#[test]
fn indexed_uri_view_borrows_each_policy_and_projects_the_original_values() {
    use crate::field::{FieldIndexing, WithIndexing};
    use crate::head::IntoPlain;
    use core::ptr;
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
    use crate::field::{FieldIndexing, WithIndexing};
    use crate::head::IntoPlain;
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
    let asterisk = IndexedAsteriskTargetRef {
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
    use crate::field::{FieldIndexing, WithIndexing};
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
            IndexedTargetUri::new(scheme.clone(), None, root),
            Err(MissingAuthorityError)
        );
        assert_eq!(
            IndexedAsteriskTarget::new(scheme, None, FieldIndexing::Allow),
            Err(MissingAuthorityError)
        );
    }
}

#[test]
fn indexed_target_policy_changes_preserve_the_checked_uri() {
    use crate::field::FieldIndexing::{Allow, Never, NoInsert};
    use crate::head::{IntoOwnedIndexing, IntoPlain};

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
    use crate::field::{FieldIndexing, WithIndexing};
    use crate::head::{IntoOwnedIndexing, IntoPlain};

    let scheme = WithIndexing {
        value: Scheme::from_static("other").unwrap(),
        indexing: FieldIndexing::NoInsert,
    };
    let path = WithIndexing {
        value: path("/p?q"),
        indexing: FieldIndexing::Never,
    };
    let mut uri = IndexedTargetUri::new(scheme.clone(), None, path).unwrap();
    assert!(uri.indexing_mut().into_owned().authority.is_none());
    assert!(IndexedTargetUriRef::from(&uri).authority.is_none());
    assert!(uri.into_plain().authority().is_none());

    let target = IndexedAsteriskTarget::new(scheme, None, FieldIndexing::Never).unwrap();
    let view = IndexedAsteriskTargetRef::from(&target);
    assert!(view.authority.is_none());
    assert_eq!(view.scheme.indexing, FieldIndexing::NoInsert);
    assert_eq!(*view.path_indexing, FieldIndexing::Never);
    let plain = AsteriskTarget::new(Scheme::from_static("other").unwrap(), None).unwrap();
    assert_eq!(view.into_plain(), AsteriskTargetRef::from(&plain));
    assert_eq!(target.into_plain(), plain);
    let fresh = IndexedAsteriskTarget::from(plain);
    let fresh = IndexedAsteriskTargetRef::from(&fresh);
    assert_eq!(*fresh.path_indexing, FieldIndexing::Allow);
    assert_eq!(fresh.scheme.indexing, FieldIndexing::Allow);
}
