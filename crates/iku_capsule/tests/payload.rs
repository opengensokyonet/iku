//! Consumption and cancellation at a capsule boundary.
mod support;
use support::run_ready;

use bytes::{BufMut, Bytes};
use core::{
    num::NonZeroUsize,
    pin::{Pin, pin},
    task::{Context, Poll, Waker},
};
use iku_capsule::{Capsule, CapsuleHeader, CapsulePayload, CapsuleType, PayloadError};
use nitori_call::family_receiver;
use nitori_codec::{PoisonError, Poisonable, Whole, prelude::*};
use nitori_io::{
    ChunkSegment, Read, ReadChunk, ReadHostExt, adapters::ReadChunkSkip,
    helpers::poll_read_from_chunk,
};
use sakuya_var_int::VarInt;

enum Step {
    Take(usize),
    Pending,
    Fail,
}

// Follow the steps, then serve the rest of the stream without interruption.
struct Source {
    bytes: Bytes,
    steps: std::vec::IntoIter<Step>,
    requests: Vec<usize>,
}

impl Source {
    fn new(bytes: Bytes, steps: Vec<Step>) -> Self {
        Self {
            bytes,
            steps: steps.into_iter(),
            requests: Vec::new(),
        }
    }

    fn interrupted(step: Step) -> Self {
        Self::new(
            Bytes::from_static(b"abcde\x06\x00"),
            vec![Step::Take(2), step],
        )
    }

    fn check_next(&mut self) {
        assert_eq!(
            self.sync_decode_unpin::<CapsuleHeader>().unwrap(),
            CapsuleHeader::new(CapsuleType::new(6u8.into()), VarInt::ZERO)
        );
        assert!(self.bytes.is_empty());
    }
}

family_receiver!(impl [] for Source);

impl Read for Source {
    type Metadata = ();
    type Error = &'static str;

    fn poll_read<'v, B: BufMut + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        buffer: &mut B,
    ) -> Poll<nitori_io::ReadResult<Self>>
    where
        Self: 'v,
    {
        poll_read_from_chunk(host.get_pin_mut(), cx, buffer)
    }
}

impl ReadChunk for Source {
    type Chunk = Bytes;

    fn poll_read_chunk<'v>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        maximum: NonZeroUsize,
    ) -> Poll<nitori_io::ChunkResult<Self>>
    where
        Self: 'v,
    {
        let input = host.get_pin_mut().get_mut();
        input.requests.push(maximum.get());
        let available = match input.steps.next() {
            Some(Step::Pending) => {
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            Some(Step::Fail) => return Poll::Ready(Err("retry")),
            Some(Step::Take(n)) => n.min(input.bytes.len()),
            None => input.bytes.len(),
        };
        if available == 0 {
            return Poll::Ready(Ok(None));
        }
        Poll::Ready(Ok(Some(ChunkSegment {
            chunk: input.bytes.split_to(available.min(maximum.get())),
            metadata: (),
        })))
    }
}

#[test]
fn skipping_resumes_at_the_remaining_count() {
    let payload = CapsulePayload::new(
        ReadChunkSkip::new(Source::interrupted(Step::Pending)),
        5u8.into(),
    );
    let mut finish = pin!(payload.finish());
    assert!(
        finish
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    let mut source = run_ready(finish).unwrap().into_inner();
    assert_eq!(source.requests, [5, 3, 3]);
    source.check_next();
}

#[test]
fn failed_and_truncated_sources_cannot_be_reused() {
    let mut payload = CapsulePayload::new(Source::interrupted(Step::Fail), 5u8.into());
    assert!(matches!(
        run_ready(payload.decode::<[u8; 5], _>())
            .unwrap_err()
            .host_error(),
        Some(PayloadError::Host { source: "retry" })
    ));
    assert_eq!(payload.remaining().get(), 3);
    assert!(!payload.truncated());
    assert!(matches!(
        payload.sync_read_unpin(&mut Vec::new()),
        Err(PayloadError::Failed)
    ));
    let mut payload = CapsulePayload::new(&b"abc"[..], 5u8.into());
    assert!(
        matches!(run_ready(payload.decode::<[u8; 5], _>()).unwrap_err().host_error(),
            Some(PayloadError::Truncated { missing }) if missing.get().get() == 2)
    );
    assert!(payload.truncated());
    assert!(payload.into_source().is_err());
}

#[test]
fn cancellation_before_and_after_progress_keeps_the_next_header_aligned() {
    for prefix in [0, 2] {
        let source = if prefix == 0 {
            Source::new(Bytes::from_static(b"abcde\x06\x00"), vec![Step::Pending])
        } else {
            Source::interrupted(Step::Pending)
        };
        let mut payload = CapsulePayload::new(ReadChunkSkip::new(source), 5u8.into());
        {
            let mut read = pin!(payload.decode::<[u8; 5], _>());
            assert!(
                read.as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        }
        assert_eq!(payload.remaining().get(), 5 - prefix);
        if prefix == 0 {
            assert_eq!(run_ready(payload.decode::<[u8; 1], _>()).unwrap(), [b'a']);
        } else {
            assert!(matches!(
                payload.sync_read_unpin(&mut Vec::new()),
                Err(PayloadError::Interrupted {
                    source: PoisonError::Midway
                })
            ));
        }
        run_ready(payload.finish())
            .unwrap()
            .into_inner()
            .check_next();
    }
}

#[test]
fn optional_staged_reads_return_the_source_only_for_present_capsules() {
    type Datagram<S> = Capsule<CapsuleType, CapsulePayload<S>>;
    let item = run_ready(Option::<Datagram<_>>::decode_from(&b"\0\x03abc"[..]))
        .unwrap()
        .unwrap();
    let rest = run_ready(item.payload.finish()).unwrap();
    assert!(
        run_ready(Option::<Datagram<_>>::decode_from(rest))
            .unwrap()
            .is_none()
    );
}

#[test]
fn whole_capsule_failure_marks_the_outer_source() {
    let mut input = Poisonable::new(&b"\0\x02ab!"[..]);
    let error = input
        .sync_decode_unpin::<Whole<Capsule<CapsuleType, [u8; 1]>>>()
        .unwrap_err();
    assert!(matches!(
        error,
        iku_capsule::DecodeTlvError::Payload {
            source: iku_capsule::DecodeToEndError::Unread { .. }
        }
    ));
    assert_eq!(input.check(), Err(PoisonError::Interrupted));
    assert_eq!(input.into_inner(), b"b!");
}
