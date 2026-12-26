//! Standard, unlocked Ren'Py RPC2 files. Only the bounded data from the
//! selected slot crosses the sandbox boundary, never paths or API settings.
use flate2::{Decompress, FlushDecompress, Status};

#[cfg(windows)]
mod sandbox;
#[cfg(test)]
mod tests;

const LIMIT: usize = 64 << 20;
const BAD: &str = "RPC2 脚本损坏或不是受支持的 .rpyc 格式。";
const STOP: &str = "已取消扫描。";

fn slot(bytes: &[u8]) -> Result<&[u8], String> {
    // SDK 8.6.2 reserves three records after the magic, followed by zlib
    // streams and a 16-byte source stamp. Slot 2 is the runtime AST.
    if bytes.len() > LIMIT || bytes.len() < 62 || !bytes.starts_with(b"RENPY RPC2") {
        return Err(BAD.into());
    }
    let mut slots = [None, None];
    for record in bytes[10..46].as_chunks::<12>().0 {
        let field = |i| u32::from_le_bytes(record[i..i + 4].try_into().unwrap()) as usize;
        let id = field(0);
        if id == 0 {
            break;
        }
        let start = field(4);
        let end = start.checked_add(field(8)).ok_or(BAD)?;
        if id > 2 || start < 46 || start >= end || end > bytes.len() - 16 || slots[id - 1].is_some()
        {
            return Err(BAD.into());
        }
        slots[id - 1] = Some((start, end));
    }
    if let [Some((a, b)), Some((c, d))] = slots {
        if a < d && c < b {
            return Err(BAD.into());
        }
    }
    let (start, end) = slots[1].or(slots[0]).ok_or(BAD)?;
    Ok(&bytes[start..end])
}

fn unpack(packed: &[u8], cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    let mut decoder = Decompress::new(true);
    let mut out = Vec::new();
    let mut chunk = [0u8; 32 << 10];
    loop {
        if cancelled() {
            return Err(STOP.into());
        }
        let previous = decoder.total_in() as usize;
        let status = decoder
            .decompress(&packed[previous..], &mut chunk, FlushDecompress::None)
            .map_err(|_| BAD)?;
        let total = decoder.total_out() as usize;
        if total > LIMIT {
            return Err("RPC2 脚本解压后超过 64 MiB。".into());
        }
        if total == out.len() && previous == decoder.total_in() as usize {
            return Err(BAD.into());
        }
        out.extend_from_slice(&chunk[..total - out.len()]);
        if status == Status::StreamEnd {
            if decoder.total_in() as usize != packed.len() || out.is_empty() {
                return Err(BAD.into());
            }
            return Ok(out);
        }
    }
}

#[derive(Default)]
pub(crate) struct Decompiler {
    #[cfg(windows)]
    worker: Option<sandbox::Worker>,
}

#[derive(Debug, Default)]
pub(crate) struct Decoded {
    pub source: String,
    pub property_notices: u32,
}

impl Decompiler {
    pub(crate) fn decode(
        &mut self,
        bytes: &[u8],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Decoded, String> {
        if cancelled() {
            return Err(STOP.into());
        }
        let payload = unpack(slot(bytes)?, cancelled)?;
        #[cfg(windows)]
        {
            if self.worker.is_none() {
                self.worker = Some(sandbox::Worker::start().map_err(|e| {
                    format!("无法启动隔离的 RPYC 解析器，请完整解压软件并检查临时目录权限。{e}")
                })?);
            }
            self.worker.as_mut().unwrap().recover(payload, cancelled)
        }
        #[cfg(not(windows))]
        {
            let _ = payload;
            Err("此版本的 RPYC 隔离解析仅支持 Windows。".into())
        }
    }
}
