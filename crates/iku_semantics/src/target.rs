//! Request targets (RFC 9110 §7.1).

mod indexed;
mod view;

pub use indexed::{IndexedAsteriskTarget, IndexedTargetUri, TargetUriIndexing};
pub use view::{
    AsteriskTargetRef, HttpTargetRef, IndexedAsteriskTargetRef, IndexedHttpTargetRef,
    IndexedTargetUriRef, TargetUriRef,
};

use bytes::{Buf, Bytes};
use core::{fmt, hash::Hash};
use iku_uri::{Authority, PathAndQuery, Scheme};
use nitori_bytes::AsBuf;
use snafu::Snafu;

/// The target of a request (RFC 9110 §7.1).
///
/// It is the parsed components of the target URI, or one of the two forms
/// that only one method uses: the host and port of a CONNECT tunnel, and the
/// `*` of OPTIONS. Reconstructing the target URI from what a message carries
/// (the origin form and `Host` of HTTP/1.1, the `:scheme`, `:authority` and
/// `:path` of HTTP/2 and HTTP/3) belongs to each HTTP version.
#[derive(Clone)]
pub enum RequestTarget<S: AsBuf = Bytes, A: AsBuf = Bytes, P: AsBuf = Bytes> {
    /// The components of a target URI.
    Uri(TargetUri<S, A, P>),
    /// The destination of a CONNECT tunnel (§9.3.6).
    Authority(Authority<A>),
    /// `*`: the server rather than a resource, for OPTIONS (§9.3.7), with
    /// the scheme and authority that its target URI is made of (§7.1).
    Asterisk(AsteriskTarget<S, A>),
}

impl<S: AsBuf, A: AsBuf, P: AsBuf> fmt::Debug for RequestTarget<S, A, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Uri(uri) => f.debug_tuple("Uri").field(uri).finish(),
            Self::Authority(authority) => f.debug_tuple("Authority").field(authority).finish(),
            Self::Asterisk(target) => f.debug_tuple("Asterisk").field(target).finish(),
        }
    }
}

impl<S: AsBuf, A: AsBuf, P: AsBuf> PartialEq for RequestTarget<S, A, P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Uri(lhs), Self::Uri(rhs)) => lhs == rhs,
            (Self::Authority(lhs), Self::Authority(rhs)) => lhs == rhs,
            (Self::Asterisk(lhs), Self::Asterisk(rhs)) => lhs == rhs,
            _ => false,
        }
    }
}

impl<S: AsBuf, A: AsBuf, P: AsBuf> Eq for RequestTarget<S, A, P> {}

impl<S: AsBuf, A: AsBuf, P: AsBuf> Hash for RequestTarget<S, A, P> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        core::mem::discriminant(self).hash(state);
        match self {
            Self::Uri(uri) => uri.hash(state),
            Self::Authority(authority) => authority.hash(state),
            Self::Asterisk(target) => target.hash(state),
        }
    }
}

/// The components of a target URI that HTTP uses: scheme, authority, path
/// and query (RFC 9110 §7.1).
///
/// An `http` or `https` URI has an authority (§4.2.1, §4.2.2). Its path can be
/// left out, which means `/` (§4.2.3), but here it is written `/`, as `:path`
/// requires ([RFC 9113] §8.3.1, [RFC 9114] §4.3.1). A URI of another scheme can
/// lack an authority, and its path can be empty; without an authority, the path
/// cannot begin with `//` ([RFC 3986] §3, §3.3).
///
/// [RFC 3986]: https://www.rfc-editor.org/rfc/rfc3986.html
/// [RFC 9113]: https://www.rfc-editor.org/rfc/rfc9113.html
/// [RFC 9114]: https://www.rfc-editor.org/rfc/rfc9114.html
#[derive(Clone)]
pub struct TargetUri<S: AsBuf = Bytes, A: AsBuf = Bytes, P: AsBuf = Bytes> {
    scheme: Scheme<S>,
    authority: Option<Authority<A>>,
    path_and_query: PathAndQuery<P>,
}

request_component_traits!(TargetUri<S, A, P> { scheme, authority, path_and_query });

impl<S: AsBuf, A: AsBuf, P: AsBuf> TargetUri<S, A, P> {
    /// Puts the components together.
    ///
    /// # Errors
    ///
    /// [`TargetUriError`] if the scheme is `http` or `https` and there is no
    /// authority or the path is empty, or if there is no authority and the
    /// path starts with `//`.
    pub fn new(
        scheme: Scheme<S>,
        authority: Option<Authority<A>>,
        path_and_query: PathAndQuery<P>,
    ) -> Result<Self, TargetUriError> {
        check_target_uri(&scheme, authority.as_ref(), &path_and_query)?;
        Ok(Self {
            scheme,
            authority,
            path_and_query,
        })
    }

    /// The scheme.
    pub fn scheme(&self) -> &Scheme<S> {
        &self.scheme
    }

    /// The authority, if there is one.
    pub fn authority(&self) -> Option<&Authority<A>> {
        self.authority.as_ref()
    }

    /// The path and the query. They are empty only if the scheme is neither
    /// `http` nor `https`.
    pub fn path_and_query(&self) -> &PathAndQuery<P> {
        &self.path_and_query
    }

    /// The components, taken apart.
    pub fn into_parts(self) -> (Scheme<S>, Option<Authority<A>>, PathAndQuery<P>) {
        (self.scheme, self.authority, self.path_and_query)
    }
}

/// The target of an OPTIONS request in the asterisk form (`*`): the scheme
/// and the authority of the server it asks about (RFC 9110 §7.1, §9.3.7).
///
/// The target URI of such a request is the scheme and authority alone, with
/// no path (§7.1). HTTP/2 and HTTP/3 carry them in `:scheme` and
/// `:authority` ([RFC 9113] §8.3.1, [RFC 9114] §4.3.1); HTTP/1.1 takes the
/// scheme from the connection and the authority from `Host`. As in a
/// [`TargetUri`], an `http` or `https` scheme has an authority.
///
/// [RFC 9113]: https://www.rfc-editor.org/rfc/rfc9113.html
/// [RFC 9114]: https://www.rfc-editor.org/rfc/rfc9114.html
#[derive(Clone)]
pub struct AsteriskTarget<S: AsBuf = Bytes, A: AsBuf = Bytes> {
    scheme: Scheme<S>,
    authority: Option<Authority<A>>,
}

request_component_traits!(AsteriskTarget<S, A> { scheme, authority });

impl<S: AsBuf, A: AsBuf> AsteriskTarget<S, A> {
    /// Puts the scheme and the authority together.
    ///
    /// # Errors
    ///
    /// [`MissingAuthorityError`] if the scheme is `http` or `https` and there
    /// is no authority.
    pub fn new(
        scheme: Scheme<S>,
        authority: Option<Authority<A>>,
    ) -> Result<Self, MissingAuthorityError> {
        check_authority(&scheme, authority.as_ref())?;
        Ok(Self { scheme, authority })
    }

    /// The scheme.
    pub fn scheme(&self) -> &Scheme<S> {
        &self.scheme
    }

    /// The authority, if there is one.
    pub fn authority(&self) -> Option<&Authority<A>> {
        self.authority.as_ref()
    }

    /// The scheme and the authority, taken apart.
    pub fn into_parts(self) -> (Scheme<S>, Option<Authority<A>>) {
        (self.scheme, self.authority)
    }
}

/// The components do not make a target URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
pub enum TargetUriError {
    /// The scheme is `http` or `https`, and there is no authority.
    #[snafu(transparent)]
    MissingAuthority {
        /// The rule.
        source: MissingAuthorityError,
    },
    /// The scheme is `http` or `https`, and the path is empty.
    #[snafu(transparent)]
    EmptyPath {
        /// The rule.
        source: EmptyPathError,
    },
    /// There is no authority, and the path starts with `//`.
    #[snafu(transparent)]
    DoubleSlashPath {
        /// The rule.
        source: DoubleSlashPathError,
    },
}

/// An `http` or `https` URI has no authority (RFC 9110 §4.2.1, §4.2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("an http or https target URI has no authority"))]
pub struct MissingAuthorityError;

/// The path of an `http` or `https` target URI is empty. HTTP/2 and HTTP/3
/// forbid that in `:path` ([RFC 9113] §8.3.1, [RFC 9114] §4.3.1): a URI
/// without a path is sent with `/`, which means the same (RFC 9110 §4.2.3), or
/// with `*` in an OPTIONS request (§7.1).
///
/// [RFC 9113]: https://www.rfc-editor.org/rfc/rfc9113.html
/// [RFC 9114]: https://www.rfc-editor.org/rfc/rfc9114.html
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("an http or https target URI has an empty path"))]
pub struct EmptyPathError;

/// A target URI without an authority has a path starting with `//`
/// ([RFC 3986] §3, §3.3).
///
/// Without an authority, a leading `//` would be parsed as an authority
/// delimiter if the URI were written out.
///
/// [RFC 3986]: https://www.rfc-editor.org/rfc/rfc3986.html
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(display("a target URI without an authority has a path starting with //"))]
pub struct DoubleSlashPathError;

fn check_target_uri<S: AsBuf, A: AsBuf, P: AsBuf>(
    scheme: &Scheme<S>,
    authority: Option<&Authority<A>>,
    path_and_query: &PathAndQuery<P>,
) -> Result<(), TargetUriError> {
    check_authority(scheme, authority)?;
    check_path(scheme, path_and_query)?;
    check_path_without_authority(authority, path_and_query)?;
    Ok(())
}

fn check_authority<S: AsBuf, A: AsBuf>(
    scheme: &Scheme<S>,
    authority: Option<&Authority<A>>,
) -> Result<(), MissingAuthorityError> {
    if authority.is_none() && scheme.is_http_or_https() {
        return MissingAuthoritySnafu.fail();
    }
    Ok(())
}

fn check_path<S: AsBuf, P: AsBuf>(
    scheme: &Scheme<S>,
    path_and_query: &PathAndQuery<P>,
) -> Result<(), EmptyPathError> {
    if path_and_query.is_empty() && scheme.is_http_or_https() {
        return EmptyPathSnafu.fail();
    }
    Ok(())
}

fn check_path_without_authority<A: AsBuf, P: AsBuf>(
    authority: Option<&Authority<A>>,
    path_and_query: &PathAndQuery<P>,
) -> Result<(), DoubleSlashPathError> {
    if authority.is_some() {
        return Ok(());
    }
    let mut bytes = path_and_query.as_buf();
    if bytes.remaining() >= 2 && bytes.get_u8() == b'/' && bytes.get_u8() == b'/' {
        return DoubleSlashPathSnafu.fail();
    }
    Ok(())
}

#[cfg(test)]
mod tests;
