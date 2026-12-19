//! Metadata, options and progress across the header and value operations.
use bytes::{Buf, BufMut};
use core::{
    num::NonZeroUsize,
    pin::{Pin, pin},
    task::{Context, Poll, Waker},
};
use iku_capsule::{ReadCapsuleHeaderHostExt, SkipCapsuleValueHostExt, WriteCapsuleHeaderHostExt};
use iku_web_transport::{
    CloseSessionHeader, DrainSession, ReadCloseSessionHostExt, WriteCloseSessionValueError,
    WriteCloseSessionValueHostExt,
};
use nitori_call::family_receiver;
use nitori_io::{ChunkSegment, Combine, Read, ReadChunk, ReadSegment, Write, WriteSegment};
use sakuya_var_int::VarIntWidth;

#[derive(Debug, Default, PartialEq, Eq)]
struct Positions(Vec<usize>);

impl Combine for Positions {
    fn combine(mut self, next: Self) -> Self {
        self.0.extend(next.0);
        self
    }
}

struct Source<'a> {
    bytes: &'a [u8],
    position: usize,
}

family_receiver!(impl ['a] for Source<'a>);

impl<'a> Source<'a> {
    fn next_byte(&mut self) -> Option<ChunkSegment<&'a [u8], Positions>> {
        let chunk = self.bytes.get(self.position..=self.position)?;
        let metadata = Positions(vec![self.position]);
        self.position += 1;
        Some(ChunkSegment { chunk, metadata })
    }
}

impl Read for Source<'_> {
    type Error = !;
    type Metadata = Positions;

    fn poll_read<'v, B: BufMut + ?Sized>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        _: &mut Context<'_>,
        out: &mut B,
    ) -> Poll<Result<Option<ReadSegment<Positions>>, !>>
    where
        Self: 'v,
    {
        if !out.has_remaining_mut() {
            return Poll::Ready(Ok(None));
        }
        Poll::Ready(Ok(host.get_pin_mut().get_mut().next_byte().map(
            |segment| {
                out.put_slice(segment.chunk);
                ReadSegment {
                    count: NonZeroUsize::MIN,
                    metadata: segment.metadata,
                }
            },
        )))
    }
}

impl<'a> ReadChunk for Source<'a> {
    type Chunk = &'a [u8];

    fn poll_read_chunk<'v>(
        host: Pin<&mut Self::ReceiverView<'v>>,
        _: &mut Context<'_>,
        _: NonZeroUsize,
    ) -> Poll<Result<Option<ChunkSegment<Self::Chunk, Positions>>, !>>
    where
        Self: 'v,
    {
        Poll::Ready(Ok(host.get_pin_mut().get_mut().next_byte()))
    }
}

#[derive(Default)]
enum Interruption {
    #[default]
    None,
    FailAt(usize),
    WaitOnceAt(usize),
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
        match sink.interruption {
            Interruption::FailAt(at) if at == position => {
                return Poll::Ready(Err(std::io::Error::other("sink failed")));
            }
            Interruption::WaitOnceAt(at) if at == position => {
                sink.interruption = Interruption::None;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            _ => {}
        }
        if !input.has_remaining() {
            return Poll::Ready(Ok(None));
        }
        sink.bytes.push(input.get_u8());
        sink.options.push(options.0.clone());
        Poll::Ready(Ok(Some(WriteSegment {
            count: NonZeroUsize::MIN,
            report: Positions(vec![position]),
        })))
    }
}

fn send<T: Future + Send>(future: T) -> T::Output {
    let Poll::Ready(output) = pin!(future).poll(&mut Context::from_waker(Waker::noop())) else {
        panic!("the in-memory operation should complete on its first poll")
    };
    output
}

#[test]
fn each_field_uses_its_own_bytes_and_options() {
    const fn original_header(
        checked: CloseSessionHeader<Positions>,
    ) -> iku_capsule::CapsuleHeader<Positions> {
        checked.capsule_header()
    }

    let bytes = &[0x68, 0x43, 0x40, 6, 1, 2, 3, 4, b'a', b'b'];
    let mut input = Source { bytes, position: 0 };
    let header = send(input.read_capsule_header_unpin()).unwrap().unwrap();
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
    let head = send(sink.write_capsule_header_unpin(original)).unwrap();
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
        position: 0,
    };
    let header = input.sync_read_capsule_header_unpin().unwrap().unwrap();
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
    let unknown = input.sync_read_capsule_header_unpin().unwrap().unwrap();
    assert_eq!(unknown.capsule_type.metadata.0, [7, 8]);
    assert_eq!(unknown.length.metadata.0, [9]);
    input
        .sync_skip_capsule_value_unpin(unknown.length().get())
        .unwrap();
    let drain = input.sync_read_capsule_header_unpin().unwrap().unwrap();
    assert_eq!(
        DrainSession::from_header(drain.without_metadata()),
        Ok(DrainSession)
    );
    assert_eq!(drain.capsule_type.metadata.0, [13, 14, 15, 16]);
    assert_eq!(drain.length.metadata.0, [17, 18]);
    assert!(input.sync_read_capsule_header_unpin().unwrap().is_none());
}

#[test]
fn write_failure_counts_from_the_start_of_the_header_or_value_field() {
    let bytes = &[0x68, 0x43, 0x40, 6, 1, 2, 3, 4, b'a', b'b'];
    for position in 0..bytes.len() {
        let mut input = Source { bytes, position: 0 };
        let header = input.sync_read_capsule_header_unpin().unwrap().unwrap();
        let mut sink = Sink {
            interruption: Interruption::FailAt(position),
            ..Sink::default()
        };
        if position < 4 {
            let error = sink.sync_write_capsule_header_unpin(header).unwrap_err();
            assert_eq!(error.write_error().completed(), position);
            assert_eq!(
                error.write_error().host_error().unwrap().to_string(),
                "sink failed"
            );
        } else {
            let checked = CloseSessionHeader::new(header).unwrap();
            let value = input
                .sync_read_close_session_unpin(checked.without_metadata())
                .unwrap();
            sink.sync_write_capsule_header_unpin(checked.capsule_header())
                .unwrap();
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
        let mut input = Source { bytes, position: 0 };
        let header = input.sync_read_capsule_header_unpin().unwrap().unwrap();
        let checked = CloseSessionHeader::new(header).unwrap();
        let value = input
            .sync_read_close_session_unpin(checked.without_metadata())
            .unwrap();
        let mut sink = Sink {
            interruption: Interruption::WaitOnceAt(position),
            ..Sink::default()
        };
        {
            let mut write = pin!(async {
                let head = sink
                    .write_capsule_header_unpin(checked.capsule_header())
                    .await
                    .unwrap();
                let body = sink.write_close_session_value_unpin(&value).await.unwrap();
                head.combine(body)
            });
            let mut cx = Context::from_waker(Waker::noop());
            assert!(write.as_mut().poll(&mut cx).is_pending());
            assert_eq!(
                write.poll(&mut cx),
                Poll::Ready(Positions((0..10).collect()))
            );
        }
        assert_eq!(sink.bytes, bytes);
        for range in [0..2, 2..4, 4..8, 8..10] {
            for options in &sink.options[range.clone()] {
                assert_eq!(options, &range.clone().collect::<Vec<_>>());
            }
        }
    }
}
