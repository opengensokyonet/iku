//! The status code and its indexing policy.

use super::IndexedResponseControl;
use crate::field::{FieldIndexing, WithIndexing};
use crate::status::StatusCode;
use nitori_hetero::sum::Alternative;

/// The control data of a response.
pub trait ResponseControl {
    /// The response status code.
    fn status(&self) -> StatusCode;
}

impl ResponseControl for StatusCode {
    fn status(&self) -> StatusCode {
        *self
    }
}

impl ResponseControl for WithIndexing<StatusCode> {
    fn status(&self) -> StatusCode {
        self.value
    }
}

impl IndexedResponseControl for WithIndexing<StatusCode> {
    type Indexing = FieldIndexing;
    type IndexingRef<'a> = &'a FieldIndexing;
    type IndexingMut<'a> = &'a mut FieldIndexing;

    fn indexing_ref(&self) -> Self::IndexingRef<'_> {
        &self.indexing
    }

    fn indexing_mut(&mut self) -> Self::IndexingMut<'_> {
        &mut self.indexing
    }
}

/// Constructs the response form defined by HTTP itself.
/// In a sum, `I` selects the response alternative.
pub trait Responses<I = ()>: Sized {
    /// Constructs the response for `status`. A control type with an indexing
    /// policy uses Allow.
    fn response(status: StatusCode) -> Self;
}

/// Constructs the response form defined by HTTP itself with an explicit
/// indexing policy. In a sum, `I` selects the response alternative.
pub trait IndexedResponses<I = ()>: Responses<I> {
    /// Constructs a response with the supplied status and policy.
    fn response_with_indexing_policy(status: WithIndexing<StatusCode>) -> Self;
}

impl Responses for StatusCode {
    fn response(status: StatusCode) -> Self {
        status
    }
}

impl Responses for WithIndexing<StatusCode> {
    fn response(status: StatusCode) -> Self {
        Self {
            value: status,
            indexing: FieldIndexing::Allow,
        }
    }
}

impl IndexedResponses for WithIndexing<StatusCode> {
    fn response_with_indexing_policy(status: WithIndexing<StatusCode>) -> Self {
        status
    }
}

impl<I, S: Alternative<StatusCode, I>> Responses<(StatusCode, I)> for S {
    fn response(status: StatusCode) -> Self {
        Self::inject(status)
    }
}

impl<I, S: Alternative<WithIndexing<StatusCode>, I>> Responses<(WithIndexing<StatusCode>, I)>
    for S
{
    fn response(status: StatusCode) -> Self {
        Self::inject(WithIndexing::response(status))
    }
}

impl<I, S: Alternative<WithIndexing<StatusCode>, I>> IndexedResponses<(WithIndexing<StatusCode>, I)>
    for S
{
    fn response_with_indexing_policy(status: WithIndexing<StatusCode>) -> Self {
        Self::inject(status)
    }
}
