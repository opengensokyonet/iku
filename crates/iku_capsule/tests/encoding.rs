//! Whole-capsule output through the public codec entry points.
#![feature(impl_trait_in_assoc_type)]

mod support;
use support::run_ready;

use bytes::{Buf, BufMut};
use core::{
    future::poll_fn,
    num::NonZeroUsize,
    pin::Pin,
    task::{Context, Poll},
};
use iku_capsule::{Capsule, CapsuleHeader, CapsuleType, EncodePayloadError, EncodeTlvError};
use nitori_call::{ReceiverAccess, family_receiver};
use nitori_codec::prelude::*;
use nitori_io::{
    Combine, Filled, LentOutcome, Value, WriteSegment, calls::WriteAllError, prelude::*,
};
use sakuya_var_int::{VarInt, VarIntField, VarIntWidth};

fn capsule<P>(length: u64, payload: P) -> Capsule<CapsuleType, P> {
    Capsule {
        header: CapsuleHeader::new(CapsuleType::DATAGRAM, VarInt::new(length).unwrap()),
        payload,
    }
}

/// Write around a loan and report how much room the sink actually lent.
struct Mixed {
    before: &'static [u8],
    after: &'static [u8],
}

impl<'x, S> EncodeOn<&'x mut S> for Mixed
where
    S: ReceiverAccess<Family: WriteLent<(), Report = (), Error = !>>,
{
    type Output = Option<NonZeroUsize>;
    type Error = WriteAllError<!>;
    type EncodingOn = impl Future<Output = Result<Self::Output, Self::Error>>;

    fn encode_on(self, io: &'x mut S) -> Self::EncodingOn {
        async move {
            io.write_all(self.before, ()).await?;
            let wanted = NonZeroUsize::new(8).unwrap();
            let mut granted = None;
            for abandon in [true, false] {
                let outcome = poll_fn(|cx| {
                    io.poll_access(cx, |view, cx| {
                        S::Family::poll_write_lent(view.into_pin(), cx, wanted, |lent| {
                            lent.buffer().put_u8(if abandon { b'!' } else { b'b' });
                            if abandon {
                                return Err(());
                            }
                            Ok(Filled {
                                value: lent.granted(),
                                options: (),
                            })
                        })
                    })
                })
                .await
                .unwrap();
                match outcome {
                    None if abandon => break,
                    Some(LentOutcome::GaveUp(())) if abandon => {}
                    Some(LentOutcome::Kept(segment)) if !abandon => granted = Some(segment.value),
                    other => panic!("unexpected loan outcome {other:?}"),
                }
            }
            io.write_all(self.after, ()).await?;
            Ok(granted)
        }
    }
}

#[test]
fn ordinary_writes_and_kept_loans_share_one_limit() {
    let mut sink = Vec::new();
    let mixed = Mixed {
        before: b"a",
        after: b"cd",
    };
    let output = sink.sync_encode_unpin(capsule(4, mixed)).unwrap();
    assert_eq!(output.payload.unwrap().get(), 3);
    assert_eq!(sink, b"\x00\x04abcd");
}

#[test]
fn an_empty_value_never_asks_the_vector_for_storage() {
    let mut sink = Vec::new();
    let mixed = Mixed {
        before: b"",
        after: b"",
    };
    let output = sink.sync_encode_unpin(capsule(0, mixed)).unwrap();
    assert_eq!(output.payload, None);
    assert_eq!(sink, [0, 0]);
}

#[test]
fn the_last_write_stops_at_the_boundary_after_a_loan() {
    let mut sink = Vec::new();
    let mixed = Mixed {
        before: b"a",
        after: b"cd",
    };
    let Err(EncodeTlvError::Payload {
        source:
            EncodePayloadError::Value {
                source: WriteAllError::WriteZero { source },
            },
    }) = sink.sync_encode_unpin(capsule(3, mixed))
    else {
        panic!("expected the final write to run out of room");
    };
    assert_eq!(source.completed, 1);
    assert_eq!(sink, b"\x00\x03abc");
}

#[test]
fn a_short_payload_reports_the_full_missing_length() {
    let mut sink = Vec::new();
    let length = (1_u64 << 32) + 3;
    let Err(EncodeTlvError::Payload {
        source: EncodePayloadError::ShortPayload { source },
    }) = sink.sync_encode_unpin(capsule(length, VarInt::from_u32(42)))
    else {
        panic!("expected a short capsule payload");
    };
    assert_eq!(source.length().get(), length);
    assert_eq!(source.missing().get().get(), length - 1);
    assert_eq!(sink, [0, 0xc0, 0, 0, 1, 0, 0, 0, 3, 42]);
}

#[derive(Default)]
struct Positions(Vec<usize>, core::marker::PhantomPinned);

impl Combine for Positions {
    fn combine(mut self, next: Self) -> Self {
        self.0.extend(next.0);
        self
    }
}

#[derive(Default)]
struct Tagged(Vec<(u8, u8)>);

family_receiver!(impl [] for Tagged);

impl Write<u8> for Tagged {
    type Error = !;
    type Report = Positions;

    fn poll_write<'v, B: Buf + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        _: &mut Context<'_>,
        input: &mut B,
        options: &u8,
    ) -> Poll<nitori_io::WriteResult<Self, u8>>
    where
        Self: 'v,
    {
        if !input.has_remaining() {
            return Poll::Ready(Ok(None));
        }
        let sink = host.get_pin_mut().get_mut();
        let position = sink.0.len();
        sink.0.push((input.get_u8(), *options));
        Poll::Ready(Ok(Some(WriteSegment {
            count: NonZeroUsize::MIN,
            report: Positions(vec![position], core::marker::PhantomPinned),
        })))
    }
}

#[test]
fn encoding_keeps_field_widths_options_and_separate_payload_reports() {
    let value = Capsule {
        header: CapsuleHeader {
            capsule_type: Value {
                value: VarIntField::new(CapsuleType::DATAGRAM, VarIntWidth::Two).unwrap(),
                metadata: 11_u8,
            },
            length: Value {
                value: VarIntField::new(VarInt::from_u32(2), VarIntWidth::Four).unwrap(),
                metadata: 22_u8,
            },
        },
        payload: Value {
            value: VarInt::from_u32(300),
            metadata: 33_u8,
        },
    };
    let mut sink = Tagged::default();
    let output = run_ready(sink.encode_unpin(value)).unwrap();
    assert_eq!(
        sink.0,
        [
            (0x40, 11),
            (0, 11),
            (0x80, 22),
            (0, 22),
            (0, 22),
            (2, 22),
            (0x41, 33),
            (0x2c, 33),
        ]
    );
    assert_eq!(output.header.0, [0, 1, 2, 3, 4, 5]);
    assert_eq!(output.payload.0, [6, 7]);
}
