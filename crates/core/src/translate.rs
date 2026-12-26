use crate::{Entry, Translator};
use std::collections::{BTreeMap, HashSet};

pub const CANCELLED: &str = "已取消汉化。";

/// One mapping per original string, as required by Ren'Py's string table.
/// Keep the first occurrence's context, in script order, when making batches.
pub fn translate(
    entries: &[Entry],
    service: &mut dyn Translator,
    batch_size: usize,
) -> Result<BTreeMap<String, String>, String> {
    translate_with_progress(entries, service, batch_size, |_, _| {}, || false)
}

/// Report unique validated lines, initially zero and then once per completed
/// batch. The caller publishes only the complete returned map.
pub fn translate_with_progress(
    entries: &[Entry],
    service: &mut dyn Translator,
    batch_size: usize,
    mut progress: impl FnMut(usize, usize),
    cancelled: impl Fn() -> bool,
) -> Result<BTreeMap<String, String>, String> {
    if batch_size == 0 || entries.is_empty() {
        return Err("没有可翻译的条目，或批次大小为零".into());
    }
    let mut seen = HashSet::new();
    let unique: Vec<_> = entries
        .iter()
        .filter(|e| seen.insert(&e.source))
        .cloned()
        .collect();
    let mut translations = BTreeMap::new();
    progress(0, unique.len());
    for batch in unique.chunks(batch_size) {
        let at = |entry: &Entry, err: &str| format!("{}:{}  {err}", entry.file, entry.line);
        let response = service.translate_cancellable(batch, &cancelled);
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let response = response.map_err(|e| at(&batch[0], &e))?;
        if response.len() != batch.len() {
            return Err(at(&batch[0], "模型返回的译文数量与请求不符"));
        }
        for (entry, target) in batch.iter().zip(response) {
            crate::validate(&entry.source, &target).map_err(|e| at(entry, &e))?;
            translations.insert(entry.source.clone(), target);
        }
        progress(translations.len(), unique.len());
    }
    if cancelled() {
        return Err(CANCELLED.into());
    }
    Ok(translations)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo {
        sizes: Vec<usize>,
        limit: usize,
    }
    impl Translator for Echo {
        fn translate(&mut self, batch: &[Entry]) -> Result<Vec<String>, String> {
            self.sizes.push(batch.len());
            Ok(batch
                .iter()
                .take(self.limit)
                .map(|e| format!("译{}", e.source))
                .collect())
        }
    }

    fn line(src: &str) -> Entry {
        Entry {
            source: src.into(),
            file: "scene.rpy".into(),
            line: 42,
            kind: crate::Kind::Dialogue,
            speaker: Some("a".into()),
        }
    }

    #[test]
    fn progress_counts_unique_entries_only_after_a_complete_batch_validates() {
        let mut service = Echo {
            sizes: vec![],
            limit: 2,
        };
        let entries = ["A", "B", "A", "C"].map(line);
        let mut reports = vec![];
        translate_with_progress(
            &entries,
            &mut service,
            2,
            |done, total| reports.push((done, total)),
            || false,
        )
        .unwrap();
        assert_eq!(reports, [(0, 3), (2, 3), (3, 3)]);

        let mut service = crate::MockTranslator(BTreeMap::from([
            ("A".into(), "正常".into()),
            ("B".into(), "错误 [missing]".into()),
        ]));
        reports.clear();
        translate_with_progress(
            &entries,
            &mut service,
            2,
            |done, total| reports.push((done, total)),
            || false,
        )
        .unwrap_err();
        assert_eq!(reports, [(0, 3)]);
    }

    #[test]
    fn cancellation_stops_before_next_request_and_discards_the_last_batch() {
        for stop in 0..=2 {
            let mut service = Echo {
                sizes: vec![],
                limit: 1,
            };
            let entries = ["A", "B"].map(line);
            let cancelled = std::cell::Cell::new(false);
            let failure = translate_with_progress(
                &entries,
                &mut service,
                1,
                |done, _| cancelled.set(done == stop),
                || cancelled.get(),
            )
            .unwrap_err();
            assert!(failure.contains("取消"));
            assert_eq!(service.sizes.len(), stop);
        }
    }

    #[test]
    fn batches_only_first_occurrences_and_handles_a_short_final_batch() {
        let entries = ["A", "B", "A", "C"].map(line);
        let mut service = Echo {
            sizes: vec![],
            limit: 2,
        };
        let actual = translate(&entries, &mut service, 2).unwrap();
        assert_eq!(actual.len(), 3);
        assert_eq!(actual["A"], "译A");
        assert_eq!(actual["C"], "译C");
        assert_eq!(service.sizes, [2, 1]);
    }

    #[test]
    fn rejects_missing_results_and_invalid_sizes() {
        let mut service = Echo {
            sizes: vec![],
            limit: 1,
        };
        assert!(translate(&[line("A"), line("B")], &mut service, 2).is_err());
        assert!(translate(&[line("A")], &mut service, 0).is_err());
        assert!(translate(&[], &mut service, 5).is_err());
    }

    #[test]
    fn corrupt_control_stops_following_batches_and_identifies_line() {
        struct Damaged(usize);
        impl Translator for Damaged {
            fn translate(&mut self, _: &[Entry]) -> Result<Vec<String>, String> {
                self.0 += 1;
                Ok(vec!["破损".into()])
            }
        }
        let mut bad = Damaged(0);
        let err = translate(&[line("Hi [name]"), line("next")], &mut bad, 1).unwrap_err();
        assert!(err.contains("scene.rpy:42"));
        assert_eq!(bad.0, 1);
    }
}
