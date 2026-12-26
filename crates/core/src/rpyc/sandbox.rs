//! No fallback to an unrestricted Python process. All helper I/O is framed
//! and cancellable, including a blocked write or a hung decompiler.
mod process;
mod runtime;
#[cfg(test)]
mod tests;

use super::{Decoded, LIMIT, STOP};
use std::{
    fs::File,
    io::{self, Read, Write},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

fn check(ok: i32) -> io::Result<()> {
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(super) struct Worker {
    // Fields are dropped in declaration order. Terminate before cleanup.
    process: process::Process,
    writer: File,
    reader: File,
    _runtime: runtime::Runtime,
}

impl Worker {
    pub(super) fn start() -> io::Result<Self> {
        let runtime = runtime::Runtime::prepare()?;
        let (process, writer, reader) = process::launch(&runtime)?;
        Ok(Self {
            process,
            writer,
            reader,
            _runtime: runtime,
        })
    }

    pub(super) fn recover(
        &mut self,
        data: Vec<u8>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Decoded, String> {
        self.request(data, cancelled, Duration::from_secs(15))
    }

    fn request(
        &mut self,
        data: Vec<u8>,
        cancelled: &dyn Fn() -> bool,
        timeout: Duration,
    ) -> Result<Decoded, String> {
        let start = Instant::now();
        let reply = thread::scope(|scope| {
            let (writer, reader) = (&mut self.writer, &mut self.reader);
            let (tx, rx) = mpsc::sync_channel(1);
            scope.spawn(move || {
                let _ = tx.send(exchange(writer, reader, &data));
            });
            loop {
                let stop = cancelled();
                if stop || start.elapsed() >= timeout {
                    self.process.stop();
                    return Err(if stop {
                        STOP
                    } else {
                        "RPYC 解析超时，已终止辅助进程。"
                    });
                }
                match rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(result) => {
                        return result
                            .map_err(|_| "RPYC 解析进程异常退出，可能超出资源限制或运行时不完整。")
                    }
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return Err("RPYC 解析线程异常。"),
                }
            }
        })?;
        let (property_notices, bytes) = match reply.split_first() {
            Some((b'+', bytes)) => (0, bytes),
            Some((b'~', bytes)) if bytes.len() >= 4 => {
                let n = u32::from_le_bytes(bytes[..4].try_into().unwrap());
                if n == 0 || n as usize > LIMIT {
                    return Err("RPYC 属性提示数量无效。".into());
                }
                (n, &bytes[4..])
            }
            Some((b'-', b"locked")) => return Err("不支持带脚本锁的 RPYC。".into()),
            Some((b'-', b"version")) => return Err("不支持此 Ren’Py 编译脚本版本。".into()),
            Some((b'-', b"large")) => return Err("RPYC 解析结果超过 64 MiB。".into()),
            Some((b'-', b"deferred")) => return Err("RPYC 含未支持的延迟解析错误。".into()),
            Some((b'-', b"unsupported")) => {
                return Err("RPYC 中存在无法完整还原的脚本结构。".into())
            }
            _ => return Err("RPYC 内容损坏，或包含暂不支持的脚本结构。".into()),
        };
        Ok(Decoded {
            source: String::from_utf8(bytes.to_vec()).map_err(|_| "RPYC 解析结果编码异常。")?,
            property_notices,
        })
    }
}

fn exchange(writer: &mut impl Write, reader: &mut impl Read, input: &[u8]) -> io::Result<Vec<u8>> {
    writer.write_all(&(input.len() as u32).to_le_bytes())?;
    writer.write_all(input)?;
    writer.flush()?;
    let mut header = [0u8; 4];
    reader.read_exact(&mut header)?;
    let size = u32::from_le_bytes(header) as usize;
    if !(1..=LIMIT).contains(&size) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}
