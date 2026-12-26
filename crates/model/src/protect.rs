//! Lossless Ren'Py controls for model requests. Use the engine validator's
//! byte ranges, not a second grammar. Only the current request owns the map.
use droplingo_core::{control_ranges, Entry};
use serde_json::Value;
use std::fmt::Write;

pub(super) const INSTRUCTION: &str = "\n⟦数字⟧是不可译的占位符。按各条 source 原样、原序逐个复制到对应译文，不能跨条挪用、增删、改写或自行补全标签。";
pub(super) const REPAIR: &str =
    "\n本次为补译。逐项核对 source 的控制符及阿拉伯数字，保留原样和重复次数，不省略、不写成汉字。";

#[derive(PartialEq, Eq)]
pub(super) struct Map<'a> {
    start: usize,
    controls: Vec<&'a str>,
}

impl<'a> Map<'a> {
    fn encode(text: &'a str, start: usize) -> Result<(String, Self), String> {
        let mut map = Self {
            start,
            controls: Vec::new(),
        };
        let mut out = String::with_capacity(text.len());
        let mut offset = 0;
        for span in control_ranges(text)? {
            map.literal(&text[offset..span.start], &mut out);
            offset = span.end;
            map.marker(&text[span], &mut out);
        }
        map.literal(&text[offset..], &mut out);
        Ok((out, map))
    }

    // Literal brackets in the story are escaped with their own markers.
    // Decoding makes a single pass so restored text can never expand again.
    fn literal(&mut self, text: &'a str, out: &mut String) {
        let mut offset = 0;
        for (index, bracket) in text.match_indices(['⟦', '⟧']) {
            out.push_str(&text[offset..index]);
            self.marker(bracket, out);
            offset = index + bracket.len();
        }
        out.push_str(&text[offset..]);
    }

    fn marker(&mut self, value: &'a str, out: &mut String) {
        write!(out, "⟦{}⟧", self.start + self.controls.len()).unwrap();
        self.controls.push(value);
    }

    pub(super) fn restore(&self, mut text: &str) -> Option<String> {
        let mut out = String::with_capacity(text.len());
        for (index, original) in self.controls.iter().enumerate() {
            let (before, tail) = text.split_once('⟦')?;
            let (number, after) = tail.split_once('⟧')?;
            if before.contains('⟧') || number != (self.start + index).to_string() {
                return None;
            }
            out.push_str(before);
            out.push_str(original);
            text = after;
        }
        if text.contains(['⟦', '⟧']) {
            return None;
        }
        out.push_str(text);
        Some(out)
    }
}

/// Assign each row a disjoint range. The draft must use exactly the same
/// controls as its source. Never place a lookup table in the model context.
pub(super) fn apply<'a>(
    batch: &'a [Entry],
    draft: Option<&[String]>,
    items: &mut [Value],
) -> Result<Vec<Map<'a>>, String> {
    let mut maps = Vec::with_capacity(batch.len());
    let mut start = 0;
    for (id, (row, entry)) in items.iter_mut().zip(batch).enumerate() {
        let (masked, map) = Map::encode(&entry.source, start)?;
        row["source"] = Value::String(masked);
        if let Some(draft) = draft {
            let (masked, check) = Map::encode(&draft[id], start)?;
            if check != map {
                return Err("复查草稿的控制符与原文不符。".into());
            }
            row["draft"] = Value::String(masked);
        }
        start += map.controls.len();
        maps.push(map);
    }
    if start == 0 {
        maps.clear();
    }
    Ok(maps)
}

#[cfg(test)]
#[test]
#[ignore = "requires the local V0.8.2 game scan; reads only, no network"]
fn offline_game_controls_round_trip() {
    use std::{collections::HashSet, fs, path::Path};

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/v082-trial/scan.json");
    let scan: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let unique: HashSet<_> = scan["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["source"].as_str().unwrap())
        .collect();
    assert_eq!(unique.len(), 45719);
    let mut protected = 0;
    let mut controls = 0;
    let mut max_controls = 0;
    for source in unique {
        let (masked, map) = Map::encode(source, controls).unwrap();
        let restored = map.restore(&masked).expect("exact placeholder order");
        // Keep game text out of failure diagnostics.
        assert!(restored == source);
        droplingo_core::validate(source, &restored).unwrap();
        if !map.controls.is_empty() {
            protected += 1;
            max_controls = max_controls.max(map.controls.len());
            controls += map.controls.len();
            let truncated = masked.replacen('⟦', "", 1);
            assert!(map.restore(&truncated).is_none());
        }
    }
    println!("protected={protected}, total controls={controls}, max per row={max_controls}");
    assert!(protected > 0);
}
