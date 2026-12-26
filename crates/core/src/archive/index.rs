//! A typed reader for the SDK's dictionary of file names and fragment lists.
//! It accepts a small grammar instead of interpreting the pickle machine.
//! The only memo references we resolve are immutable literal prefix bytes.
use super::{Members, Part, HEADER};
use std::{collections::BTreeMap, sync::Arc};

const INVALID: &str = "RPA 索引损坏或使用了不支持的数据指令。";
const MAX_ENTRIES: usize = 250_000;
const MAX_PARTS: usize = 500_000;
const MAX_MEMBER_PARTS: usize = 4096;
const MAX_NAME: usize = 4096;

type Parsed<T> = Result<T, &'static str>;

pub(super) fn parse(data: &[u8], key: u64, index_at: u64) -> Parsed<Members> {
    let [0x80, 3..=5, body @ ..] = data else {
        return Err(INVALID);
    };
    let mut reader = Reader {
        rest: body,
        frame: None,
        memo_size: 0,
        prefixes: BTreeMap::new(),
        parts: 0,
    };
    let mut members = Members::new();
    reader.expect(b'}')?; // EMPTY_DICT
    reader.memo(None)?;
    while !reader.eat(b'.')? {
        let many = reader.eat(b'(')?;
        loop {
            if members.len() >= MAX_ENTRIES {
                return Err("RPA 索引中的文件过多。");
            }
            let name = reader.name()?;
            let parts = reader.segments(key, index_at, super::script(&name))?;
            if members.insert(name, parts).is_some() {
                return Err("RPA 索引中存在重复路径。");
            }
            if !many || reader.peek()? == b'u' {
                break;
            }
        }
        reader.expect(if many { b'u' } else { b's' })?; // SETITEMS / SETITEM
    }
    if !reader.rest.is_empty() {
        return Err(INVALID);
    }
    Ok(members)
}

struct Reader<'a> {
    rest: &'a [u8],
    frame: Option<usize>,
    memo_size: u32,
    prefixes: BTreeMap<u32, Arc<[u8]>>,
    parts: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Parsed<&'a [u8]> {
        let (bytes, rest) = self.rest.split_at_checked(count).ok_or(INVALID)?;
        if let Some(remaining) = &mut self.frame {
            *remaining = remaining.checked_sub(count).ok_or(INVALID)?;
        }
        self.rest = rest;
        Ok(bytes)
    }

    fn byte(&mut self) -> Parsed<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Parsed<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn peek(&mut self) -> Parsed<u8> {
        // Only a new opcode may start outside a completed frame, never an operand.
        if self.frame == Some(0) {
            self.frame = None;
        }
        if self.frame.is_none() && self.rest.first() == Some(&0x95) {
            // FRAME
            self.byte()?;
            let len = u64::from_le_bytes(self.take(8)?.try_into().unwrap());
            if len == 0 || len > self.rest.len() as u64 {
                return Err(INVALID);
            }
            self.frame = Some(len as usize);
        }
        self.rest.first().copied().ok_or(INVALID)
    }

    fn eat(&mut self, expected: u8) -> Parsed<bool> {
        if self.peek()? == expected {
            self.byte()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect(&mut self, expected: u8) -> Parsed<()> {
        self.eat(expected)?.then_some(()).ok_or(INVALID)
    }

    fn memo(&mut self, prefix: Option<Arc<[u8]>>) -> Parsed<()> {
        let slot = match self.peek()? {
            0x94 => {
                self.byte()?;
                self.memo_size
            } // MEMOIZE
            b'q' => {
                self.byte()?;
                self.byte()? as u32
            } // BINPUT
            b'r' => {
                self.byte()?;
                self.u32()?
            } // LONG_BINPUT
            _ => return Ok(()),
        };
        if slot != self.memo_size {
            return Err(INVALID);
        }
        if let Some(bytes) = prefix {
            self.prefixes.insert(slot, bytes);
        }
        self.memo_size += 1;
        Ok(())
    }

    fn literal(&mut self) -> Parsed<(&'a [u8], bool)> {
        let kind = self.peek()?;
        self.byte()?;
        let count = match kind {
            0x8c | b'C' => self.byte()? as usize,
            b'X' | b'B' => self.u32()? as usize,
            _ => return Err(INVALID),
        };
        Ok((self.take(count)?, matches!(kind, 0x8c | b'X')))
    }

    fn name(&mut self) -> Parsed<String> {
        let (bytes, unicode) = self.literal()?;
        let name = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
        if !unicode
            || name.len() > MAX_NAME
            || name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name
                .split('/')
                .any(|s| s.is_empty() || s.ends_with(['.', ' ']))
        {
            return Err("RPA 索引含有不安全或无效的相对路径。");
        }
        self.memo(None)?;
        Ok(name.to_owned())
    }

    fn number(&mut self) -> Parsed<u64> {
        let opcode = self.peek()?;
        self.byte()?;
        match opcode {
            b'K' => Ok(self.byte()? as u64),
            b'M' => Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()) as u64),
            b'J' => {
                let n = self.u32()?;
                (n <= i32::MAX as u32).then_some(n as u64).ok_or(INVALID)
            }
            0x8a => {
                // LONG1, signed little-endian with optional zero sign byte
                let count = self.byte()? as usize;
                let bytes = self.take(count)?;
                if bytes.last().is_some_and(|b| b & 0x80 != 0) {
                    return Err(INVALID);
                }
                let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
                let mut value = [0u8; 8];
                value
                    .get_mut(..bytes.len())
                    .ok_or(INVALID)?
                    .copy_from_slice(bytes);
                Ok(u64::from_le_bytes(value))
            }
            _ => Err(INVALID),
        }
    }

    fn prefix(&mut self) -> Parsed<Arc<[u8]>> {
        if matches!(self.peek()?, b'h' | b'j') {
            let slot = if self.byte()? == b'h' {
                self.byte()? as u32
            } else {
                self.u32()?
            };
            return self.prefixes.get(&slot).cloned().ok_or(INVALID);
        }
        let (raw, unicode) = self.literal()?;
        let prefix: Arc<[u8]> = if unicode {
            std::str::from_utf8(raw)
                .map_err(|_| INVALID)?
                .chars()
                .map(|c| u8::try_from(c).map_err(|_| INVALID))
                .collect::<Parsed<Vec<_>>>()?
                .into()
        } else {
            raw.into()
        };
        self.memo(Some(prefix.clone()))?;
        Ok(prefix)
    }

    fn segments(&mut self, key: u64, index_at: u64, keep: bool) -> Parsed<Vec<Part>> {
        self.expect(b']')?; // EMPTY_LIST
        self.memo(None)?;
        let mut result = Vec::new();
        let initial = self.parts;
        let mut has_prefix = None;
        loop {
            let many = self.eat(b'(')?;
            loop {
                self.parts += 1;
                if self.parts > MAX_PARTS || self.parts - initial > MAX_MEMBER_PARTS {
                    return Err("RPA 索引中的文件分片过多。");
                }
                let offset = self.number()? ^ key;
                let len = self.number()? ^ key;
                if offset < HEADER as u64 || offset > index_at || len > index_at - offset {
                    return Err("RPA 文件分片超出数据区域。");
                }
                let prefix = if self.eat(0x86)? {
                    // TUPLE2
                    None
                } else {
                    let bytes = self.prefix()?;
                    self.expect(0x87)?; // TUPLE3
                    Some(bytes)
                };
                self.memo(None)?;
                // Ren'Py selects one tuple format per member, using the first part.
                if *has_prefix.get_or_insert(prefix.is_some()) != prefix.is_some() {
                    return Err(INVALID);
                }
                if keep {
                    result.push(Part {
                        offset,
                        len,
                        prefix,
                    });
                }
                if !many || self.peek()? == b'e' {
                    break;
                }
            }
            self.expect(if many { b'e' } else { b'a' })?; // APPENDS / APPEND
            if self.peek()? != b'(' && !matches!(self.peek()?, b'K' | b'M' | b'J' | 0x8a) {
                return Ok(result);
            }
        }
    }
}
