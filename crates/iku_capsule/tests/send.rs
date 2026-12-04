//! Reading and writing a capsule header on a borrowed stream are `Send`
//! when the stream is.
#![feature(impl_trait_in_assoc_type)]

use iku_capsule::{CapsuleHeader, CapsuleType, read_capsule_header, write_capsule_header};
use nitori_call::{ReceiverAccess, call};
use nitori_io::{Read, Write};
use sakuya_var_int::VarInt;

/// Checks that `future` is `Send`, then runs it.
fn send<T: Future + Send>(future: T) -> T::Output {
    nitori_call::__private::run_sync(future)
}

async fn read_through<I: ReceiverAccess<Family: Read<Metadata = ()>>>(
    io: &mut I,
) -> Option<CapsuleHeader> {
    read_capsule_header(io).await.ok().flatten()
}

async fn write_through<I: ReceiverAccess<Family: Write<(), Report = ()>>>(
    io: &mut I,
    header: CapsuleHeader,
) -> bool {
    write_capsule_header(io, header).await.is_ok()
}

#[call]
async fn read_headers<F: Read<Metadata = (), Error = !>>(io: &mut impl ReceiverAccess<Family = F>) {
    let first = read_capsule_header(io).await.unwrap().unwrap();
    assert_eq!(first.length_field().get(), VarInt::from_u32(5));
    let second = read_through(io).await.unwrap();
    assert_eq!(second.length_field().get(), VarInt::from_u32(2));
    let third = read_through(&mut &mut *io).await.unwrap();
    assert_eq!(third.length_field().get(), VarInt::from_u32(0));
}

#[test]
fn reading_a_header_from_a_borrowed_stream_is_send() {
    let mut io = &[0x00, 0x05, 0x01, 0x02, 0x3f, 0x00][..];
    send(io.read_headers_unpin());
}

#[call]
async fn write_headers<F: Write<(), Report = (), Error = !>>(
    io: &mut impl ReceiverAccess<Family = F>,
    header: CapsuleHeader,
) {
    write_capsule_header(io, header).await.unwrap();
    assert!(write_through(io, header).await);
    assert!(write_through(&mut &mut *io, header).await);
}

#[test]
fn writing_a_header_into_a_borrowed_stream_is_send() {
    let header = CapsuleHeader::new(CapsuleType::new(VarInt::from_u32(0)), VarInt::from_u32(5));
    let mut io = Vec::new();
    send(io.write_headers_unpin(header));
    assert_eq!(io, [0x00, 0x05].repeat(3));
}
