//! Complete capsules and type conversions (RFC 9297 §3.2).

use crate::{CapsuleHeader, CapsuleType};
use core::fmt;
use nitori_call::{DirectAccess, IntoReceiverAccess, ProvideAccess};
use nitori_codec::{Widen, staged::MapIo};
use nitori_io::{AtEnd, ExactLen, ExactLenExt as _, KnownLen, Value};
use sakuya_var_int::{OutOfRangeError, VarInt, VarIntField};
use snafu::{ResultExt as _, Snafu};

mod decode;
mod encode;
mod sink;
pub use decode::{CapsulePayload, DecodeCapsuleError, DecodeWholeCapsuleError};
pub use encode::{CapsuleOutput, EncodeCapsuleError, ShortCapsulePayloadError};
pub use sink::{CapsulePayloadSink, CapsuleSink, CapsuleSinkView};

/// One capsule (RFC 9297 §3.2), with a type `T`, a payload `P` and separate
/// metadata `M` on its type and length.
///
/// Use [`CapsuleType`] to accept every type. A protocol can substitute an
/// enum that converts to and from the same [`VarInt`]. Identifying a type
/// need not read any of its payload. A [`CapsulePayload`] gives the caller
/// the source bounded to this value, while a decoder for a complete `P`
/// must consume exactly the value's declared length.
///
/// [`new`](Self::new) and [`new_async`](Self::new_async) measure the payload.
/// To forward a capsule, keep the original header and supply a payload
/// that encodes to the same number of bytes. Encoding always limits writes
/// to the declared length and checks that the payload filled it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Capsule<T, P, M = ()> {
    /// The original type and length fields, including widths and metadata.
    pub header: CapsuleHeader<M, T>,
    /// The value of this capsule.
    pub payload: P,
}

impl<T: Copy + Into<VarInt> + TryFrom<VarInt>, P> Capsule<T, P> {
    /// Constructs a capsule at the shortest widths from a known payload length.
    ///
    /// # Errors
    ///
    /// Returns [`NewCapsuleError::TooLong`] if the length does not fit.
    pub fn new(capsule_type: T, payload: P) -> Result<Self, NewCapsuleError<!>>
    where
        P: KnownLen<Length: Widen<u64>>,
    {
        let length = payload.known_len().widen();
        Self::measured(capsule_type, payload, length)
    }

    /// Constructs a capsule at the shortest widths after asking the payload
    /// for its exact remaining length.
    ///
    /// # Errors
    ///
    /// Returns [`NewCapsuleError`] if the length query fails or the length
    /// does not fit.
    pub async fn new_async(
        capsule_type: T,
        mut payload: P,
    ) -> Result<Self, NewCapsuleError<<P::AccessFamily as AtEnd>::RemainderError>>
    where
        P: ProvideAccess<AccessFamily: ExactLen<Length: Widen<u64>>>,
    {
        let length = payload
            .remaining_len()
            .await
            .context(new_capsule_error::LengthSnafu)?
            .widen();
        Self::measured(capsule_type, payload, length)
    }

    fn measured<E>(capsule_type: T, payload: P, length: u64) -> Result<Self, NewCapsuleError<E>> {
        let length = VarInt::new(length).context(new_capsule_error::TooLongSnafu)?;
        Ok(Self {
            header: CapsuleHeader::new(capsule_type, length),
            payload,
        })
    }
}

/// Why the length of a payload could not be used for a new capsule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Snafu)]
#[snafu(module)]
pub enum NewCapsuleError<E> {
    /// The payload could not determine how many bytes remain.
    #[snafu(display("could not determine the capsule payload length"))]
    Length {
        /// Why the query failed.
        source: E,
    },
    /// The payload length exceeds the largest variable-length integer.
    #[snafu(display("capsule payload length exceeds the wire limit"))]
    TooLong {
        /// The length outside the range.
        source: OutOfRangeError,
    },
}

impl<T, P, M> Capsule<T, P, M> {
    /// Replaces the payload, preserving both original header fields.
    pub fn map_payload<Q>(self, map: impl FnOnce(P) -> Q) -> Capsule<T, Q, M> {
        Capsule {
            header: self.header,
            payload: map(self.payload),
        }
    }

    /// Tries another representation of the same type, without touching the
    /// payload, the widths or the metadata.
    ///
    /// # Errors
    ///
    /// Returns the original capsule if the target type cannot represent the
    /// same wire value.
    pub fn try_into_type<U>(
        self,
    ) -> Result<Capsule<U, P, M>, ChangeCapsuleTypeError<Self, U::Error>>
    where
        T: Copy + Into<VarInt>,
        U: Copy + Into<VarInt> + TryFrom<VarInt>,
    {
        match self.header.try_into_type() {
            Ok(header) => Ok(Capsule {
                header,
                payload: self.payload,
            }),
            Err(ChangeCapsuleTypeError { original, source }) => Err(ChangeCapsuleTypeError {
                original: Self {
                    header: original,
                    payload: self.payload,
                },
                source,
            }),
        }
    }
}

impl<M, T: Copy + Into<VarInt>> CapsuleHeader<M, T> {
    /// Changes the type field to `U` if it represents the very same number.
    ///
    /// # Errors
    ///
    /// Returns the unchanged header on failure.
    pub fn try_into_type<U>(
        self,
    ) -> Result<CapsuleHeader<M, U>, ChangeCapsuleTypeError<Self, U::Error>>
    where
        U: Copy + Into<VarInt> + TryFrom<VarInt>,
    {
        let field = self.capsule_type.value;
        let value = field.get().into();
        let kind = match U::try_from(value) {
            Ok(kind) => kind,
            Err(source) => {
                return Err(ChangeCapsuleTypeError {
                    original: self,
                    source: CapsuleTypeError::Unrecognized {
                        capsule_type: value.into(),
                        source,
                    },
                });
            }
        };
        // A user-supplied conversion can succeed but canonicalize two
        // distinct numbers to the same enum variant. Never change the wire.
        let converted = VarIntField::new(kind, field.width());
        let actual = match converted {
            Ok(typed) if typed.to_var_int() == value => {
                return Ok(CapsuleHeader {
                    capsule_type: Value {
                        value: typed,
                        metadata: self.capsule_type.metadata,
                    },
                    length: self.length,
                });
            }
            Ok(typed) => typed.to_var_int(),
            Err(error) => error.value(),
        };
        Err(ChangeCapsuleTypeError {
            original: self,
            source: CapsuleTypeError::Changed {
                expected: value.into(),
                actual: actual.into(),
            },
        })
    }
}

/// A failed change of a capsule's type representation.
#[derive(Snafu)]
#[snafu(display("could not convert the capsule type"))]
pub struct ChangeCapsuleTypeError<C, E> {
    /// The original header or whole capsule, still usable.
    pub original: C,
    /// Why the type could not be converted.
    pub source: CapsuleTypeError<E>,
}

impl<C, E: fmt::Debug> fmt::Debug for ChangeCapsuleTypeError<C, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangeCapsuleTypeError")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// Why the chosen type could not represent a capsule's wire value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Snafu)]
#[snafu(module)]
pub enum CapsuleTypeError<E> {
    /// The chosen type did not accept this value.
    #[snafu(display("unrecognized capsule type {capsule_type}"))]
    Unrecognized {
        /// The original number.
        capsule_type: CapsuleType,
        /// The failed conversion.
        source: E,
    },
    /// The converted type would encode to a different number.
    #[snafu(display("capsule type {expected} would become {actual}"))]
    Changed {
        /// The original number.
        expected: CapsuleType,
        /// The number supplied by the conversion.
        actual: CapsuleType,
    },
}

impl<T, P: MapIo, M> MapIo for Capsule<T, P, M> {
    type Io = P::Io;
    type With<U> = Capsule<T, P::With<U>, M>;

    fn map_io<U>(self, f: impl FnOnce(Self::Io) -> U) -> Self::With<U> {
        self.map_payload(|payload| payload.map_io(f))
    }
}

impl<T, P, M> KnownLen for Capsule<T, P, M> {
    type Length = u64;

    fn known_len(&self) -> u64 {
        let header =
            self.header.capsule_type.value.encoded_len() + self.header.length.value.encoded_len();
        // A length of at most 2^62 - 1 plus at most 16 header bytes fits.
        Widen::<u64>::widen(header) + self.header.length().get()
    }
}

impl<T, P, M> IntoReceiverAccess for Capsule<T, P, M>
where
    Self: Unpin,
{
    type Access = DirectAccess<Self>;

    fn into_receiver_access(self) -> Self::Access {
        DirectAccess(self)
    }
}
