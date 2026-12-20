//! Enforcing the declared value length while encoding a capsule.
use bytes::Buf;
use core::{
    marker::PhantomData,
    num::NonZeroUsize,
    pin::Pin,
    task::{Context, Poll, ready},
};
use nitori_call::{
    AccessPlan, Lent, ProvideAccess, ReceiverAccess, ReceiverFamily, ViewLoan, ViewProjection,
    project_access,
};
use nitori_io::{Filled, LentBuffer, LentOutcome, Write, WriteLent, WriteLentResult, WriteResult};

/// The sink supplied to a capsule value encoder.
///
/// Ordinary and lent writes share the remaining bytes of the declared value
/// length. At the boundary both return `Ok(None)` without polling the stream.
pub struct CapsulePayloadSink<'a, A> {
    io: &'a mut A,
    remaining: &'a mut u64,
}

impl<'a, A: ReceiverAccess> CapsulePayloadSink<'a, A> {
    pub(super) fn borrowing(io: &'a mut A, remaining: &'a mut u64) -> Self {
        Self { io, remaining }
    }
}

impl<A: ReceiverAccess> ProvideAccess for CapsulePayloadSink<'_, A> {
    type AccessFamily = CapsuleSink<A::Family>;
    type Lentness = A::Lentness;

    fn access_plan<'a>(
        &'a mut self,
    ) -> impl AccessPlan<'a, Family = Self::AccessFamily, Lentness = Self::Lentness> {
        project_access::<_, CapsuleSinkProjection>(self.io, self.remaining)
    }
}

/// The receiver family of a [capsule value sink](CapsulePayloadSink).
pub struct CapsuleSink<F>(PhantomData<fn(F) -> F>);

/// A loan of the output stream and the remaining capsule value length.
pub struct CapsuleSinkView<'v, F: ReceiverFamily> {
    parent: ViewLoan<'v, F>,
    remaining: &'v mut u64,
}

impl<F: ReceiverFamily> CapsuleSinkView<'_, F> {
    fn available(&self) -> Option<NonZeroUsize> {
        NonZeroUsize::new(usize::try_from(*self.remaining).unwrap_or(usize::MAX))
    }

    fn accepted(&mut self, count: NonZeroUsize) {
        // The stream can accept at most the bytes offered by this view.
        *self.remaining -= count.get() as u64;
    }
}

impl<F: ReceiverFamily> ReceiverFamily for CapsuleSink<F> {
    type ReceiverView<'v>
        = CapsuleSinkView<'v, F>
    where
        Self: 'v;
}

struct CapsuleSinkProjection;

impl<F: ReceiverFamily> ViewProjection<Lent<F>> for CapsuleSinkProjection {
    type State = u64;
    type Family = CapsuleSink<F>;

    fn project<'v>(parent: ViewLoan<'v, F>, remaining: &'v mut u64) -> CapsuleSinkView<'v, F>
    where
        Lent<F>: 'v,
        Self::Family: 'v,
    {
        CapsuleSinkView { parent, remaining }
    }
}

impl<F: Write<O>, O> Write<O> for CapsuleSink<F> {
    type Error = F::Error;
    type Report = F::Report;

    fn poll_write<'v, I: Buf + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        input: &mut I,
        options: &O,
    ) -> Poll<WriteResult<Self, O>>
    where
        Self: 'v,
    {
        let view = host.get_mut();
        let Some(left) = view.available() else {
            return Poll::Ready(Ok(None));
        };
        let result = ready!(Lent::<F>::poll_write(
            Pin::new(&mut view.parent),
            cx,
            &mut (&mut *input).take(left.get()),
            options,
        ))?;
        if let Some(segment) = &result {
            view.accepted(segment.count);
        }
        Poll::Ready(Ok(result))
    }
}

impl<F: WriteLent<O>, O> WriteLent<O> for CapsuleSink<F> {
    type Buffer<'l> = F::Buffer<'l>;

    fn poll_write_lent<'v, T, A, Fill>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        wanted: NonZeroUsize,
        fill: Fill,
    ) -> Poll<WriteLentResult<Self, O, T, A>>
    where
        Self: 'v,
        Fill: for<'l> FnOnce(&mut LentBuffer<Self::Buffer<'l>>) -> Result<Filled<T, O>, A>,
    {
        let view = host.get_mut();
        let Some(left) = view.available() else {
            return Poll::Ready(Ok(None));
        };
        let result = ready!(Lent::<F>::poll_write_lent(
            Pin::new(&mut view.parent),
            cx,
            wanted.min(left),
            fill,
        ))?;
        if let Some(LentOutcome::Kept(segment)) = &result {
            view.accepted(segment.count);
        }
        Poll::Ready(Ok(result))
    }
}
