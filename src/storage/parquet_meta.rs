//! Thrift Compact Protocol metadata parsers for Apache Parquet footers and
//! page headers.

use crate::error::{AppError, AppResult};
use crate::storage::thrift::CompactReader;

pub(crate) struct ParsedSchema {
    pub(crate) name: String,
    pub(crate) phys_type: i32,
    pub(crate) rep_type: i32,
}

pub(crate) struct ParsedChunk {
    pub(crate) phys_type: i32,
    pub(crate) codec: i32,
    pub(crate) num_values: usize,
    pub(crate) data_page_offset: usize,
}

pub(crate) struct ParsedMeta {
    pub(crate) schemas: Vec<ParsedSchema>,
    pub(crate) num_rows: usize,
    pub(crate) row_groups: Vec<Vec<ParsedChunk>>,
}

pub(crate) struct PageHeaderInfo {
    pub(crate) page_type: i32,
    pub(crate) comp_size: usize,
    pub(crate) num_vals: usize,
    pub(crate) def_len_v2: usize,
}

pub(crate) fn parse_footer(bytes: &[u8]) -> AppResult<ParsedMeta> {
    if bytes.len() < 12 || &bytes[..4] != b"PAR1" || &bytes[bytes.len() - 4..] != b"PAR1" {
        return Err(AppError::Storage("invalid PAR1 parquet magic".into()));
    }
    let fl_start = bytes.len() - 8;
    let footer_len = usize::try_from(u32::from_le_bytes([
        bytes[fl_start],
        bytes[fl_start + 1],
        bytes[fl_start + 2],
        bytes[fl_start + 3],
    ]))
    .map_err(|_| AppError::Storage("parquet footer len overflow".into()))?;
    let footer_start = fl_start
        .checked_sub(footer_len)
        .filter(|&s| s >= 4)
        .ok_or_else(|| AppError::Storage("parquet footer out of bounds".into()))?;
    let mut r = CompactReader::new(&bytes[footer_start..fl_start]);
    let mut meta = ParsedMeta {
        schemas: Vec::new(),
        num_rows: 0,
        row_groups: Vec::new(),
    };
    while let Some((fid, wt)) = r.read_field_header()? {
        match fid {
            2 => {
                let (len, _) = r.read_list_header()?;
                for _ in 0..len {
                    meta.schemas.push(read_schema_elem(&mut r)?);
                }
            }
            3 => meta.num_rows = usize::try_from(r.read_i64()?).unwrap_or(0),
            4 => {
                let (len, _) = r.read_list_header()?;
                for _ in 0..len {
                    meta.row_groups.push(read_row_group(&mut r)?);
                }
            }
            _ => r.skip_field(wt, 1)?,
        }
    }
    Ok(meta)
}

pub(crate) fn read_page_header(r: &mut CompactReader<'_>) -> AppResult<PageHeaderInfo> {
    let mut info = PageHeaderInfo {
        page_type: 0,
        comp_size: 0,
        num_vals: 0,
        def_len_v2: 0,
    };
    while let Some((fid, wt)) = r.read_field_header()? {
        match fid {
            1 => info.page_type = r.read_i32()?,
            3 => info.comp_size = usize::try_from(r.read_i32()?).unwrap_or(0),
            5 => {
                r.begin_struct();
                while let Some((df, dwt)) = r.read_field_header()? {
                    if df == 1 {
                        info.num_vals = usize::try_from(r.read_i32()?).unwrap_or(0);
                    } else {
                        r.skip_field(dwt, 2)?;
                    }
                }
                r.end_struct();
            }
            8 => {
                r.begin_struct();
                while let Some((df, dwt)) = r.read_field_header()? {
                    match df {
                        1 => info.num_vals = usize::try_from(r.read_i32()?).unwrap_or(0),
                        4 => info.def_len_v2 = usize::try_from(r.read_i32()?).unwrap_or(0),
                        _ => r.skip_field(dwt, 2)?,
                    }
                }
                r.end_struct();
            }
            _ => r.skip_field(wt, 1)?,
        }
    }
    Ok(info)
}

fn read_schema_elem(r: &mut CompactReader<'_>) -> AppResult<ParsedSchema> {
    r.begin_struct();
    let (mut name, mut phys_type, mut rep_type) = (String::new(), 6, 0);
    while let Some((fid, wt)) = r.read_field_header()? {
        match fid {
            1 => phys_type = r.read_i32()?,
            3 => rep_type = r.read_i32()?,
            4 => name = r.read_str()?,
            _ => r.skip_field(wt, 2)?,
        }
    }
    r.end_struct();
    Ok(ParsedSchema {
        name,
        phys_type,
        rep_type,
    })
}

fn read_row_group(r: &mut CompactReader<'_>) -> AppResult<Vec<ParsedChunk>> {
    r.begin_struct();
    let mut chunks = Vec::new();
    while let Some((fid, wt)) = r.read_field_header()? {
        if fid == 1 {
            let (len, _) = r.read_list_header()?;
            for _ in 0..len {
                chunks.push(read_column_chunk(r)?);
            }
        } else {
            r.skip_field(wt, 2)?;
        }
    }
    r.end_struct();
    Ok(chunks)
}

fn read_column_chunk(r: &mut CompactReader<'_>) -> AppResult<ParsedChunk> {
    r.begin_struct();
    let mut chunk = ParsedChunk {
        phys_type: 6,
        codec: 0,
        num_values: 0,
        data_page_offset: 0,
    };
    while let Some((fid, wt)) = r.read_field_header()? {
        if fid == 3 {
            r.begin_struct();
            while let Some((mf, mwt)) = r.read_field_header()? {
                match mf {
                    1 => chunk.phys_type = r.read_i32()?,
                    4 => chunk.codec = r.read_i32()?,
                    5 => chunk.num_values = usize::try_from(r.read_i64()?).unwrap_or(0),
                    9 => chunk.data_page_offset = usize::try_from(r.read_i64()?).unwrap_or(0),
                    _ => r.skip_field(mwt, 4)?,
                }
            }
            r.end_struct();
        } else {
            r.skip_field(wt, 3)?;
        }
    }
    r.end_struct();
    Ok(chunk)
}
