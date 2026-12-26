use droplingo_core::Scan;
use std::collections::HashMap;

/// Select occurrences first. Even AI analysis and optional neighbors must
/// be built from the selected corpus only (no holdout data or unrelated UI).
pub fn select(scan: &Scan, script_only: bool, offset: usize, count: usize) -> Result<Scan, String> {
    let mut out = Scan::default();
    let mut remap = HashMap::new();
    for (i, entry) in scan
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !script_only || e.file == "script.rpy")
        .skip(offset)
        .take(count)
    {
        remap.insert(i, out.entries.len());
        out.entries.push(entry.clone());
        out.scenes.push(scan.scenes[i].clone());
    }
    if out.entries.is_empty() {
        return Err("所选语料为空。".into());
    }
    for scene in &mut out.scenes {
        scene.previous = scene.previous.and_then(|i| remap.get(&i).copied());
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    use droplingo_core::{Entry, Scene};
    #[test]
    fn withheld_windows_cannot_leak_into_training_or_the_reverse() {
        let scan = Scan {
            entries: (0..100)
                .map(|i| Entry {
                    source: format!("original {i}"),
                    file: "script.rpy".into(),
                    line: i,
                    kind: droplingo_core::Kind::Dialogue,
                    speaker: None,
                })
                .collect(),
            scenes: (0..100usize)
                .map(|i| Scene {
                    previous: i.checked_sub(1),
                    ..Scene::default()
                })
                .collect(),
            ..Default::default()
        };
        let dev = select(&scan, true, 0, 80).unwrap();
        let holdout = select(&scan, true, 80, 20).unwrap();
        assert_eq!(dev.entries.len(), 80);
        assert_eq!(holdout.entries.len(), 20);
        assert!(holdout.scenes[0].previous.is_none());
        assert_eq!(holdout.scenes[1].previous, Some(0));
        assert!(select(&scan, true, 100, 1).is_err());
    }
}
