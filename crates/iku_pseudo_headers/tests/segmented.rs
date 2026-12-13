//! Keep both slices of a chained input through the in-memory decoder.

use bytes::{Buf, buf::Chain};
use core::ptr;
use iku_pseudo_headers::{
    Part, PseudoHeaderCollector, PseudoHeaderKind, PseudoHeadersPart, Uniform,
};
use iku_semantics::{
    field::{FieldIndexing, FieldLine, WithIndexing},
    head::{HeadTypes, IndexedHttpRequestControl, RequestHead},
    status::StatusCode,
};
use nitori_bytes::AsBuf;
use nitori_hetero::sum::Sum3;

type Input<'a> = Chain<&'a [u8], &'a [u8]>;

#[derive(Default)]
struct Segments<'a>(&'a [u8], &'a [u8]);

impl<'a> From<Input<'a>> for Segments<'a> {
    fn from(input: Input<'a>) -> Self {
        Self(input.first_ref(), input.last_ref())
    }
}

impl AsBuf for Segments<'_> {
    type Buf<'a>
        = Input<'a>
    where
        Self: 'a;

    fn as_buf(&self) -> Self::Buf<'_> {
        self.0.chain(self.1)
    }
}

impl HeadTypes for Segments<'_> {
    type RequestControl = IndexedHttpRequestControl<Self, Self, Self, Self>;
    type ResponseControl = WithIndexing<StatusCode>;
    type FieldLine = FieldLine;
}

#[test]
fn chained_inputs_reach_the_request_head_without_coalescing() {
    type Fields = <Part as PseudoHeadersPart>::Fields;
    let path = String::from("/a%2Fb?q=1");
    let (first, last) = path.as_bytes().split_at(4);
    let mut fields =
        PseudoHeaderCollector::<Fields, Uniform<Segments<'_>>>::new(PseudoHeaderKind::Request)
            .unwrap();
    for (line, (name, a, b)) in [
        (":method", "G", "ET"),
        (":scheme", "Ht", "TpS"),
        (":authority", "Example.", "org"),
    ]
    .into_iter()
    .enumerate()
    {
        fields
            .read_field(
                line,
                name.as_bytes(),
                a.as_bytes().chain(b.as_bytes()),
                FieldIndexing::Allow,
            )
            .unwrap();
    }
    fields
        .read_field(3, b":path", first.chain(last), FieldIndexing::Never)
        .unwrap();
    let head = RequestHead::<Segments<'_>> {
        control: Part::request(fields).unwrap().into_control(None).unwrap(),
        fields: Default::default(),
    };
    let Sum3::V0(target) = head.target() else {
        panic!("expected a standard request")
    };
    assert_eq!(target.path_and_query.indexing, FieldIndexing::Never);
    let input = target.path_and_query.value.as_buf();
    assert!(ptr::eq(*input.first_ref(), first));
    assert!(ptr::eq(*input.last_ref(), last));
}
