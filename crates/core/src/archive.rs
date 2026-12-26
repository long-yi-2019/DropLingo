//! Read the standard Ren'Py RPA-3.0 index without extracting assets to disk.
mod index;

use crate::game::{io_error, linked};
use flate2::{Decompress, FlushDecompress, Status};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

const HEADER: usize = 34;
const PACKED_LIMIT: u64 = 16 << 20;
const INDEX_LIMIT: usize = 32 << 20;
const SCRIPT_LIMIT: u64 = 64 << 20;

struct Part {
    offset: u64,
    len: u64,
    prefix: Option<Arc<[u8]>>,
}

type Members = BTreeMap<String, Vec<Part>>;

pub(crate) struct Archive {
    file: File,
    members: Members,
}

pub(crate) fn script(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        ext.eq_ignore_ascii_case("rpyc") || ext.eq_ignore_ascii_case("rpymc")
    })
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let metadata = path.symlink_metadata().map_err(|e| io_error(path, e))?;
        if !metadata.is_file() || linked(&metadata) {
            return Err("RPA 归档必须是普通文件。".into());
        }
        let mut file = File::open(path).map_err(|e| io_error(path, e))?;
        let mut header = [0; HEADER];
        file.read_exact(&mut header)
            .map_err(|_| "RPA 文件头不完整。")?;
        if !header.starts_with(b"RPA-3.0 ") || header[24] != b' ' || header[33] != b'\n' {
            return Err("不支持的归档格式，当前仅支持标准 RPA-3.0。".into());
        }
        let offset = hex(&header[8..24])?;
        let key = hex(&header[25..33])?;
        let size = file.metadata().map_err(|e| io_error(path, e))?.len();
        if offset < HEADER as u64 || offset >= size {
            return Err("RPA 索引位置超出文件范围。".into());
        }
        if size - offset > PACKED_LIMIT {
            return Err("RPA 压缩索引超过 16 MiB。".into());
        }
        let mut packed = vec![0; (size - offset) as usize];
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut packed))
            .map_err(|e| io_error(path, e))?;
        let members = index::parse(&inflate(&packed)?, key, offset)?;
        Ok(Self { file, members })
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.members.keys().map(String::as_str)
    }

    pub(crate) fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        if !script(name) {
            return Err("RPA 仅读取 .rpyc 和 .rpymc 编译脚本内容。".into());
        }
        let parts = self.members.get(name).ok_or("归档中找不到该脚本。")?;
        let mut total = 0;
        for part in parts {
            let prefix = part.prefix.as_deref().unwrap_or_default().len() as u64;
            total = part
                .len
                .checked_add(prefix + total)
                .filter(|&n| n <= SCRIPT_LIMIT)
                .ok_or("归档中的单个脚本超过 64 MiB。")?;
        }
        let mut output = Vec::with_capacity(total as usize);
        for part in parts {
            output.extend_from_slice(part.prefix.as_deref().unwrap_or_default());
            let pos = output.len();
            output.resize(pos + part.len as usize, 0);
            self.file
                .seek(SeekFrom::Start(part.offset))
                .and_then(|_| self.file.read_exact(&mut output[pos..]))
                .map_err(|_| "无法完整读取归档中的脚本。")?;
        }
        Ok(output)
    }
}

fn hex(bytes: &[u8]) -> Result<u64, &'static str> {
    std::str::from_utf8(bytes)
        .ok()
        .filter(|_| bytes.iter().all(u8::is_ascii_hexdigit))
        .and_then(|s| u64::from_str_radix(s, 16).ok())
        .ok_or("RPA 文件头字段无效。")
}

// Bound output even for a tiny zlib stream and require an actual end marker.
fn inflate(packed: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut decoder = Decompress::new(true);
    let mut out = Vec::new();
    let mut buffer = [0_u8; 16 << 10];
    loop {
        let before = decoder.total_in() as usize;
        let status = decoder
            .decompress(&packed[before..], &mut buffer, FlushDecompress::None)
            .map_err(|_| "RPA 索引解压失败。")?;
        let total = decoder.total_out() as usize;
        if total > INDEX_LIMIT {
            return Err("RPA 索引解压后超过 32 MiB。");
        }
        let written = total - out.len();
        out.extend_from_slice(&buffer[..written]);
        let used = decoder.total_in() as usize;
        if status == Status::StreamEnd && used == packed.len() {
            return Ok(out);
        }
        if status == Status::StreamEnd || (written == 0 && before == used) {
            return Err("RPA 索引压缩流不完整或包含额外数据。");
        }
    }
}

#[cfg(test)]
mod tests;
