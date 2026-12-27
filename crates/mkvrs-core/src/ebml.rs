//! Hardened EBML variable-size integer (VINT) and scalar readers/writers.

use crate::error::MkvError;

/// Maximum valid VINT byte length for EBML element sizes and values.
pub const MAX_VINT_LEN: usize = 8;

/// 8-byte unknown element size sentinel in EBML (`0x01FF_FFFF_FFFF_FFFF`).
pub const UNKNOWN_SIZE_8: u64 = 0x01FF_FFFF_FFFF_FFFF;

/// Decoded EBML element header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementHeader {
    /// Byte offset of the element header within the input buffer.
    pub offset: usize,
    /// Element ID including its VINT marker bit.
    pub id: u64,
    /// Element payload size, or `None` if encoded as unknown size.
    pub size: Option<u64>,
    /// Total byte length of the ID + size header.
    pub header_len: usize,
}

impl ElementHeader {
    /// Byte offset where the element payload starts.
    #[inline]
    pub fn payload_start(&self) -> Result<usize, MkvError> {
        self.offset
            .checked_add(self.header_len)
            .ok_or(MkvError::ElementTooLarge)
    }
}

/// Returns the VINT byte length encoded by the leading byte's marker bit.
#[inline]
fn vint_length(first: u8) -> Result<usize, MkvError> {
    let leading_zeros = first.leading_zeros() as usize;
    if leading_zeros >= MAX_VINT_LEN {
        return Err(MkvError::InvalidVint);
    }
    Ok(leading_zeros + 1)
}

/// Reads an EBML element ID (1..=8 bytes, preserving marker bit).
#[inline]
pub fn read_element_id(data: &[u8], pos: usize) -> Result<(u64, usize), MkvError> {
    let first = *data.get(pos).ok_or(MkvError::UnexpectedEof)?;
    if first & 0x80 != 0 {
        if first == 0x80 || first == 0xFF {
            return Err(MkvError::InvalidElementId);
        }
        return Ok((u64::from(first), 1));
    }
    let len = vint_length(first)?;
    let end = pos.checked_add(len).ok_or(MkvError::ElementTooLarge)?;
    if end > data.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let bytes = &data[pos..end];
    let id = match len {
        2 => u64::from(u16::from_be_bytes([bytes[0], bytes[1]])),
        3 => (u64::from(bytes[0]) << 16) | (u64::from(bytes[1]) << 8) | u64::from(bytes[2]),
        4 => u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
        _ => {
            let mut acc: u64 = 0;
            for &b in bytes {
                acc = (acc << 8) | u64::from(b);
            }
            acc
        }
    };
    // RFC 8794: IDs with all value bits 0 are invalid.
    let value_bits_mask = (1u64 << (7 * len)) - 1;
    if id & value_bits_mask == 0 {
        return Err(MkvError::InvalidElementId);
    }
    Ok((id, len))
}

/// Reads an EBML element data size (1..=8 bytes, stripping marker bit).
/// Returns `Ok((None, len))` when all value bits are 1 (unknown size).
#[inline]
pub fn read_vint_size(data: &[u8], pos: usize) -> Result<(Option<u64>, usize), MkvError> {
    let first = *data.get(pos).ok_or(MkvError::UnexpectedEof)?;
    if first & 0x80 != 0 {
        let val = first & 0x7F;
        return if val == 0x7F {
            Ok((None, 1))
        } else {
            Ok((Some(u64::from(val)), 1))
        };
    }
    let len = vint_length(first)?;
    let end = pos.checked_add(len).ok_or(MkvError::ElementTooLarge)?;
    if end > data.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let bytes = &data[pos..end];
    let val = match len {
        2 => (u64::from(bytes[0] & 0x3F) << 8) | u64::from(bytes[1]),
        3 => (u64::from(bytes[0] & 0x1F) << 16) | (u64::from(bytes[1]) << 8) | u64::from(bytes[2]),
        4 => {
            (u64::from(bytes[0] & 0x0F) << 24)
                | (u64::from(bytes[1]) << 16)
                | (u64::from(bytes[2]) << 8)
                | u64::from(bytes[3])
        }
        _ => {
            let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
            let mut acc = u64::from(bytes[0] & mask);
            for &b in &bytes[1..] {
                acc = (acc << 8) | u64::from(b);
            }
            acc
        }
    };
    let all_ones = (1u64 << (7 * len)) - 1;
    if val == all_ones {
        Ok((None, len))
    } else {
        Ok((Some(val), len))
    }
}

/// Reads an unsigned VINT value (used for EBML lacing initial frame size).
#[inline]
pub fn read_vint_uint(data: &[u8], pos: usize) -> Result<(u64, usize), MkvError> {
    let first = *data.get(pos).ok_or(MkvError::UnexpectedEof)?;
    if first & 0x80 != 0 {
        return Ok((u64::from(first & 0x7F), 1));
    }
    let len = vint_length(first)?;
    let end = pos.checked_add(len).ok_or(MkvError::ElementTooLarge)?;
    if end > data.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let bytes = &data[pos..end];
    let val = match len {
        2 => (u64::from(bytes[0] & 0x3F) << 8) | u64::from(bytes[1]),
        _ => {
            let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
            let mut acc = u64::from(bytes[0] & mask);
            for &b in &bytes[1..] {
                acc = (acc << 8) | u64::from(b);
            }
            acc
        }
    };
    Ok((val, len))
}

/// Reads a range-shifted signed VINT value (used for EBML lacing frame deltas).
pub fn read_vint_sint(data: &[u8], pos: usize) -> Result<(i64, usize), MkvError> {
    let (raw, len) = read_vint_uint(data, pos)?;
    let bias = ((1u64 << (7 * len - 1)) - 1) as i64;
    let signed = (raw as i64)
        .checked_sub(bias)
        .ok_or(MkvError::InvalidVint)?;
    Ok((signed, len))
}

/// Reads a complete EBML element header (ID + size) within `data[..limit]`.
#[inline]
pub fn read_element_header(
    data: &[u8],
    pos: usize,
    limit: usize,
) -> Result<ElementHeader, MkvError> {
    if pos >= limit || limit > data.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let slice = &data[..limit];
    let (id, id_len) = read_element_id(slice, pos)?;
    let size_pos = pos + id_len;
    let (size, size_len) = read_vint_size(slice, size_pos)?;
    Ok(ElementHeader {
        offset: pos,
        id,
        size,
        header_len: id_len + size_len,
    })
}

/// Encodes an EBML element ID (preserving its marker bit) into `out`.
#[inline]
pub fn write_element_id(out: &mut Vec<u8>, id: u64) -> Result<(), MkvError> {
    if id == 0 {
        return Err(MkvError::InvalidElementId);
    }
    let start = (id.leading_zeros() / 8) as usize;
    let bytes = id.to_be_bytes();
    out.extend_from_slice(&bytes[start..]);
    Ok(())
}

/// Encodes an EBML element size into a stack buffer and returns the written slice length.
#[inline]
pub fn encode_vint_size(size: u64, buf: &mut [u8; 8]) -> Result<usize, MkvError> {
    let width = if size <= (1u64 << 7) - 2 {
        1
    } else if size <= (1u64 << 14) - 2 {
        2
    } else if size <= (1u64 << 21) - 2 {
        3
    } else if size <= (1u64 << 28) - 2 {
        4
    } else if size <= (1u64 << 35) - 2 {
        5
    } else if size <= (1u64 << 42) - 2 {
        6
    } else if size <= (1u64 << 49) - 2 {
        7
    } else if size <= (1u64 << 56) - 2 {
        8
    } else {
        return Err(MkvError::ElementTooLarge);
    };
    let encoded = (1u64 << (7 * width)) | size;
    let bytes = encoded.to_be_bytes();
    buf[..width].copy_from_slice(&bytes[8 - width..]);
    Ok(width)
}

/// Encodes an EBML element size using the shortest valid VINT representation.
#[inline]
pub fn write_vint_size(out: &mut Vec<u8>, size: u64) -> Result<(), MkvError> {
    let mut buf = [0u8; 8];
    let len = encode_vint_size(size, &mut buf)?;
    out.extend_from_slice(&buf[..len]);
    Ok(())
}

/// Encodes an EBML element size using an exact fixed VINT width (`1..=8`).
pub fn write_vint_size_fixed(out: &mut Vec<u8>, size: u64, width: usize) -> Result<(), MkvError> {
    if width == 0 || width > MAX_VINT_LEN {
        return Err(MkvError::InvalidVint);
    }
    let max_val = (1u64 << (7 * width)) - 2;
    if size > max_val {
        return Err(MkvError::ElementTooLarge);
    }
    let marker = 1u64 << (7 * width);
    let encoded = marker | size;
    let bytes = encoded.to_be_bytes();
    out.extend_from_slice(&bytes[8 - width..]);
    Ok(())
}

/// Patches an already-written 8-byte fixed VINT size placeholder in-place.
pub fn patch_vint_size_8(buf: &mut [u8], pos: usize, size: u64) -> Result<(), MkvError> {
    let end = pos.checked_add(8).ok_or(MkvError::ElementTooLarge)?;
    if end > buf.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let max_val = (1u64 << 56) - 2;
    if size > max_val {
        return Err(MkvError::ElementTooLarge);
    }
    let encoded = (1u64 << 56) | size;
    buf[pos..end].copy_from_slice(&encoded.to_be_bytes());
    Ok(())
}

/// Appends the 8-byte EBML unknown size sentinel.
pub fn write_unknown_size(out: &mut Vec<u8>) {
    out.extend_from_slice(&UNKNOWN_SIZE_8.to_be_bytes());
}

/// Reads an EBML unsigned integer (0..=8 bytes big-endian).
pub fn read_uint(slice: &[u8]) -> Result<u64, MkvError> {
    if slice.len() > 8 {
        return Err(MkvError::ElementTooLarge);
    }
    let mut val = 0u64;
    for &b in slice {
        val = (val << 8) | u64::from(b);
    }
    Ok(val)
}

/// Reads an EBML signed integer (0..=8 bytes sign-extended big-endian).
pub fn read_sint(slice: &[u8]) -> Result<i64, MkvError> {
    if slice.is_empty() {
        return Ok(0);
    }
    if slice.len() > 8 {
        return Err(MkvError::ElementTooLarge);
    }
    let mut val = if slice[0] & 0x80 != 0 { -1i64 } else { 0i64 };
    for &b in slice {
        val = (val << 8) | i64::from(b);
    }
    Ok(val)
}

/// Reads an EBML IEEE-754 float (0, 4, or 8 bytes).
pub fn read_float(slice: &[u8]) -> Result<f64, MkvError> {
    match slice.len() {
        0 => Ok(0.0),
        4 => {
            let mut arr = [0u8; 4];
            arr.copy_from_slice(slice);
            Ok(f64::from(f32::from_be_bytes(arr)))
        }
        8 => {
            let mut arr = [0u8; 8];
            arr.copy_from_slice(slice);
            Ok(f64::from_be_bytes(arr))
        }
        _ => Err(MkvError::MalformedData(format!(
            "invalid float length {}",
            slice.len()
        ))),
    }
}

/// Reads an EBML UTF-8 string, stripping any trailing NUL padding.
pub fn read_utf8(slice: &[u8]) -> Result<String, MkvError> {
    let trimmed = match slice.iter().position(|&b| b == 0) {
        Some(idx) => &slice[..idx],
        None => slice,
    };
    core::str::from_utf8(trimmed)
        .map(str::to_owned)
        .map_err(|_| MkvError::InvalidUtf8)
}

/// Reads an EBML ASCII string, stripping any trailing NUL padding.
pub fn read_ascii(slice: &[u8]) -> Result<String, MkvError> {
    let s = read_utf8(slice)?;
    if !s.is_ascii() {
        return Err(MkvError::InvalidUtf8);
    }
    Ok(s)
}

/// Writes an EBML unsigned integer element with minimal payload bytes.
#[inline]
pub fn write_uint_element(out: &mut Vec<u8>, id: u64, val: u64) -> Result<(), MkvError> {
    write_element_id(out, id)?;
    let bytes = val.to_be_bytes();
    let start = if val == 0 {
        7
    } else {
        (val.leading_zeros() / 8) as usize
    };
    let payload = &bytes[start..];
    out.push(0x80 | (payload.len() as u8));
    out.extend_from_slice(payload);
    Ok(())
}

/// Writes an EBML IEEE-754 float64 element.
pub fn write_float64_element(out: &mut Vec<u8>, id: u64, val: f64) -> Result<(), MkvError> {
    write_element_id(out, id)?;
    write_vint_size(out, 8)?;
    out.extend_from_slice(&val.to_be_bytes());
    Ok(())
}

/// Writes an EBML raw binary element.
pub fn write_bytes_element(out: &mut Vec<u8>, id: u64, data: &[u8]) -> Result<(), MkvError> {
    write_element_id(out, id)?;
    write_vint_size(out, data.len() as u64)?;
    out.extend_from_slice(data);
    Ok(())
}

/// Writes an EBML string element (ASCII or UTF-8).
pub fn write_str_element(out: &mut Vec<u8>, id: u64, s: &str) -> Result<(), MkvError> {
    write_bytes_element(out, id, s.as_bytes())
}

/// Writes an EBML master element wrapping `payload`.
pub fn write_master_element(out: &mut Vec<u8>, id: u64, payload: &[u8]) -> Result<(), MkvError> {
    write_bytes_element(out, id, payload)
}

/// Writes an element ID encoded as a raw big-endian byte slice (for `SeekID`).
pub fn id_to_minimal_bytes(id: u64) -> Result<Vec<u8>, MkvError> {
    let mut out = Vec::with_capacity(8);
    write_element_id(&mut out, id)?;
    Ok(out)
}
