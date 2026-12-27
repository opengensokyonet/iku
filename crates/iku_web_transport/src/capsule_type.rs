//! The capsule types that WebTransport registers.

use iku_capsule::CapsuleType;
use nitori_tlv::UnclaimedTypeError;
use sakuya_var_int::VarInt;

/// A capsule type that WebTransport registers in the "HTTP Capsule Types"
/// registry: the union of what WebTransport over HTTP/3
/// (draft-ietf-webtrans-http3-17 §9.6) and over HTTP/2
/// (draft-ietf-webtrans-http2-16 §11.4) register.
///
/// A type that comes in pairs, one code point for each of two cases, has a
/// variant for each code point. The DATAGRAM capsule (RFC 9297 §3.5), which
/// WebTransport over HTTP/2 uses, is not registered by WebTransport; it is
/// [`CapsuleType::DATAGRAM`].
///
/// This only names the types. Which of them a session handles is for the
/// session; the recipient of a capsule that it does not handle drops it, or
/// forwards it unmodified if it is an intermediary (RFC 9297 §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WebTransportCapsuleType {
    /// WT_CLOSE_SESSION (0x2843, HTTP/3 §6; HTTP/2 §6.12): see
    /// [`CloseSession`](crate::CloseSession).
    CloseSession,
    /// WT_DRAIN_SESSION (0x78ae, HTTP/3 §4.7; HTTP/2 §6.13): see
    /// [`DrainSession`](crate::DrainSession).
    DrainSession,
    /// PADDING (0x190B4D38, HTTP/2 §6.1): zero bytes without meaning.
    Padding,
    /// WT_RESET_STREAM (0x190B4D39, HTTP/2 §6.2).
    ResetStream,
    /// WT_STOP_SENDING (0x190B4D3A, HTTP/2 §6.3).
    StopSending,
    /// WT_STREAM with FIN set (0x190B4D3B, HTTP/2 §6.4): the last data of a
    /// stream.
    StreamFin,
    /// WT_STREAM with FIN clear (0x190B4D3C, HTTP/2 §6.4).
    Stream,
    /// WT_MAX_DATA (0x190B4D3D, HTTP/3 §5.6.4): see
    /// [`MaxData`](crate::MaxData).
    MaxData,
    /// WT_MAX_STREAM_DATA (0x190B4D3E, HTTP/2 §6.6).
    MaxStreamData,
    /// WT_MAX_STREAMS for bidirectional streams (0x190B4D3F, HTTP/3 §5.6.2):
    /// see [`MaxStreams`](crate::MaxStreams).
    MaxStreamsBidirectional,
    /// WT_MAX_STREAMS for unidirectional streams (0x190B4D40, HTTP/3 §5.6.2):
    /// see [`MaxStreams`](crate::MaxStreams).
    MaxStreamsUnidirectional,
    /// WT_DATA_BLOCKED (0x190B4D41, HTTP/3 §5.6.5): see
    /// [`DataBlocked`](crate::DataBlocked).
    DataBlocked,
    /// WT_STREAM_DATA_BLOCKED (0x190B4D42, HTTP/2 §6.9).
    StreamDataBlocked,
    /// WT_STREAMS_BLOCKED for bidirectional streams (0x190B4D43, HTTP/3
    /// §5.6.3): see [`StreamsBlocked`](crate::StreamsBlocked).
    StreamsBlockedBidirectional,
    /// WT_STREAMS_BLOCKED for unidirectional streams (0x190B4D44, HTTP/3
    /// §5.6.3): see [`StreamsBlocked`](crate::StreamsBlocked).
    StreamsBlockedUnidirectional,
}

impl WebTransportCapsuleType {
    /// Every type, in the order of its code point.
    pub const ALL: [Self; 15] = [
        Self::CloseSession,
        Self::DrainSession,
        Self::Padding,
        Self::ResetStream,
        Self::StopSending,
        Self::StreamFin,
        Self::Stream,
        Self::MaxData,
        Self::MaxStreamData,
        Self::MaxStreamsBidirectional,
        Self::MaxStreamsUnidirectional,
        Self::DataBlocked,
        Self::StreamDataBlocked,
        Self::StreamsBlockedBidirectional,
        Self::StreamsBlockedUnidirectional,
    ];

    /// The registered type that `capsule_type` is; `None` if WebTransport
    /// does not register it.
    pub const fn from_capsule_type(capsule_type: CapsuleType) -> Option<Self> {
        Some(match capsule_type.get().get() {
            0x2843 => Self::CloseSession,
            0x78ae => Self::DrainSession,
            0x190B_4D38 => Self::Padding,
            0x190B_4D39 => Self::ResetStream,
            0x190B_4D3A => Self::StopSending,
            0x190B_4D3B => Self::StreamFin,
            0x190B_4D3C => Self::Stream,
            0x190B_4D3D => Self::MaxData,
            0x190B_4D3E => Self::MaxStreamData,
            0x190B_4D3F => Self::MaxStreamsBidirectional,
            0x190B_4D40 => Self::MaxStreamsUnidirectional,
            0x190B_4D41 => Self::DataBlocked,
            0x190B_4D42 => Self::StreamDataBlocked,
            0x190B_4D43 => Self::StreamsBlockedBidirectional,
            0x190B_4D44 => Self::StreamsBlockedUnidirectional,
            _ => return None,
        })
    }

    /// The capsule type with this code point.
    pub const fn capsule_type(self) -> CapsuleType {
        let code_point = match self {
            Self::CloseSession => 0x2843,
            Self::DrainSession => 0x78ae,
            Self::Padding => 0x190B_4D38,
            Self::ResetStream => 0x190B_4D39,
            Self::StopSending => 0x190B_4D3A,
            Self::StreamFin => 0x190B_4D3B,
            Self::Stream => 0x190B_4D3C,
            Self::MaxData => 0x190B_4D3D,
            Self::MaxStreamData => 0x190B_4D3E,
            Self::MaxStreamsBidirectional => 0x190B_4D3F,
            Self::MaxStreamsUnidirectional => 0x190B_4D40,
            Self::DataBlocked => 0x190B_4D41,
            Self::StreamDataBlocked => 0x190B_4D42,
            Self::StreamsBlockedBidirectional => 0x190B_4D43,
            Self::StreamsBlockedUnidirectional => 0x190B_4D44,
        };
        CapsuleType::new(VarInt::from_u32(code_point))
    }
}

impl From<WebTransportCapsuleType> for CapsuleType {
    fn from(capsule_type: WebTransportCapsuleType) -> Self {
        capsule_type.capsule_type()
    }
}

impl From<WebTransportCapsuleType> for VarInt {
    fn from(kind: WebTransportCapsuleType) -> Self {
        kind.capsule_type().get()
    }
}

impl TryFrom<VarInt> for WebTransportCapsuleType {
    type Error = UnclaimedTypeError<VarInt>;

    fn try_from(raw: VarInt) -> Result<Self, Self::Error> {
        Self::from_capsule_type(raw.into()).ok_or(UnclaimedTypeError { raw })
    }
}

#[cfg(test)]
mod tests;
