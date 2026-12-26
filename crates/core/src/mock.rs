use crate::{Entry, Translator};
use std::collections::BTreeMap;

/// An exact, offline translation provider. Missing data must never look successful.
pub struct MockTranslator(pub BTreeMap<String, String>);

impl Translator for MockTranslator {
    fn translate(&mut self, batch: &[Entry]) -> Result<Vec<String>, String> {
        batch
            .iter()
            .map(|e| {
                self.0
                    .get(&e.source)
                    .cloned()
                    .ok_or_else(|| format!("离线词典缺少 {}:{} 的条目", e.file, e.line))
            })
            .collect()
    }
}
