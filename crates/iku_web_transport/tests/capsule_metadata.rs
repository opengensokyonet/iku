//! Metadata, options and progress across the header and value operations.
use bytes::{Buf, BufMut};
use core::{
    num::NonZeroUsize,
    pin::{Pin, pin},
    task::{Context, Poll, Waker},
};
use iku_capsule::{
    Capsule, CapsuleHeader, CapsulePayload, CapsuleType, ReadHeaderError, WriteHeaderError,
};
use iku_web_transport::{
    CloseSessionHeader, DrainSession, MaxStreams, ReadCloseSessionError, ReadCloseSessionHostExt,
    WriteCloseSessionValueError, WriteCloseSessionValueHostExt,
};
use nitori_call::family_receiver;
use nitori_codec::prelude::*;
use nitori_io::adapters::ReadChunkSkip;
use nitori_io::{
    ChunkResult, ChunkSegment, Combine, Read, ReadChunk, ReadSegment, Write, WriteSegment,
};
use sakuya_var_int::VarIntWidth;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::Wake,
};

#[derive(Debug, Default, PartialEq, Eq)]
struct Positions(Vec<usize>, core::marker::PhantomPinned);

impl Combine for Positions {
    fn combine(mut self, next: Self) -> Self {
        self.0.extend(next.0);
        self
    }
}

#[derive(Default)]
struct Source<'a> {
    bytes: &'a [u8],
    position: usize,
    interruption: Interruption,
}

family_receiver!(impl ['a] for Source<'a>);

impl Source<'_> {
    fn poll_byte(&mut self, cx: &mut Context<'_>) -> Poll<ChunkResult<Self>> {
        core::task::ready!(self.interruption.poll(self.position, cx, "source failed"))?;
        let Some(chunk) = self.bytes.get(self.position..=self.position) else {
            return Poll::Ready(Ok(None));
        };
        let metadata = Positions(vec![self.position], core::marker::PhantomPinned);
        self.position += 1;
        Poll::Ready(Ok(Some(ChunkSegment { chunk, metadata })))
    }
}

impl Read for Source<'_> {
    type Error = std::io::Error;
    type Metadata = Positions;

    fn poll_read<'v, B: BufMut + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        out: &mut B,
    ) -> Poll<Result<Option<ReadSegment<Positions>>, Self::Error>>
    where
        Self: 'v,
    {
        if !out.has_remaining_mut() {
            return Poll::Ready(Ok(None));
        }
        host.get_pin_mut()
            .get_mut()
            .poll_byte(cx)
            .map_ok(|segment| {
                segment.map(|segment| {
                    out.put_slice(segment.chunk);
                    ReadSegment {
                        count: NonZeroUsize::MIN,
                        metadata: segment.metadata,
                    }
                })
            })
    }
}

impl<'a> ReadChunk for Source<'a> {
    type Chunk = &'a [u8];

    fn poll_read_chunk<'v>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        _: NonZeroUsize,
    ) -> Poll<ChunkResult<Self>>
    where
        Self: 'v,
    {
        host.get_pin_mut().get_mut().poll_byte(cx)
    }
}

#[derive(Default)]
enum Interruption {
    #[default]
    None,
    FailAt(usize),
    WaitOnceAt(usize),
    WaitThenFailAt(usize),
}

impl Interruption {
    fn poll(
        &mut self,
        position: usize,
        cx: &mut Context<'_>,
        failure: &'static str,
    ) -> Poll<std::io::Result<()>> {
        match *self {
            Self::FailAt(at) if at == position => {
                return Poll::Ready(Err(std::io::Error::other(failure)));
            }
            Self::WaitOnceAt(at) if at == position => *self = Self::None,
            Self::WaitThenFailAt(at) if at == position => *self = Self::FailAt(at),
            _ => return Poll::Ready(Ok(())),
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

#[derive(Default)]
struct Sink {
    bytes: Vec<u8>,
    options: Vec<Vec<usize>>,
    interruption: Interruption,
}

family_receiver!(impl [] for Sink);

impl Write<Positions> for Sink {
    type Error = std::io::Error;
    type Report = Positions;

    fn poll_write<'v, B: Buf + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        cx: &mut Context<'_>,
        input: &mut B,
        options: &Positions,
    ) -> Poll<Result<Option<WriteSegment<Positions>>, Self::Error>>
    where
        Self: 'v,
    {
        let sink = host.get_pin_mut().get_mut();
        let position = sink.bytes.len();
        core::task::ready!(sink.interruption.poll(position, cx, "sink failed"))?;
        if !input.has_remaining() {
            return Poll::Ready(Ok(None));
        }
        sink.bytes.push(input.get_u8());
        sink.options.push(options.0.clone());
        Poll::Ready(Ok(Some(WriteSegment {
            count: NonZeroUsize::MIN,
            report: Positions(vec![position], core::marker::PhantomPinned),
        })))
    }
}

fn send<T: Future + Send>(future: T) -> T::Output {
    let Poll::Ready(output) = pin!(future).poll(&mut Context::from_waker(Waker::noop())) else {
        panic!("the in-memory operation should complete on its first poll")
    };
    output
}

fn resume_after_wake<T: Future + Send>(future: T) -> T::Output {
    struct Woken(AtomicBool);
    impl Wake for Woken {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    let woken = Arc::new(Woken(AtomicBool::new(false)));
    let waker = Waker::from(woken.clone());
    let mut future = pin!(future);
    assert!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    assert!(woken.0.load(Ordering::Relaxed));
    send(future)
}

// Non-minimal type and length, a code and "雪!". The drain header is a
// sentinel for the codec. A live session would require FIN after the close.
const CLOSE_THEN_DRAIN: &[u8] = &[
    0x80, 0, 0x28, 0x43, 0x40, 8, 1, 2, 3, 4, 0xe9, 0x9b, 0xaa, b'!', 0x80, 0, 0x78, 0xae, 0,
];

#[test]
fn resuming_at_each_byte_preserves_header_and_value_positions() {
    for position in 0..14 {
        let mut input = Source {
            bytes: CLOSE_THEN_DRAIN,
            interruption: Interruption::WaitOnceAt(position),
            ..Source::default()
        };
        let (header, value) = resume_after_wake(async {
            let header = input
                .decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()
                .await
                .unwrap();
            let checked = CloseSessionHeader::new(header).unwrap();
            let value = input
                .read_close_session_unpin(checked.without_metadata())
                .await
                .unwrap();
            (checked.capsule_header(), value)
        });
        assert_eq!(header.capsule_type_field().width(), VarIntWidth::Four);
        assert_eq!(header.length_field().width(), VarIntWidth::Two);
        assert_eq!(header.capsule_type.metadata.0, [0, 1, 2, 3]);
        assert_eq!(header.length.metadata.0, [4, 5]);
        assert_eq!(value.application_error_code(), 0x0102_0304);
        assert_eq!(value.application_error_code.metadata.0, [6, 7, 8, 9]);
        assert_eq!(value.application_error_message().as_str(), "雪!");
        assert_eq!(value.application_error_message.metadata.0, [10, 11, 12, 13]);
        assert_eq!(input.position, 14);
        let drain = send(input.decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()).unwrap();
        assert_eq!(
            DrainSession::from_header(drain.without_metadata()),
            Ok(DrainSession)
        );
        assert_eq!(drain.capsule_type.metadata.0, [14, 15, 16, 17]);
        assert_eq!(drain.length.metadata.0, [18]);
    }
}

#[test]
fn receiver_failure_after_wait_counts_bytes_inside_a_utf8_character() {
    let mut input = Source {
        bytes: CLOSE_THEN_DRAIN,
        interruption: Interruption::WaitThenFailAt(12),
        ..Source::default()
    };
    let header = send(input.decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()).unwrap();
    let checked = CloseSessionHeader::new(header).unwrap();
    let error =
        resume_after_wake(input.read_close_session_unpin(checked.without_metadata())).unwrap_err();
    let ReadCloseSessionError::MessageReceiver { source, completed } = error else {
        panic!("expected a message receiver error, got {error:?}")
    };
    assert_eq!(completed, 2);
    assert_eq!(source.to_string(), "source failed");
    assert_eq!(input.position, 12);
}

#[test]
fn each_field_uses_its_own_bytes_and_options() {
    const fn original_header(
        checked: CloseSessionHeader<Positions>,
    ) -> CapsuleHeader<CapsuleType, Positions> {
        checked.capsule_header()
    }

    let bytes = &[0x68, 0x43, 0x40, 6, 1, 2, 3, 4, b'a', b'b'];
    let mut input = Source {
        bytes,
        ..Source::default()
    };
    let header = send(input.decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()).unwrap();
    assert_eq!(header.capsule_type.metadata.0, [0, 1]);
    assert_eq!(header.length.metadata.0, [2, 3]);
    let checked = CloseSessionHeader::new(header).unwrap();
    let copy = checked.without_metadata();
    assert_eq!(copy.message_len(), 2);
    assert_eq!(
        copy.capsule_header().length_field().width(),
        VarIntWidth::Two
    );
    let value = send(input.read_close_session_unpin(copy)).unwrap();
    assert_eq!(value.application_error_code(), 0x0102_0304);
    assert_eq!(value.application_error_code.metadata.0, [4, 5, 6, 7]);
    assert_eq!(value.application_error_message().as_str(), "ab");
    assert_eq!(value.application_error_message.metadata.0, [8, 9]);
    assert_eq!(
        value.header().capsule_header().length_field().width(),
        VarIntWidth::One
    );

    let mut sink = Sink::default();
    let original = original_header(checked);
    assert_eq!(original.without_metadata(), copy.capsule_header());
    let head = send(sink.encode_unpin(original)).unwrap();
    let body = send(sink.write_close_session_value_unpin(&value)).unwrap();
    assert_eq!(head.0, [0, 1, 2, 3]);
    assert_eq!(body.0, [4, 5, 6, 7, 8, 9]);
    assert_eq!(sink.bytes, bytes);
    assert_eq!(sink.options[..2], vec![vec![0, 1]; 2]);
    assert_eq!(sink.options[2..4], vec![vec![2, 3]; 2]);
    assert_eq!(sink.options[4..8], vec![vec![4, 5, 6, 7]; 4]);
    assert_eq!(sink.options[8..], vec![vec![8, 9]; 2]);
    assert_eq!(value.into_application_error_message().as_str(), "ab");
}

#[test]
fn empty_message_and_skipped_value_leave_the_next_fields_alone() {
    let mut input = Source {
        bytes: &[
            0x68, 0x43, 4, 0, 0, 0, 0, 0x40, 5, 3, b'a', b'b', b'c', 0x80, 0, 0x78, 0xae, 0x40, 0,
        ],
        ..Source::default()
    };
    let header = input
        .sync_decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()
        .unwrap();
    let checked = CloseSessionHeader::new(header).unwrap();
    let value = input
        .sync_read_close_session_unpin(checked.without_metadata())
        .unwrap();
    assert_eq!(value.application_error_code.metadata.0, [3, 4, 5, 6]);
    assert_eq!(
        value.application_error_message.metadata,
        Positions::default()
    );
    let mut sink = Sink::default();
    let report = sink.sync_write_close_session_value_unpin(&value).unwrap();
    assert_eq!(report.0, [0, 1, 2, 3]);
    assert_eq!(sink.options, vec![vec![3, 4, 5, 6]; 4]);
    let unknown = input
        .sync_decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()
        .unwrap();
    assert_eq!(unknown.capsule_type.metadata.0, [7, 8]);
    assert_eq!(unknown.length.metadata.0, [9]);
    let payload = CapsulePayload::new(ReadChunkSkip::new(&mut input), unknown.length());
    send(payload.finish()).unwrap();
    let drain = input
        .sync_decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()
        .unwrap();
    assert_eq!(
        DrainSession::from_header(drain.without_metadata()),
        Ok(DrainSession)
    );
    assert_eq!(drain.capsule_type.metadata.0, [13, 14, 15, 16]);
    assert_eq!(drain.length.metadata.0, [17, 18]);
    assert!(
        matches!(input.sync_decode_unpin::<CapsuleHeader<CapsuleType, Positions>>(),
            Err(ReadHeaderError::Type { source }) if source.is_incomplete() && source.completed() == 0)
    );
}

#[test]
fn write_failure_counts_from_the_start_of_the_header_or_value_field() {
    let bytes = &[0x68, 0x43, 0x40, 6, 1, 2, 3, 4, b'a', b'b'];
    for position in 0..bytes.len() {
        let mut input = Source {
            bytes,
            ..Source::default()
        };
        let header = input
            .sync_decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()
            .unwrap();
        let mut sink = Sink {
            interruption: Interruption::FailAt(position),
            ..Sink::default()
        };
        if position < 4 {
            let error = sink.sync_encode_unpin(header).unwrap_err();
            let source = match error {
                WriteHeaderError::Type { source } => {
                    assert!(position < 2);
                    source
                }
                WriteHeaderError::Length { source } => {
                    assert!(position >= 2);
                    source
                }
            };
            assert_eq!(source.completed(), position % 2);
            assert_eq!(source.host_error().unwrap().to_string(), "sink failed");
        } else {
            let checked = CloseSessionHeader::new(header).unwrap();
            let value = input
                .sync_read_close_session_unpin(checked.without_metadata())
                .unwrap();
            sink.sync_encode_unpin(checked.capsule_header()).unwrap();
            let error = sink
                .sync_write_close_session_value_unpin(&value)
                .unwrap_err();
            match error {
                WriteCloseSessionValueError::Code { source } => {
                    assert!(position < 8);
                    assert_eq!(source.completed(), position - 4);
                    assert_eq!(source.host_error().unwrap().to_string(), "sink failed");
                }
                WriteCloseSessionValueError::Message { source } => {
                    assert_eq!(source.completed(), position - 8);
                    assert_eq!(source.host_error().unwrap().to_string(), "sink failed");
                }
            }
        }
        assert_eq!(sink.bytes, bytes[..position]);
    }
}

#[test]
fn resuming_a_short_write_keeps_the_field_options_and_progress() {
    let bytes = &[0x68, 0x43, 0x40, 6, 1, 2, 3, 4, b'a', b'b'];
    for position in 0..bytes.len() {
        let mut input = Source {
            bytes,
            ..Source::default()
        };
        let header = input
            .sync_decode_unpin::<CapsuleHeader<CapsuleType, Positions>>()
            .unwrap();
        let checked = CloseSessionHeader::new(header).unwrap();
        let value = input
            .sync_read_close_session_unpin(checked.without_metadata())
            .unwrap();
        let mut sink = Sink {
            interruption: Interruption::WaitOnceAt(position),
            ..Sink::default()
        };
        let report = resume_after_wake(async {
            let head = sink.encode_unpin(checked.capsule_header()).await.unwrap();
            let body = sink.write_close_session_value_unpin(&value).await.unwrap();
            head.combine(body)
        });
        assert_eq!(
            report,
            Positions((0..bytes.len()).collect(), core::marker::PhantomPinned)
        );
        assert_eq!(sink.bytes, bytes);
        for range in [0..2, 2..4, 4..8, 8..10] {
            for options in &sink.options[range.clone()] {
                assert_eq!(options, &range.clone().collect::<Vec<_>>());
            }
        }
    }
}

#[test]
fn a_flow_control_value_uses_its_own_bytes_and_options() {
    // WT_MAX_STREAMS with a two-byte length and the count 7 in two bytes.
    let wire = &[0x99, 0x0b, 0x4d, 0x3f, 0x40, 2, 0x40, 7];
    for position in 0..wire.len() {
        let mut input = Source {
            bytes: wire,
            interruption: Interruption::WaitOnceAt(position),
            ..Source::default()
        };
        let capsule: Capsule<CapsuleType, MaxStreams<Positions>, Positions> =
            resume_after_wake(input.decode_unpin()).unwrap();
        assert_eq!(capsule.header.capsule_type.metadata.0, [0, 1, 2, 3]);
        assert_eq!(capsule.header.length.metadata.0, [4, 5]);
        assert_eq!(capsule.payload.maximum_streams().get(), 7);
        assert_eq!(capsule.payload.maximum_streams.metadata.0, [6, 7]);

        // The positions of the bytes that were read are the options now.
        let mut output = Sink {
            interruption: Interruption::WaitOnceAt(position),
            ..Sink::default()
        };
        let written = resume_after_wake(output.encode_unpin(capsule)).unwrap();
        assert_eq!(output.bytes, wire);
        assert_eq!(written.header.0, [0, 1, 2, 3, 4, 5]);
        assert_eq!(written.payload.0, [6, 7]);
        assert_eq!(output.options[4..6], [[4, 5], [4, 5]]);
        assert_eq!(output.options[6..], [[6, 7], [6, 7]]);
    }
}
