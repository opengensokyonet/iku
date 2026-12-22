//! A byte stream that hands out its bytes in pieces of chosen sizes, can
//! suspend before each piece, can fail at a chosen offset, records the
//! largest request made of it, and marks every piece with its offsets.

use bytes::BufMut;
use core::{
    num::NonZeroUsize,
    pin::Pin,
    task::{Context, Poll, Waker},
};
use nitori_call::family_receiver;
use nitori_io::{ChunkSegment, Combine, Read, ReadChunk, ReadSegment};

/// The offsets in the stream that a value was read from. The default, of no
/// bytes, is the identity of combining.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Combine for Span {
    fn combine(self, next: Self) -> Self {
        if self.start == self.end {
            return next;
        }
        if next.start == next.end {
            return self;
        }
        assert_eq!(self.end, next.start, "pieces combined out of order");
        Self {
            start: self.start,
            end: next.end,
        }
    }
}

/// The failure of a [`Source`] at its chosen offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;

/// A piece handed out by a [`Source`], or its end.
type Piece<'a> = Result<Option<(&'a [u8], Span)>, Broken>;

pub struct Source<'a> {
    data: &'a [u8],
    offset: usize,
    sizes: [u8; 4],
    step: usize,
    suspend: bool,
    suspended: bool,
    fail_at: Option<usize>,
    largest_request: usize,
}

impl<'a> Source<'a> {
    /// A piece is at most `sizes[i]` bytes, cycling; 0 means any size.
    pub fn new(data: &'a [u8], sizes: [u8; 4], suspend: bool, fail_at: Option<usize>) -> Self {
        Self {
            data,
            offset: 0,
            sizes,
            step: 0,
            suspend,
            suspended: false,
            fail_at,
            largest_request: 0,
        }
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn largest_request(&self) -> usize {
        self.largest_request
    }

    /// The next piece of at most `maximum` bytes, or `None` at the end.
    fn piece(&mut self, cx: &mut Context<'_>, maximum: usize) -> Poll<Piece<'a>> {
        self.largest_request = self.largest_request.max(maximum);
        if self.suspend && !self.suspended {
            self.suspended = true;
            cx.waker().wake_by_ref();
            return Poll::Pending;
        }
        self.suspended = false;
        let end = self.fail_at.unwrap_or(self.data.len()).min(self.data.len());
        if self.offset >= end {
            return Poll::Ready(match self.fail_at {
                Some(_) => Err(Broken),
                None => Ok(None),
            });
        }
        let size = usize::from(self.sizes[self.step % self.sizes.len()]);
        self.step += 1;
        let size = if size == 0 { usize::MAX } else { size };
        let count = maximum.min(size).min(end - self.offset);
        let span = Span {
            start: self.offset,
            end: self.offset + count,
        };
        self.offset = span.end;
        Poll::Ready(Ok(Some((&self.data[span.start..span.end], span))))
    }
}

family_receiver!(impl ['a] for Source<'a>);

impl Read for Source<'_> {
    type Metadata = Span;
    type Error = Broken;

    fn poll_read<'v, B: BufMut + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        buffer: &mut B,
    ) -> Poll<nitori_io::ReadResult<Self>>
    where
        Self: 'v,
    {
        let source = host.get_pin_mut().get_mut();
        let room = buffer.remaining_mut().min(buffer.chunk_mut().len().max(1));
        if room == 0 {
            return Poll::Ready(Ok(None));
        }
        source.piece(cx, room).map(|result| {
            result.map(|piece| {
                piece.and_then(|(bytes, span)| {
                    buffer.put_slice(bytes);
                    NonZeroUsize::new(bytes.len()).map(|count| ReadSegment {
                        count,
                        metadata: span,
                    })
                })
            })
        })
    }
}

impl<'a> ReadChunk for Source<'a> {
    type Chunk = &'a [u8];

    fn poll_read_chunk<'v>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        maximum: NonZeroUsize,
    ) -> Poll<nitori_io::ChunkResult<Self>>
    where
        Self: 'v,
    {
        let source = host.get_pin_mut().get_mut();
        source.piece(cx, maximum.get()).map(|result| {
            result.map(|piece| piece.map(|(chunk, metadata)| ChunkSegment { chunk, metadata }))
        })
    }
}

/// Polls `future` to its end. A source wakes itself when it suspends, so a
/// future that is still pending after `polls` polls has lost its way.
pub fn complete<T>(polls: usize, future: impl Future<Output = T>) -> T {
    let mut future = core::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    for _ in 0..polls {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
    panic!("the operation did not finish in {polls} polls");
}
