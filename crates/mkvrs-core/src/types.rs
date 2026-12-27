//! Data types for Matroska and WebM containers, tracks, packets, cues, and tags.

/// EBML document type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocType {
    /// Matroska (`.mkv`, `.mka`, `.mks`).
    Matroska,
    /// WebM (`.webm`).
    WebM,
    /// Any other EBML `DocType` string.
    Other(String),
}

impl DocType {
    /// Parses a `DocType` string into the enum representation.
    pub fn from_name(name: &str) -> Self {
        match name {
            "matroska" => Self::Matroska,
            "webm" => Self::WebM,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Returns the canonical EBML `DocType` string.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Matroska => "matroska",
            Self::WebM => "webm",
            Self::Other(s) => s.as_str(),
        }
    }
}

/// Parsed EBML file header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EbmlHeader {
    /// EBML specification version (default 1).
    pub ebml_version: u64,
    /// Minimum EBML version to read (default 1).
    pub ebml_read_version: u64,
    /// Maximum element ID length in bytes (default 4).
    pub max_id_length: u64,
    /// Maximum element size length in bytes (default 8).
    pub max_size_length: u64,
    /// Document type (`matroska` or `webm`).
    pub doc_type: DocType,
    /// Document type version (default 1).
    pub doc_type_version: u64,
    /// Minimum document type version to read (default 1).
    pub doc_type_read_version: u64,
}

impl Default for EbmlHeader {
    fn default() -> Self {
        Self {
            ebml_version: 1,
            ebml_read_version: 1,
            max_id_length: 4,
            max_size_length: 8,
            doc_type: DocType::Matroska,
            doc_type_version: 4,
            doc_type_read_version: 2,
        }
    }
}

/// Entry inside a `SeekHead` index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeekEntry {
    /// Element ID referenced by this seek entry.
    pub id: u64,
    /// Byte offset relative to the start of the `Segment` payload.
    pub position: u64,
}

/// Segment metadata from `Info`.
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentInfo {
    /// Timestamp scale in nanoseconds (default 1_000_000 = 1 ms).
    pub timecode_scale: u64,
    /// Duration in `timecode_scale` units.
    pub duration: Option<f64>,
    /// Optional segment title.
    pub title: Option<String>,
    /// Muxing application/library string.
    pub muxing_app: Option<String>,
    /// Writing application string.
    pub writing_app: Option<String>,
    /// Production date in nanoseconds since 2001-01-01T00:00:00Z.
    pub date_utc: Option<i64>,
    /// Optional 128-bit segment UID.
    pub segment_uid: Option<Vec<u8>>,
}

impl Default for SegmentInfo {
    fn default() -> Self {
        Self {
            timecode_scale: 1_000_000,
            duration: None,
            title: None,
            muxing_app: None,
            writing_app: None,
            date_utc: None,
            segment_uid: None,
        }
    }
}

impl SegmentInfo {
    /// Returns the duration in nanoseconds, if known.
    pub fn duration_ns(&self) -> Option<f64> {
        self.duration.map(|d| d * (self.timecode_scale as f64))
    }
}

/// Matroska track type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackType {
    /// Video track (1).
    Video,
    /// Audio track (2).
    Audio,
    /// Complex/combined track (3).
    Complex,
    /// Logo track (16).
    Logo,
    /// Subtitle track (17).
    Subtitle,
    /// Buttons track (18).
    Buttons,
    /// Control track (32).
    Control,
    /// Metadata track (33).
    Metadata,
    /// Other/unknown track type.
    Other(u64),
}

impl TrackType {
    /// Converts a raw Matroska track type integer.
    pub fn from_u64(v: u64) -> Self {
        match v {
            1 => Self::Video,
            2 => Self::Audio,
            3 => Self::Complex,
            16 => Self::Logo,
            17 => Self::Subtitle,
            18 => Self::Buttons,
            32 => Self::Control,
            33 => Self::Metadata,
            other => Self::Other(other),
        }
    }

    /// Converts to the raw Matroska track type integer.
    pub fn as_u64(self) -> u64 {
        match self {
            Self::Video => 1,
            Self::Audio => 2,
            Self::Complex => 3,
            Self::Logo => 16,
            Self::Subtitle => 17,
            Self::Buttons => 18,
            Self::Control => 32,
            Self::Metadata => 33,
            Self::Other(v) => v,
        }
    }
}

/// Video-specific track parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoInfo {
    /// Encoded frame width in pixels.
    pub pixel_width: u64,
    /// Encoded frame height in pixels.
    pub pixel_height: u64,
    /// Optional display width.
    pub display_width: Option<u64>,
    /// Optional display height.
    pub display_height: Option<u64>,
    /// Optional alpha mode flag.
    pub alpha_mode: Option<u64>,
}

/// Audio-specific track parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioInfo {
    /// Sampling frequency in Hz (default 8000.0 per spec).
    pub sampling_frequency: f64,
    /// Optional output sampling frequency in Hz.
    pub output_sampling_frequency: Option<f64>,
    /// Number of channels (default 1 per spec).
    pub channels: u64,
    /// Optional bit depth per sample.
    pub bit_depth: Option<u64>,
}

impl Default for AudioInfo {
    fn default() -> Self {
        Self {
            sampling_frequency: 8000.0,
            output_sampling_frequency: None,
            channels: 1,
            bit_depth: None,
        }
    }
}

/// Track definition parsed from or written to `Tracks`.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// 1-based track number used in block headers.
    pub number: u64,
    /// Optional unique track identifier.
    pub uid: Option<u64>,
    /// Track type (video, audio, subtitle, etc.).
    pub track_type: TrackType,
    /// Track enabled flag (default true).
    pub flag_enabled: bool,
    /// Track default flag (default true).
    pub flag_default: bool,
    /// Track forced flag (default false).
    pub flag_forced: bool,
    /// Track lacing flag (default true).
    pub flag_lacing: bool,
    /// Optional default frame duration in nanoseconds.
    pub default_duration: Option<u64>,
    /// Optional human-readable track name.
    pub name: Option<String>,
    /// Optional ISO-639-2 language code.
    pub language: Option<String>,
    /// Codec identifier string (e.g. `V_MPEG4/ISO/AVC`, `A_AAC`, `V_VP9`, `A_OPUS`).
    pub codec_id: String,
    /// Private codec initialization bytes.
    pub codec_private: Vec<u8>,
    /// Optional human-readable codec name.
    pub codec_name: Option<String>,
    /// Optional codec delay in nanoseconds.
    pub codec_delay: Option<u64>,
    /// Optional seek pre-roll in nanoseconds.
    pub seek_pre_roll: Option<u64>,
    /// Video settings if `track_type == Video`.
    pub video: Option<VideoInfo>,
    /// Audio settings if `track_type == Audio`.
    pub audio: Option<AudioInfo>,
}

impl Track {
    /// Creates a new track with spec defaults.
    pub fn new(number: u64, track_type: TrackType, codec_id: impl Into<String>) -> Self {
        Self {
            number,
            uid: Some(number),
            track_type,
            flag_enabled: true,
            flag_default: true,
            flag_forced: false,
            flag_lacing: true,
            default_duration: None,
            name: None,
            language: None,
            codec_id: codec_id.into(),
            codec_private: Vec::new(),
            codec_name: None,
            codec_delay: None,
            seek_pre_roll: None,
            video: None,
            audio: None,
        }
    }
}

/// Block lacing mode encoded in SimpleBlock / Block flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lacing {
    /// No lacing (single frame per block).
    None,
    /// Xiph lacing (0xFF continuation bytes).
    Xiph,
    /// Fixed-size lacing (equal frame sizes).
    Fixed,
    /// EBML lacing (first size unsigned VINT, subsequent signed delta VINTs).
    Ebml,
}

/// Demuxed or to-be-muxed media packet (one frame after de-lacing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    /// Track number this packet belongs to.
    pub track_number: u64,
    /// Presentation timestamp in nanoseconds.
    pub timestamp_ns: i64,
    /// Relative timestamp inside the enclosing Cluster.
    pub relative_timestamp: i16,
    /// Optional duration in nanoseconds (from `BlockDuration`).
    pub duration_ns: Option<u64>,
    /// Keyframe flag.
    pub is_keyframe: bool,
    /// Discardable flag (`SimpleBlock` bit 0).
    pub is_discardable: bool,
    /// Invisible flag (`SimpleBlock` / `Block` bit 3).
    pub is_invisible: bool,
    /// Lacing mode of the source block.
    pub lacing: Lacing,
    /// Raw compressed frame payload.
    pub data: Vec<u8>,
}

/// Track position inside a `CuePoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CueTrackPosition {
    /// Track number.
    pub track: u64,
    /// Byte offset of the Cluster relative to Segment payload start.
    pub cluster_position: u64,
    /// Optional byte offset of the block relative to Cluster payload start.
    pub relative_position: Option<u64>,
}

/// Seek index entry from `Cues`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuePoint {
    /// Cue timestamp in `TimecodeScale` units.
    pub time: u64,
    /// Track positions for this timestamp.
    pub track_positions: Vec<CueTrackPosition>,
}

/// Single key/value tag entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleTag {
    /// Tag name/key.
    pub name: String,
    /// Tag UTF-8 string value.
    pub value: String,
    /// Optional language code.
    pub language: Option<String>,
}

/// Tag container with optional target metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// Optional numeric target type value.
    pub target_type_value: Option<u64>,
    /// Optional string target type.
    pub target_type: Option<String>,
    /// Key/value tag entries.
    pub entries: Vec<SimpleTag>,
}

/// Complete demuxed Matroska or WebM container.
#[derive(Debug, Clone, PartialEq)]
pub struct MatroskaFile {
    /// Parsed EBML header.
    pub header: EbmlHeader,
    /// SeekHead index entries.
    pub seek_head: Vec<SeekEntry>,
    /// Segment metadata info.
    pub info: SegmentInfo,
    /// Track definitions.
    pub tracks: Vec<Track>,
    /// Demuxed media packets (already de-laced into individual frames).
    pub packets: Vec<Packet>,
    /// Cue seek points.
    pub cues: Vec<CuePoint>,
    /// Container tags.
    pub tags: Vec<Tag>,
}

/// Hardening limits enforced during demuxing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemuxLimits {
    /// Maximum EBML container nesting depth.
    pub max_depth: usize,
    /// Maximum allowed single element payload size in bytes.
    pub max_element_size: u64,
    /// Maximum total packets emitted.
    pub max_packets: usize,
    /// Maximum frames permitted inside a single laced block.
    pub max_laced_frames: usize,
    /// Maximum track entries permitted.
    pub max_tracks: usize,
    /// Maximum total EBML elements visited (guards against 0-size loops).
    pub max_elements: usize,
}

impl Default for DemuxLimits {
    fn default() -> Self {
        Self {
            max_depth: 16,
            max_element_size: 256 * 1024 * 1024,
            max_packets: 10_000_000,
            max_laced_frames: 256,
            max_tracks: 1024,
            max_elements: 2_000_000,
        }
    }
}

/// Flat EBML tree node emitted by `inspect_ebml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EbmlNode {
    /// Nesting depth (0 = top level).
    pub depth: usize,
    /// Byte offset in the input buffer.
    pub offset: usize,
    /// Element ID (including marker bit).
    pub id: u64,
    /// Human-readable element name.
    pub name: &'static str,
    /// Payload size, or `None` if unknown size.
    pub size: Option<u64>,
    /// Total header length in bytes.
    pub header_len: usize,
}
