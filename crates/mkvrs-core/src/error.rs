//! Error types for EBML, Matroska, and WebM parsing and muxing.

use core::fmt;

/// Error returned by `mkvrs-core` demuxing and muxing operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MkvError {
    /// Input ended before the expected element or field completed.
    UnexpectedEof,
    /// Invalid EBML variable-size integer encoding.
    InvalidVint,
    /// Element size exceeds allowed limits or overflows address arithmetic.
    ElementTooLarge,
    /// EBML container nesting exceeded the configured depth limit.
    MaxDepthExceeded,
    /// Encountered an invalid or unsupported element ID.
    InvalidElementId,
    /// String element contained invalid UTF-8 or non-ASCII bytes.
    InvalidUtf8,
    /// EBML `DocType` is not supported for this operation.
    UnsupportedDocType,
    /// Missing or malformed EBML header or Matroska Segment.
    InvalidHeader,
    /// Malformed block lacing data.
    InvalidLacing,
    /// Invalid or duplicate track definition.
    InvalidTrack,
    /// Packet timestamp cannot be represented cleanly.
    InvalidTimestamp,
    /// Configured anti-OOM or element count limit was exceeded.
    LimitExceeded,
    /// General malformed container structure.
    MalformedData(String),
}

impl fmt::Display for MkvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "unexpected end of input"),
            Self::InvalidVint => write!(f, "invalid EBML VINT encoding"),
            Self::ElementTooLarge => write!(f, "EBML element size too large"),
            Self::MaxDepthExceeded => write!(f, "EBML maximum nesting depth exceeded"),
            Self::InvalidElementId => write!(f, "invalid EBML element ID"),
            Self::InvalidUtf8 => write!(f, "invalid UTF-8 string in EBML element"),
            Self::UnsupportedDocType => write!(f, "unsupported EBML DocType"),
            Self::InvalidHeader => write!(f, "invalid EBML or Matroska header"),
            Self::InvalidLacing => write!(f, "invalid Matroska block lacing"),
            Self::InvalidTrack => write!(f, "invalid or duplicate track definition"),
            Self::InvalidTimestamp => write!(f, "invalid packet timestamp"),
            Self::LimitExceeded => write!(f, "demuxer safety limit exceeded"),
            Self::MalformedData(msg) => write!(f, "malformed Matroska data: {msg}"),
        }
    }
}

impl std::error::Error for MkvError {}
