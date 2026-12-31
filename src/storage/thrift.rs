//! Minimal safe-Rust Thrift Compact Protocol encoder and decoder for Parquet
//! metadata (`FileMetaData`, `RowGroup`, `ColumnChunk`, `PageHeader`).

use crate::error::{AppError, AppResult};

pub(crate) const WT_STOP: u8 = 0;
pub(crate) const WT_TRUE: u8 = 1;
pub(crate) const WT_FALSE: u8 = 2;
pub(crate) const WT_BYTE: u8 = 3;
pub(crate) const WT_I16: u8 = 4;
pub(crate) const WT_I32: u8 = 5;
pub(crate) const WT_I64: u8 = 6;
pub(crate) const WT_DOUBLE: u8 = 7;
pub(crate) const WT_BINARY: u8 = 8;
pub(crate) const WT_LIST: u8 = 9;
pub(crate) const WT_SET: u8 = 10;
pub(crate) const WT_MAP: u8 = 11;
pub(crate) const WT_STRUCT: u8 = 12;

/// Thrift Compact Protocol writer tracking nested struct last-field IDs.
pub(crate) struct CompactWriter {
    pub(crate) buf: Vec<u8>,
    last_ids: Vec<i16>,
}

impl CompactWriter {
    pub(crate) fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
            last_ids: vec![0],
        }
    }

    pub(crate) fn begin_struct(&mut self) {
        self.last_ids.push(0);
    }

    pub(crate) fn end_struct(&mut self) {
        self.buf.push(WT_STOP);
        let _ = self.last_ids.pop();
    }

    pub(crate) fn write_field_header(&mut self, field_id: i16, wire_type: u8) {
        let last = self.last_ids.last_mut().map_or(0, |v| {
            let prev = *v;
            *v = field_id;
            prev
        });
        let delta = field_id - last;
        if (1..=15).contains(&delta) {
            let d_u8 = u8::try_from(delta).unwrap_or(0);
            self.buf.push((d_u8 << 4) | (wire_type & 0x0F));
        } else {
            self.buf.push(wire_type & 0x0F);
            self.write_i32(i32::from(field_id));
        }
    }

    pub(crate) fn write_i32(&mut self, val: i32) {
        let shifted = u32::from_ne_bytes(((val << 1) ^ (val >> 31)).to_ne_bytes());
        self.write_varint(u64::from(shifted));
    }

    pub(crate) fn write_i64(&mut self, val: i64) {
        let shifted = u64::from_ne_bytes(((val << 1) ^ (val >> 63)).to_ne_bytes());
        self.write_varint(shifted);
    }

    pub(crate) fn write_bytes(&mut self, data: &[u8]) {
        self.write_varint(u64::try_from(data.len()).unwrap_or(0));
        self.buf.extend_from_slice(data);
    }

    pub(crate) fn write_str(&mut self, text: &str) {
        self.write_bytes(text.as_bytes());
    }

    pub(crate) fn write_list_header(&mut self, len: usize, elem_type: u8) {
        if len < 15 {
            let l_u8 = u8::try_from(len).unwrap_or(0);
            self.buf.push((l_u8 << 4) | (elem_type & 0x0F));
        } else {
            self.buf.push(0xF0 | (elem_type & 0x0F));
            self.write_varint(u64::try_from(len).unwrap_or(0));
        }
    }

    pub(crate) fn write_varint(&mut self, mut val: u64) {
        while val >= 0x80 {
            self.buf
                .push(u8::try_from((val & 0x7F) | 0x80).unwrap_or(0x80));
            val >>= 7;
        }
        self.buf.push(u8::try_from(val).unwrap_or(0));
    }
}

/// Thrift Compact Protocol reader with depth-capped unknown-field skipping.
pub(crate) struct CompactReader<'a> {
    data: &'a [u8],
    pub(crate) pos: usize,
    last_ids: Vec<i16>,
}

impl<'a> CompactReader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            last_ids: vec![0],
        }
    }

    pub(crate) fn begin_struct(&mut self) {
        self.last_ids.push(0);
    }

    pub(crate) fn end_struct(&mut self) {
        let _ = self.last_ids.pop();
    }

    pub(crate) fn read_field_header(&mut self) -> AppResult<Option<(i16, u8)>> {
        let byte = self.read_u8()?;
        let wire_type = byte & 0x0F;
        if wire_type == WT_STOP {
            return Ok(None);
        }
        let delta = i16::from(byte >> 4);
        let field_id = if delta == 0 {
            i16::try_from(self.read_i32()?)
                .map_err(|_| AppError::Storage("thrift field id overflow".into()))?
        } else {
            let last = self.last_ids.last().copied().unwrap_or(0);
            last.saturating_add(delta)
        };
        if let Some(slot) = self.last_ids.last_mut() {
            *slot = field_id;
        }
        Ok(Some((field_id, wire_type)))
    }

    pub(crate) fn read_u8(&mut self) -> AppResult<u8> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| AppError::Storage("unexpected EOF in thrift metadata".into()))?;
        self.pos += 1;
        Ok(b)
    }

    pub(crate) fn read_varint(&mut self) -> AppResult<u64> {
        let mut out = 0_u64;
        let mut shift = 0_u32;
        loop {
            let byte = self.read_u8()?;
            out |= u64::from(byte & 0x7F) << shift;
            if (byte & 0x80) == 0 {
                return Ok(out);
            }
            shift += 7;
            if shift >= 70 {
                return Err(AppError::Storage("thrift varint too long".into()));
            }
        }
    }

    pub(crate) fn read_i32(&mut self) -> AppResult<i32> {
        let zz = u32::try_from(self.read_varint()?)
            .map_err(|_| AppError::Storage("thrift i32 overflow".into()))?;
        let val = i32::from_ne_bytes((zz >> 1).to_ne_bytes());
        let sign = if (zz & 1) == 1 { -1 } else { 0 };
        Ok(val ^ sign)
    }

    pub(crate) fn read_i64(&mut self) -> AppResult<i64> {
        let zz = self.read_varint()?;
        let val = i64::from_ne_bytes((zz >> 1).to_ne_bytes());
        let sign = if (zz & 1) == 1 { -1 } else { 0 };
        Ok(val ^ sign)
    }

    pub(crate) fn read_bytes(&mut self) -> AppResult<&'a [u8]> {
        let len = usize::try_from(self.read_varint()?)
            .map_err(|_| AppError::Storage("thrift binary len overflow".into()))?;
        let end = self
            .pos
            .checked_add(len)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| AppError::Storage("thrift binary out of bounds".into()))?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    pub(crate) fn read_str(&mut self) -> AppResult<String> {
        let bytes = self.read_bytes()?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| AppError::Storage("invalid UTF-8 in thrift string".into()))
    }

    pub(crate) fn read_list_header(&mut self) -> AppResult<(usize, u8)> {
        let header = self.read_u8()?;
        let elem_type = header & 0x0F;
        let short_len = header >> 4;
        let len = if short_len == 0x0F {
            usize::try_from(self.read_varint()?)
                .map_err(|_| AppError::Storage("thrift list len overflow".into()))?
        } else {
            usize::from(short_len)
        };
        Ok((len, elem_type))
    }

    pub(crate) fn skip_field(&mut self, wire_type: u8, depth: usize) -> AppResult<()> {
        if depth > 16 {
            return Err(AppError::Storage("thrift nesting too deep".into()));
        }
        match wire_type {
            WT_TRUE | WT_FALSE => Ok(()),
            WT_BYTE => self.read_u8().map(|_| ()),
            WT_I16 | WT_I32 | WT_I64 => self.read_varint().map(|_| ()),
            WT_DOUBLE => self.skip_n(8),
            WT_BINARY => self.read_bytes().map(|_| ()),
            WT_LIST | WT_SET => {
                let (len, et) = self.read_list_header()?;
                for _ in 0..len {
                    self.skip_field(et, depth + 1)?;
                }
                Ok(())
            }
            WT_MAP => {
                let len = self.read_varint()?;
                if len == 0 {
                    return Ok(());
                }
                let kv = self.read_u8()?;
                let (kt, vt) = (kv >> 4, kv & 0x0F);
                for _ in 0..len {
                    self.skip_field(kt, depth + 1)?;
                    self.skip_field(vt, depth + 1)?;
                }
                Ok(())
            }
            WT_STRUCT => {
                self.begin_struct();
                while let Some((_, wt)) = self.read_field_header()? {
                    self.skip_field(wt, depth + 1)?;
                }
                self.end_struct();
                Ok(())
            }
            other => Err(AppError::Storage(format!("unknown thrift type {other}"))),
        }
    }

    fn skip_n(&mut self, n: usize) -> AppResult<()> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| AppError::Storage("thrift skip out of bounds".into()))?;
        self.pos = end;
        Ok(())
    }
}
