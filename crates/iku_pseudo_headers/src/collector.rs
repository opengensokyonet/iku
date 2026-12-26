//! Flat pseudo-header slots and collection of complete field lines.

use super::{PseudoHeader, PseudoHeaderKind};
use bytes::Bytes;
use core::{
    error::Error,
    fmt::{self, Debug, Display},
    marker::PhantomData,
    pin::Pin,
};
use iku_semantics::field::{FieldIndexing, WithIndexing};
use nitori_bytes::AsBuf;
use nitori_call::{Direct, DirectView, ReceiverSlot};
use nitori_codec::{DecodeFrom, host::DecodeHostExt as _};
use nitori_hetero::{
    list::{self, FullList, List, Lookup},
    sum::{self, FullSum, Sum, for_sum_shapes},
};
use snafu::{IntoError, Snafu};

/// Selects the storage for a pseudo-header field.
pub trait StorageFor<F: PseudoHeader> {
    /// Byte storage used by this field's value type.
    type Data: AsBuf;
}

/// Uses the same storage type for every pseudo-header field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Uniform<D>(PhantomData<fn() -> D>);

impl<F: PseudoHeader, D: AsBuf> StorageFor<F> for Uniform<D> {
    type Data = D;
}

pub(crate) type Data<F, S> = <S as StorageFor<F>>::Data;
type Value<F, S> = <F as PseudoHeader>::Value<Data<F, S>>;
pub(crate) type Cell<F, S> = Slot<F, Data<F, S>>;

/// A slot for one pseudo-header marker in a flat list.
#[doc(hidden)]
pub struct Slot<F: PseudoHeader, D: AsBuf> {
    state: SlotState<F::Value<D>>,
}

enum SlotState<T> {
    Unseen,
    Present(WithIndexing<T>),
    // Taking a field must not allow a second occurrence in the section.
    Taken,
}

impl<F: PseudoHeader, D: AsBuf> Slot<F, D> {
    fn empty() -> Self {
        Self {
            state: SlotState::Unseen,
        }
    }

    fn get(&self) -> Option<&WithIndexing<F::Value<D>>> {
        match &self.state {
            SlotState::Present(value) => Some(value),
            SlotState::Unseen | SlotState::Taken => None,
        }
    }

    fn take(&mut self) -> Option<WithIndexing<F::Value<D>>> {
        match core::mem::replace(&mut self.state, SlotState::Taken) {
            SlotState::Present(value) => Some(value),
            empty => {
                self.state = empty;
                None
            }
        }
    }

    fn read<V, E, Errors>(
        &mut self,
        field: FieldLine<'_, V>,
        kind: PseudoHeaderKind,
        project: impl FnOnce(E) -> Errors,
    ) -> Result<(), ReadPseudoHeaderError<Errors>>
    where
        D: From<V> + Unpin,
        F::Value<D>: for<'a> DecodeFrom<ReceiverSlot<'a, Direct<D>>, Error = E>,
        Errors: ValueErrorSum + Debug + 'static,
    {
        let line = field.line;
        let name = F::NAME;
        if F::KIND != kind {
            return WrongKindSnafu {
                line,
                name,
                kind: F::KIND,
                expected: kind,
            }
            .fail();
        }
        if !matches!(self.state, SlotState::Unseen) {
            return DuplicateSnafu { line, name }.fail();
        }
        let mut input = D::from(field.value);
        // A DirectView of the in-memory value always lends its receiver.
        let mut host = DirectView(Pin::new(&mut input));
        let value = host.sync_decode_unpin::<F::Value<D>>().map_err(|error| {
            InvalidValueSnafu { line, name }.into_error(PseudoHeaderValueError(project(error)))
        })?;
        self.state = SlotState::Present(WithIndexing {
            value,
            indexing: field.indexing,
        });
        Ok(())
    }
}

/// The slot layout for a list of pseudo-header marker types.
pub trait PseudoHeaderList<S>: List {
    /// The list with each marker replaced by its typed slot.
    type Slots: List;

    #[doc(hidden)]
    const NAMES: &'static Names;

    #[doc(hidden)]
    fn empty() -> Self::Slots;
}

/// Decoding support for a pseudo-header list and one source value type.
///
/// The slot storage types determine how the complete source value is
/// converted for each field.
pub trait ReadPseudoHeaderList<S, V>: PseudoHeaderList<S> {
    /// The value errors in field list order, as a flat sum.
    type ValueErrors: Sum + ValueErrorSum + Debug + 'static;

    #[doc(hidden)]
    fn read(
        slots: &mut Self::Slots,
        field: FieldLine<'_, V>,
        kind: PseudoHeaderKind,
    ) -> Result<(), ReadPseudoHeaderError<Self::ValueErrors>>;
}

/// Collects individually validated pseudo-headers of one message direction.
///
/// `F` is a flat list of pseudo-header markers. `S` selects the storage
/// for each field, with [`Uniform<Bytes>`](Uniform) as the default.
pub struct PseudoHeaderCollector<F: PseudoHeaderList<S>, S = Uniform<Bytes>> {
    slots: F::Slots,
    kind: PseudoHeaderKind,
    storage: PhantomData<fn() -> S>,
}

impl<F: PseudoHeaderList<S>, S> PseudoHeaderCollector<F, S> {
    /// Creates empty slots for the given message direction.
    ///
    /// # Errors
    ///
    /// Returns the repeated name if two markers claim the same wire name.
    pub fn new(kind: PseudoHeaderKind) -> Result<Self, DuplicatePseudoHeaderNameError> {
        if let Some(name) = const { F::NAMES.duplicate() } {
            return Err(DuplicatePseudoHeaderNameError { name });
        }
        Ok(Self {
            slots: F::empty(),
            kind,
            storage: PhantomData,
        })
    }

    /// Borrows the field's value and indexing policy if present.
    ///
    /// The position `I` is inferred from the field marker.
    pub fn get<'a, P: PseudoHeader, I>(&'a self) -> Option<&'a WithIndexing<Value<P, S>>>
    where
        S: StorageFor<P>,
        Cell<P, S>: 'a,
        F::Slots: Lookup<Cell<P, S>, I>,
    {
        self.slots.get().get()
    }

    /// Takes the field's value and indexing policy, retaining the duplicate check.
    ///
    /// The position `I` is inferred from the field marker.
    pub fn take<P: PseudoHeader, I>(&mut self) -> Option<WithIndexing<Value<P, S>>>
    where
        S: StorageFor<P>,
        F::Slots: Lookup<Cell<P, S>, I>,
    {
        self.slots.get_mut().take()
    }

    /// Collects one complete pseudo-header field value and its indexing policy.
    ///
    /// The caller supplies the line number in the enclosing field section.
    /// Each slot must support the same input type via `From<V>` and its
    /// storage must be `Unpin`. Only the matching slot performs the conversion,
    /// after checking the name, direction and repetition. The built-in
    /// decoders also require `Default` on the storage to replace the value
    /// taken from the receiver, even on a syntax error.
    ///
    /// # Panics
    ///
    /// Custom decoders must complete synchronously on the in-memory
    /// receiver. Returning `Pending` panics in the synchronous codec host.
    ///
    /// # Errors
    ///
    /// Returns an error if the name is unknown, the field belongs to the
    /// other direction, it was already collected, or its value is invalid.
    pub fn read_field<V>(
        &mut self,
        line: usize,
        name: &[u8],
        value: V,
        indexing: FieldIndexing,
    ) -> Result<(), ReadPseudoHeaderError<F::ValueErrors>>
    where
        F: ReadPseudoHeaderList<S, V>,
    {
        F::read(
            &mut self.slots,
            FieldLine {
                line,
                name,
                value,
                indexing,
            },
            self.kind,
        )
    }
}

/// Several pseudo-header markers claim the same wire name.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Snafu)]
#[snafu(display("pseudo-header name {name:?} is declared more than once"))]
pub struct DuplicatePseudoHeaderNameError {
    /// The repeated wire name.
    pub name: &'static [u8],
}

/// A field line could not be added to a pseudo-header collector.
#[derive(Debug, Snafu)]
pub enum ReadPseudoHeaderError<E> {
    /// No field in the selected list claims the name.
    #[snafu(display("unknown pseudo-header {name:?} at line {line}"))]
    Unknown {
        /// The position of the field line supplied by the caller.
        line: usize,
        /// The wire name.
        name: Bytes,
    },
    /// The field is defined for the other message direction.
    #[snafu(display("pseudo-header {name:?} at line {line} is {kind:?}, expected {expected:?}"))]
    WrongKind {
        /// The position of the field line supplied by the caller.
        line: usize,
        /// The wire name.
        name: &'static [u8],
        /// The direction allowed for the pseudo-header.
        kind: PseudoHeaderKind,
        /// The collector's message direction.
        expected: PseudoHeaderKind,
    },
    /// The field was already collected in this section.
    #[snafu(display("duplicate pseudo-header {name:?} at line {line}"))]
    Duplicate {
        /// The position of the field line supplied by the caller.
        line: usize,
        /// The repeated wire name.
        name: &'static [u8],
    },
    /// The complete wire value failed to decode.
    #[snafu(display("invalid value for pseudo-header {name:?} at line {line}"))]
    InvalidValue {
        /// The position of the field line supplied by the caller.
        line: usize,
        /// The wire name.
        name: &'static [u8],
        /// The field decoder's error, in its position in the typed sum.
        source: PseudoHeaderValueError<E>,
    },
}

impl<E> ReadPseudoHeaderError<E> {
    /// The position of the field line supplied by the caller.
    pub fn line(&self) -> usize {
        match self {
            Self::Unknown { line, .. }
            | Self::WrongKind { line, .. }
            | Self::Duplicate { line, .. }
            | Self::InvalidValue { line, .. } => *line,
        }
    }

    fn map_value_errors<T>(self, map: impl FnOnce(E) -> T) -> ReadPseudoHeaderError<T> {
        match self {
            Self::Unknown { line, name } => ReadPseudoHeaderError::Unknown { line, name },
            Self::WrongKind {
                line,
                name,
                kind,
                expected,
            } => ReadPseudoHeaderError::WrongKind {
                line,
                name,
                kind,
                expected,
            },
            Self::Duplicate { line, name } => ReadPseudoHeaderError::Duplicate { line, name },
            Self::InvalidValue { line, name, source } => ReadPseudoHeaderError::InvalidValue {
                line,
                name,
                source: PseudoHeaderValueError(map(source.0)),
            },
        }
    }
}

/// The value decoder error at the active alternative of a typed sum.
#[derive(Debug)]
pub struct PseudoHeaderValueError<E>(E);

impl<E> PseudoHeaderValueError<E> {
    /// Borrows the typed sum of decoder errors.
    pub fn as_sum(&self) -> &E {
        &self.0
    }

    /// Takes the typed sum of decoder errors.
    pub fn into_sum(self) -> E {
        self.0
    }
}

/// The source error of a typed sum, used for the standard error chain.
#[doc(hidden)]
pub trait ValueErrorSum {
    fn active_error(&self) -> &(dyn Error + 'static);
}

macro_rules! value_error_sum {
    (empty $sum:path) => {
        impl ValueErrorSum for $sum {
            fn active_error(&self) -> &(dyn Error + 'static) {
                match *self {}
            }
        }
    };
    (segment $krate:ident::sum::$sum:ident; $R:ident $next:ident;
        $(($E:ident $error:ident $variant:ident))+
    ) => {
        impl<$($E: Error + 'static,)+ $R: FullSum + ValueErrorSum> ValueErrorSum
            for $krate::sum::$sum<$($E,)+ $R>
        {
            fn active_error(&self) -> &(dyn Error + 'static) {
                match self {
                    $(Self::$variant($error) => $error,)+
                    Self::$next(tail) => tail.active_error(),
                }
            }
        }
    };
}

for_sum_shapes!(value_error_sum);

impl<E: ValueErrorSum> Display for PseudoHeaderValueError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Display::fmt(self.0.active_error(), f)
    }
}

impl<E: ValueErrorSum + Debug> Error for PseudoHeaderValueError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.0.active_error().source()
    }
}

/// Wire names carried by a list of pseudo-header marker types.
#[doc(hidden)]
pub struct Names(Option<(&'static [u8], &'static Names)>);

impl Names {
    const fn duplicate(&self) -> Option<&'static [u8]> {
        let mut names = self;
        while let Some((name, rest)) = names.0 {
            let mut later = rest;
            while let Some((other, tail)) = later.0 {
                if same_name(name, other) {
                    return Some(name);
                }
                later = tail;
            }
            names = rest;
        }
        None
    }
}

const fn same_name(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

macro_rules! names {
    ($tail:expr;) => { $tail };
    ($tail:expr; $name:expr, $($rest:expr,)*) => {
        const { &Names(Some(($name, names!($tail; $($rest,)*)))) }
    };
}

/// One complete pseudo-header line and its compression metadata.
#[doc(hidden)]
pub struct FieldLine<'a, V> {
    line: usize,
    name: &'a [u8],
    value: V,
    indexing: FieldIndexing,
}

impl<S> PseudoHeaderList<S> for list::List0 {
    type Slots = list::List0;

    const NAMES: &'static Names = &Names(None);

    fn empty() -> Self::Slots {
        list::List0
    }
}

impl<S, V> ReadPseudoHeaderList<S, V> for list::List0 {
    type ValueErrors = sum::Sum0;

    fn read(
        _slots: &mut Self::Slots,
        field: FieldLine<'_, V>,
        _kind: PseudoHeaderKind,
    ) -> Result<(), ReadPseudoHeaderError<Self::ValueErrors>> {
        UnknownSnafu {
            line: field.line,
            name: Bytes::copy_from_slice(field.name),
        }
        .fail()
    }
}

// Project each list segment to slots and an error sum of the same width.
macro_rules! pseudo_header_segment {
    ($list:ident, $sum:ident; $(($F:ident $slot:ident $E:ident $variant:ident))+) => {
        impl<S, $($F: PseudoHeader,)+ R> PseudoHeaderList<S> for list::$list<$($F,)+ R>
        where
            S: $(StorageFor<$F> +)+ Sized,
            R: FullList + PseudoHeaderList<S, Slots: FullList>,
        {
            type Slots = list::$list<$(Cell<$F, S>,)+ R::Slots>;

            const NAMES: &'static Names = names!(R::NAMES; $($F::NAME,)+);

            fn empty() -> Self::Slots {
                list::$list($(Cell::<$F, S>::empty(),)+ R::empty())
            }
        }

        impl<S, V, $($F: PseudoHeader, $E,)+ R> ReadPseudoHeaderList<S, V> for list::$list<$($F,)+ R>
        where
            S: $(StorageFor<$F> +)+ Sized,
            $(
                Data<$F, S>: From<V> + Unpin,
                Value<$F, S>: for<'a> DecodeFrom<ReceiverSlot<'a, Direct<Data<$F, S>>>, Error = $E>,
                $E: Error + 'static,
            )+
            R: FullList + ReadPseudoHeaderList<S, V, Slots: FullList, ValueErrors: FullSum>,
        {
            type ValueErrors = sum::$sum<$($E,)+ R::ValueErrors>;

            fn read(
                slots: &mut Self::Slots,
                field: FieldLine<'_, V>,
                kind: PseudoHeaderKind,
            ) -> Result<(), ReadPseudoHeaderError<Self::ValueErrors>> {
                let list::$list($($slot,)+ tail) = slots;
                $(
                    if field.name == $F::NAME {
                        return $slot.read(field, kind, sum::$sum::$variant);
                    }
                )+
                R::read(tail, field, kind)
                    .map_err(|error| error.map_value_errors(sum::$sum::Next))
            }
        }
    };
}

pseudo_header_segment!(List1, Sum1; (A a EA V0));
pseudo_header_segment!(List2, Sum2; (A a EA V0) (B b EB V1));
pseudo_header_segment!(List3, Sum3; (A a EA V0) (B b EB V1) (C c EC V2));
pseudo_header_segment!(List4, Sum4; (A a EA V0) (B b EB V1) (C c EC V2) (D d ED V3));
pseudo_header_segment!(List5, Sum5; (A a EA V0) (B b EB V1) (C c EC V2) (D d ED V3) (E e EE V4));
pseudo_header_segment!(List6, Sum6; (A a EA V0) (B b EB V1) (C c EC V2) (D d ED V3) (E e EE V4) (F f EF V5));
pseudo_header_segment!(List7, Sum7; (A a EA V0) (B b EB V1) (C c EC V2) (D d ED V3) (E e EE V4) (F f EF V5) (G g EG V6));
