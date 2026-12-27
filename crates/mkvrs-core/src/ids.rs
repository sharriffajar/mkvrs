//! Standard EBML, Matroska, and WebM element ID constants.

// EBML Header
/// EBML header master element.
pub const EBML: u64 = 0x1A45_DFA3;
/// EBML specification version used to create the file.
pub const EBML_VERSION: u64 = 0x4286;
/// Minimum EBML version required to read the file.
pub const EBML_READ_VERSION: u64 = 0x42F7;
/// Maximum length in bytes of EBML element IDs.
pub const EBML_MAX_ID_LENGTH: u64 = 0x42F2;
/// Maximum length in bytes of EBML element sizes.
pub const EBML_MAX_SIZE_LENGTH: u64 = 0x42F3;
/// Document type identifier (e.g. `matroska` or `webm`).
pub const DOC_TYPE: u64 = 0x4282;
/// Document type version.
pub const DOC_TYPE_VERSION: u64 = 0x4287;
/// Minimum document type version required to read the file.
pub const DOC_TYPE_READ_VERSION: u64 = 0x4285;

// Global Elements
/// Padding/void element to skip.
pub const VOID: u64 = 0xEC;
/// CRC-32 checksum element.
pub const CRC32: u64 = 0xBF;

// Segment
/// Top-level Matroska Segment master element.
pub const SEGMENT: u64 = 0x1853_8067;

// SeekHead
/// Meta seek information master element.
pub const SEEK_HEAD: u64 = 0x114D_9B74;
/// Single seek entry master element.
pub const SEEK: u64 = 0x4DBB;
/// Binary ID of the sought element.
pub const SEEK_ID: u64 = 0x53AB;
/// Byte offset of the sought element relative to Segment payload start.
pub const SEEK_POSITION: u64 = 0x53AC;

// Segment Info
/// Segment metadata master element.
pub const INFO: u64 = 0x1549_A966;
/// Timestamp scale in nanoseconds (default 1_000_000 = 1 ms).
pub const TIMECODE_SCALE: u64 = 0x2AD7B1;
/// Duration of the segment in `TimecodeScale` units (float).
pub const DURATION: u64 = 0x4489;
/// General segment title.
pub const TITLE: u64 = 0x7BA9;
/// Muxing application or library name.
pub const MUXING_APP: u64 = 0x4D80;
/// Writing application name.
pub const WRITING_APP: u64 = 0x5741;
/// Date of production (nanoseconds since 2001-01-01T00:00:00Z).
pub const DATE_UTC: u64 = 0x4461;
/// Randomly generated 128-bit segment UID.
pub const SEGMENT_UID: u64 = 0x73A4;

// Tracks
/// Tracks master element.
pub const TRACKS: u64 = 0x1654_AE6B;
/// Single track definition master element.
pub const TRACK_ENTRY: u64 = 0xAE;
/// Track number used in block headers (1-based).
pub const TRACK_NUMBER: u64 = 0xD7;
/// Unique identifier for the track.
pub const TRACK_UID: u64 = 0x73C5;
/// Track type (1=video, 2=audio, 17=subtitle, etc.).
pub const TRACK_TYPE: u64 = 0x83;
/// Whether the track is enabled.
pub const FLAG_ENABLED: u64 = 0xB9;
/// Whether the track is selected by default.
pub const FLAG_DEFAULT: u64 = 0x88;
/// Whether the track is forced active.
pub const FLAG_FORCED: u64 = 0x55AA;
/// Whether blocks on this track may contain lacing.
pub const FLAG_LACING: u64 = 0x9C;
/// Default duration of one frame in nanoseconds.
pub const DEFAULT_DURATION: u64 = 0x23E383;
/// Human-readable track name.
pub const NAME: u64 = 0x536E;
/// ISO-639-2 language code.
pub const LANGUAGE: u64 = 0x22B59C;
/// Codec identifier string (e.g. `V_MPEG4/ISO/AVC`, `A_AAC`).
pub const CODEC_ID: u64 = 0x86;
/// Private codec initialization data.
pub const CODEC_PRIVATE: u64 = 0x63A2;
/// Human-readable codec name.
pub const CODEC_NAME: u64 = 0x258688;
/// Codec-inherent delay in nanoseconds.
pub const CODEC_DELAY: u64 = 0x56AA;
/// Seek pre-roll duration in nanoseconds.
pub const SEEK_PRE_ROLL: u64 = 0x56BB;

// Video settings
/// Video settings master element.
pub const VIDEO: u64 = 0xE0;
/// Encoded frame width in pixels.
pub const PIXEL_WIDTH: u64 = 0xB0;
/// Encoded frame height in pixels.
pub const PIXEL_HEIGHT: u64 = 0xBA;
/// Display width in pixels or display units.
pub const DISPLAY_WIDTH: u64 = 0x54B0;
/// Display height in pixels or display units.
pub const DISPLAY_HEIGHT: u64 = 0x54BA;
/// Alpha channel mode flag.
pub const ALPHA_MODE: u64 = 0x53C0;

// Audio settings
/// Audio settings master element.
pub const AUDIO: u64 = 0xE1;
/// Audio sampling frequency in Hz (float).
pub const SAMPLING_FREQUENCY: u64 = 0xB5;
/// Output sampling frequency in Hz (float).
pub const OUTPUT_SAMPLING_FREQUENCY: u64 = 0x78B5;
/// Number of audio channels.
pub const CHANNELS: u64 = 0x9F;
/// Bits per sample.
pub const BIT_DEPTH: u64 = 0x6264;

// Cluster
/// Cluster master element containing media blocks.
pub const CLUSTER: u64 = 0x1F43_B675;
/// Absolute cluster timestamp in `TimecodeScale` units.
pub const TIMESTAMP: u64 = 0xE7;
/// Byte position of the cluster in the Segment.
pub const POSITION: u64 = 0xA7;
/// Size of the previous cluster in bytes.
pub const PREV_SIZE: u64 = 0xAB;
/// SimpleBlock element containing flags and frame data.
pub const SIMPLE_BLOCK: u64 = 0xA3;
/// BlockGroup master element wrapping a `Block` with extra metadata.
pub const BLOCK_GROUP: u64 = 0xA0;
/// Block element inside a `BlockGroup`.
pub const BLOCK: u64 = 0xA1;
/// Duration of the block in `TimecodeScale` units.
pub const BLOCK_DURATION: u64 = 0x9B;
/// Reference block relative timestamp (presence marks non-keyframe).
pub const REFERENCE_BLOCK: u64 = 0xFB;
/// Trailing discard padding in nanoseconds (e.g. Opus).
pub const DISCARD_PADDING: u64 = 0x75A2;

// Cues
/// Cues seek index master element.
pub const CUES: u64 = 0x1C53_BB6B;
/// Single cue point master element.
pub const CUE_POINT: u64 = 0xBB;
/// Absolute timestamp of the cue point in `TimecodeScale` units.
pub const CUE_TIME: u64 = 0xB3;
/// Track positions master element within a cue point.
pub const CUE_TRACK_POSITIONS: u64 = 0xB7;
/// Track number referenced by the cue position.
pub const CUE_TRACK: u64 = 0xF7;
/// Cluster byte offset relative to Segment payload start.
pub const CUE_CLUSTER_POSITION: u64 = 0xF1;
/// Block byte offset relative to Cluster payload start.
pub const CUE_RELATIVE_POSITION: u64 = 0xF0;

// Tags
/// Tags master element.
pub const TAGS: u64 = 0x1254_C367;
/// Single tag master element.
pub const TAG: u64 = 0x7373;
/// Tag targets master element.
pub const TARGETS: u64 = 0x63C0;
/// Numeric target type value.
pub const TARGET_TYPE_VALUE: u64 = 0x68CA;
/// String target type name.
pub const TARGET_TYPE: u64 = 0x63CA;
/// Single name/value tag entry.
pub const SIMPLE_TAG: u64 = 0x67C8;
/// Tag key name.
pub const TAG_NAME: u64 = 0x45A3;
/// Tag UTF-8 string value.
pub const TAG_STRING: u64 = 0x4487;
/// Tag ISO-639-2 language code.
pub const TAG_LANGUAGE: u64 = 0x447A;

/// Returns a human-readable name for known EBML, Matroska, and WebM element IDs.
pub fn element_name(id: u64) -> &'static str {
    match id {
        EBML => "EBML",
        EBML_VERSION => "EBMLVersion",
        EBML_READ_VERSION => "EBMLReadVersion",
        EBML_MAX_ID_LENGTH => "EBMLMaxIDLength",
        EBML_MAX_SIZE_LENGTH => "EBMLMaxSizeLength",
        DOC_TYPE => "DocType",
        DOC_TYPE_VERSION => "DocTypeVersion",
        DOC_TYPE_READ_VERSION => "DocTypeReadVersion",
        VOID => "Void",
        CRC32 => "CRC32",
        SEGMENT => "Segment",
        SEEK_HEAD => "SeekHead",
        SEEK => "Seek",
        SEEK_ID => "SeekID",
        SEEK_POSITION => "SeekPosition",
        INFO => "Info",
        TIMECODE_SCALE => "TimestampScale",
        DURATION => "Duration",
        TITLE => "Title",
        MUXING_APP => "MuxingApp",
        WRITING_APP => "WritingApp",
        DATE_UTC => "DateUTC",
        SEGMENT_UID => "SegmentUID",
        TRACKS => "Tracks",
        TRACK_ENTRY => "TrackEntry",
        TRACK_NUMBER => "TrackNumber",
        TRACK_UID => "TrackUID",
        TRACK_TYPE => "TrackType",
        FLAG_ENABLED => "FlagEnabled",
        FLAG_DEFAULT => "FlagDefault",
        FLAG_FORCED => "FlagForced",
        FLAG_LACING => "FlagLacing",
        DEFAULT_DURATION => "DefaultDuration",
        NAME => "Name",
        LANGUAGE => "Language",
        CODEC_ID => "CodecID",
        CODEC_PRIVATE => "CodecPrivate",
        CODEC_NAME => "CodecName",
        CODEC_DELAY => "CodecDelay",
        SEEK_PRE_ROLL => "SeekPreRoll",
        VIDEO => "Video",
        PIXEL_WIDTH => "PixelWidth",
        PIXEL_HEIGHT => "PixelHeight",
        DISPLAY_WIDTH => "DisplayWidth",
        DISPLAY_HEIGHT => "DisplayHeight",
        ALPHA_MODE => "AlphaMode",
        AUDIO => "Audio",
        SAMPLING_FREQUENCY => "SamplingFrequency",
        OUTPUT_SAMPLING_FREQUENCY => "OutputSamplingFrequency",
        CHANNELS => "Channels",
        BIT_DEPTH => "BitDepth",
        CLUSTER => "Cluster",
        TIMESTAMP => "Timestamp",
        POSITION => "Position",
        PREV_SIZE => "PrevSize",
        SIMPLE_BLOCK => "SimpleBlock",
        BLOCK_GROUP => "BlockGroup",
        BLOCK => "Block",
        BLOCK_DURATION => "BlockDuration",
        REFERENCE_BLOCK => "ReferenceBlock",
        DISCARD_PADDING => "DiscardPadding",
        CUES => "Cues",
        CUE_POINT => "CuePoint",
        CUE_TIME => "CueTime",
        CUE_TRACK_POSITIONS => "CueTrackPositions",
        CUE_TRACK => "CueTrack",
        CUE_CLUSTER_POSITION => "CueClusterPosition",
        CUE_RELATIVE_POSITION => "CueRelativePosition",
        TAGS => "Tags",
        TAG => "Tag",
        TARGETS => "Targets",
        TARGET_TYPE_VALUE => "TargetTypeValue",
        TARGET_TYPE => "TargetType",
        SIMPLE_TAG => "SimpleTag",
        TAG_NAME => "TagName",
        TAG_STRING => "TagString",
        TAG_LANGUAGE => "TagLanguage",
        _ => "Unknown",
    }
}

/// Returns `true` if `id` is a top-level Segment child element that terminates an
/// unknown-size Cluster.
pub fn is_segment_child(id: u64) -> bool {
    matches!(
        id,
        SEEK_HEAD | INFO | TRACKS | CLUSTER | CUES | TAGS | SEGMENT | EBML
    )
}
