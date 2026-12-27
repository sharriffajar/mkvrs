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
pub fn read_element_id(data: &[u8], pos: usize) -> Result<(u64, usize), MkvError> {
    let first = *data.get(pos).ok_or(MkvError::UnexpectedEof)?;
    let len = vint_length(first)?;
    let end = pos.checked_add(len).ok_or(MkvError::ElementTooLarge)?;
    if end > data.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let mut id: u64 = 0;
    for &b in &data[pos..end] {
        id = (id << 8) | u64::from(b);
    }
    // RFC 8794: IDs with all value bits 0 or all value bits 1 are invalid (length > 1).
    let value_bits_mask = (1u64 << (7 * len)) - 1;
    let value = id & value_bits_mask;
    if value == 0 || (len == 1 && first == 0xFF) {
        return Err(MkvError::InvalidElementId);
    }
    Ok((id, len))
}

/// Reads an EBML element data size (1..=8 bytes, stripping marker bit).
/// Returns `Ok((None, len))` when all value bits are 1 (unknown size).
pub fn read_vint_size(data: &[u8], pos: usize) -> Result<(Option<u64>, usize), MkvError> {
    let first = *data.get(pos).ok_or(MkvError::UnexpectedEof)?;
    let len = vint_length(first)?;
    let end = pos.checked_add(len).ok_or(MkvError::ElementTooLarge)?;
    if end > data.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
    let mut val = u64::from(first & mask);
    for &b in &data[pos + 1..end] {
        val = (val << 8) | u64::from(b);
    }
    let all_ones = (1u64 << (7 * len)) - 1;
    if val == all_ones {
        Ok((None, len))
    } else {
        Ok((Some(val), len))
    }
}

/// Reads an unsigned VINT value (used for EBML lacing initial frame size).
pub fn read_vint_uint(data: &[u8], pos: usize) -> Result<(u64, usize), MkvError> {
    let first = *data.get(pos).ok_or(MkvError::UnexpectedEof)?;
    let len = vint_length(first)?;
    let end = pos.checked_add(len).ok_or(MkvError::ElementTooLarge)?;
    if end > data.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let mask = if len == 8 { 0 } else { 0xFFu8 >> len };
    let mut val = u64::from(first & mask);
    for &b in &data[pos + 1..end] {
        val = (val << 8) | u64::from(b);
    }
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
    let size_pos = pos.checked_add(id_len).ok_or(MkvError::ElementTooLarge)?;
    let (size, size_len) = read_vint_size(slice, size_pos)?;
    let header_len = id_len
        .checked_add(size_len)
        .ok_or(MkvError::ElementTooLarge)?;
    Ok(ElementHeader {
        offset: pos,
        id,
        size,
        header_len,
    })
}

/// Encodes an EBML element ID (preserving its marker bit) into `out`.
pub fn write_element_id(out: &mut Vec<u8>, id: u64) -> Result<(), MkvError> {
    if id == 0 {
        return Err(MkvError::InvalidElementId);
    }
    let bytes = id.to_be_bytes();
    let start = bytes
        .iter()
        .position(|&b| b != 0)
        .ok_or(MkvError::InvalidElementId)?;
    out.extend_from_slice(&bytes[start..]);
    Ok(())
}

/// Encodes an EBML element size using the shortest valid VINT representation.
pub fn write_vint_size(out: &mut Vec<u8>, size: u64) -> Result<(), MkvError> {
    for len in 1..=MAX_VINT_LEN {
        let max_val = (1u64 << (7 * len)) - 2; // reserve all-1s for unknown size
        if size <= max_val {
            return write_vint_size_fixed(out, size, len);
        }
    }
    Err(MkvError::ElementTooLarge)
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
pub fn write_uint_element(out: &mut Vec<u8>, id: u64, val: u64) -> Result<(), MkvError> {
    write_element_id(out, id)?;
    let bytes = val.to_be_bytes();
    let start = if val == 0 {
        7
    } else {
        bytes.iter().position(|&b| b != 0).unwrap_or(7)
    };
    let payload = &bytes[start..];
    write_vint_size(out, payload.len() as u64)?;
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
