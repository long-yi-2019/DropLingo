use super::*;
use crate::replay::Report as Replay;
fn probe(_: &Game, _: &dyn Fn() -> bool) -> Result<Replay, String> {
    Ok(Replay {
        menu: true,
        opening: true,
        dialogue: true,
        complete: true,
        layouts: 8,
        candidates: vec![
            "A whole line remains.".into(),
            "Not in this game.".into(),
            "A whole line remains.".into(),
            "Patreon".into(),
            "This other line stayed.".into(),
        ],
        ..Default::default()
    })
}
#[derive(Default)]
struct Data(Mutex<Vec<String>>);
impl Brain for Data {
    fn translate(
        &self,
        entries: &[Entry],
        context: &Value,
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        Ok(entries
            .iter()
            .map(|e| {
                if context["repair"] == true {
                    self.0.lock().unwrap().push(e.source.clone());
                    "原来还有这么一句。".into()
                } else if e.source.starts_with("This other") {
                    "另一句。".into()
                } else {
                    e.source.clone()
                }
            })
            .collect())
    }
    fn review(
        &self,
        _: &[Entry],
        _: &Value,
        draft: &[String],
        _: &dyn Fn() -> bool,
    ) -> Result<Vec<String>, String> {
        Ok(draft.to_vec())
    }
}
fn fixture() -> (Project, Workspace, Jobs, Data) {
    let (p, w, j, config) = setup("fast");
    fs::write(p.script(),"label start:\n    show text \"A whole line remains.\"\n    \"Patreon\"\n    \"This other line stayed.\"\n").unwrap();
    let info = j.scan(&p.exe()).unwrap();
    assert_eq!(info.count, 3, "visible screen text missing");
    let check = serde_json::to_value(info.compatibility).unwrap();
    assert_eq!(check["supplemental"], 1);
    assert_eq!(check["supplementalOccurrences"], 1);
    let model = Data::default();
    j.run_task(&w, &model, config, false, |_| {}).unwrap();
    (p, w, j, model)
}

#[test]
fn integrity_repairs_only_observed_identity_rows_and_publishes_once() {
    let (p, w, j, model) = fixture();
    let tagged = j
        .inspect_with(None, None, |_, _| {
            Ok(Replay {
                candidates: vec![
                    "{i}This was missed.{/i}".into(),
                    "fonts/Latin Bold.ttf".into(),
                ],
                ..Default::default()
            })
        })
        .unwrap();
    assert_eq!(tagged.unmatched, 1);
    let before = fs::read(p.patch()).unwrap();
    let result = j.inspect_with(Some(&w), Some("fast"), probe).unwrap();
    assert_eq!(result.repairable, 1);
    assert_eq!(result.unmatched, 2);
    assert_eq!(result.missing_keys, 0);
    assert_eq!(result.supplemental, 1);
    assert_eq!(fs::read(p.patch()).unwrap(), before);
    assert!(model.0.lock().unwrap().is_empty());
    let repaired = j.repair_visible(&w, &model, &result.ticket).unwrap();
    assert_eq!(repaired, 1);
    assert_eq!(*model.0.lock().unwrap(), ["A whole line remains."]);
    let patch = Game::open(&p.0).unwrap().read_patch().unwrap();
    assert_eq!(
        patch.translations["A whole line remains."],
        "原来还有这么一句。"
    );
    assert_eq!(patch.translations["Patreon"], "Patreon");
    assert!(j.repair_visible(&w, &model, &result.ticket).is_err());
    assert_eq!(
        j.inspect_with(Some(&w), Some("fast"), probe)
            .unwrap()
            .repairable,
        0
    );
}
#[test]
fn integrity_partial_or_unavailable_is_never_a_pass() {
    let (_p, w, j, _) = fixture();
    let a = j
        .inspect_with(Some(&w), Some("fast"), |_, _| Err("SDK unavailable".into()))
        .unwrap();
    assert!(a.playback.is_none() && !a.note.is_empty() && a.repairable == 0);
    let b = j
        .inspect_with(None, None, |_, _| {
            Ok(Replay {
                missing: 3,
                italic: 2,
                ..Default::default()
            })
        })
        .unwrap();
    assert_eq!(b.playback.as_ref().unwrap().missing, 3);
    assert!(!b.playback.unwrap().complete);
    assert_eq!(b.repairable, 0);
}
#[test]
fn integrity_no_change_after_scan_or_for_manual_rows() {
    let (p, w, j, model) = fixture();
    let report = j.inspect_with(Some(&w), Some("fast"), probe).unwrap();
    assert_eq!(report.repairable, 1);
    workspace_db(&p)
        .execute("UPDATE entries SET locked=1 WHERE id=0", [])
        .unwrap();
    assert!(j.repair_visible(&w, &model, &report.ticket).is_err());
    assert!(model.0.lock().unwrap().is_empty());
    assert_eq!(
        j.inspect_with(Some(&w), Some("fast"), probe)
            .unwrap()
            .repairable,
        0
    );
    fs::write(p.script(), "label start:\n    \"Changed\"\n").unwrap();
    assert!(j.inspect_with(Some(&w), Some("fast"), probe).is_err());
}

const PANEL: &str = r#"init python:
    stock = {"Potion": {"detail":"Restore 30% health."}, "Bread": {"detail":"Eat it."}}
screen rewards(items):
    for thing in items:
        $ row = stock[thing]
        imagebutton:
            hovered Show("tooltip", title=thing, description=row["detail"])
screen tooltip:
    text _("[title]: [description]")
label start:
    "Potion"
    "Restore 30% health."
    "Bread"
    "Eat it."
"#;

fn sample_panel(body: &str) -> (Project, Workspace, Jobs) {
    let (p, w, j, _) = setup("fast");
    fs::write(p.script(), body).unwrap();
    let g = Game::open(&p.0).unwrap();
    let rows = g
        .scan()
        .unwrap()
        .entries
        .iter()
        .map(|e| {
            let text = match e.source.as_str() {
                "Potion" => "药水",
                "Restore 30% health." => "恢复 30% 生命值。",
                "Bread" => "面包",
                "Eat it." => "吃掉它。",
                "[title]: [description]" => "[title]：[description]",
                _ => &e.source,
            };
            (e.source.clone(), text.to_owned())
        })
        .collect();
    g.install(&rows, None).unwrap();
    j.scan(&p.exe()).unwrap();
    (p, w, j)
}

#[test]
fn lookup_analysis_distinguishes_missing_lookup_and_missing_keys() {
    let (_p, w, j) = sample_panel(PANEL);
    let report = serde_json::to_value(j.inspect_with(Some(&w), None, probe).unwrap()).unwrap();
    let state = &report["translationState"];
    assert_eq!(state["ineffective"], 1);
    assert_eq!(state["repairable"], 1);
    assert_eq!(state["examples"][0]["after"], "[title!t]：[description!t]");
    assert_eq!(state["missing"], 0);
    assert_eq!(report["missingKeys"], 0);
}

#[test]
fn lookup_not_authorized_for_opaque_or_shared_templates() {
    for script in [
        PANEL.replace("title=thing","title=playername"),
        PANEL.replace("stock[thing]","stock[other]"),
        PANEL.replace("row[\"detail\"]","playername"),
        PANEL.replace("row[\"detail\"]","row[\"code\"]"),
        PANEL.replace("title=thing","title=_(thing)"),
        PANEL.replace("title=thing","title=quantity"),
        format!("{PANEL}screen other():\n    text _(\"[title]: [description]\")\n"),
        format!("{PANEL}screen debug():\n    textbutton \"test\" action Show(\"tooltip\", title=player, description=\"ID\")\n"),
        PANEL.replace("[title]:","[title!t]:"),
    ]{
        let (_p,w,j)=sample_panel(&script);
        let report=serde_json::to_value(j.inspect_with(Some(&w),None,probe).unwrap()).unwrap();
        assert_eq!(report["translationState"]["repairable"],0,"{script}");
    }
}

#[test]
fn lookup_report_distinguishes_raw_lookup_mixed_unknown() {
    let script = r#"label start:
    "Potion"
    "Bread"
screen list():
    $ a = "Potion"
    $ b = "Bread"
    text "[a]"
    text "[b!t]"
    text "[a!t]: [b]"
    text "[player]"
    $ looked = _("Potion")
    text "[looked]"
"#;
    let (p, w, j) = sample_panel(script);
    let report = serde_json::to_value(j.inspect_with(Some(&w), None, probe).unwrap()).unwrap();
    let t = &report["translationState"];
    assert_eq!(t["raw"], 1, "{t}");
    assert_eq!(t["lookup"], 2);
    assert_eq!(t["mixed"], 1);
    assert_eq!(t["unknown"], 1);
    assert_eq!(t["ineffective"], 2);
    assert_eq!(t["covered"], 2);
    assert_eq!(t["unverified"], 1);
    assert_eq!(t["repairable"], 0);
    let g = Game::open(&p.0).unwrap();
    let mut rows = g.read_patch().unwrap().translations;
    rows.remove("Potion");
    g.install(&rows, None).unwrap();
    j.scan(&p.exe()).unwrap();
    let report = serde_json::to_value(j.inspect_with(Some(&w), None, probe).unwrap()).unwrap();
    assert_eq!(report["translationState"]["missing"], 3);
}

#[test]
fn lookup_repair_offline_roundtrip_and_restore() {
    let (p, w, j) = sample_panel(PANEL);
    let game = Game::open(&p.0).unwrap();
    let base = game.read_patch().unwrap().translations;
    assert!(j.repair_lookups_with(&w, None, probe).is_err());
    let before = j.inspect_with(None, None, probe).unwrap();
    assert_eq!(before.translation_state.repairable, 1);
    let after = j.repair_lookups_with(&w, None, probe).unwrap();
    assert_eq!(after.translation_state.repaired, 1);
    assert_eq!(after.translation_state.repairable, 0);
    assert_eq!(after.translation_state.covered, 1);
    assert!(j.repair_lookups_with(&w, None, probe).is_err());
    let rendered = fs::read_to_string(p.patch()).unwrap();
    assert!(rendered.contains("[title!t]：[description!t]"));
    assert_eq!(game.read_patch().unwrap().translations, base);
    let export = |format: &str| crate::jobs::tasks::patches::ExportOptions {
        author: "A".into(),
        patch_version: "087".into(),
        format: format.into(),
        terms: vec![],
    };
    let path = p.0.join("local.dlpatch");
    j.export_package(&w, &path, export("dlpatch")).unwrap();
    let id = j.patch_state(&w).unwrap().backups[0].id.clone();
    j.restore_patch(&w, &id).unwrap();
    assert!(game.read_patch().unwrap().lookups.is_empty());
    let preview = j.preview_package(&path).unwrap();
    j.install_package(&w, &path, &preview.digest, false)
        .unwrap();
    assert_eq!(game.read_patch().unwrap().lookups.len(), 1);
    assert_eq!(game.read_patch().unwrap().translations, base);
    j.apply_fonts(&w, droplingo_core::fonts::FontSettings::uniform("original"))
        .unwrap();
    assert_eq!(game.read_patch().unwrap().lookups.len(), 1);
    j.uninstall_managed(&w).unwrap();
    assert!(!game.installed().unwrap());
}

#[test]
fn lookup_rechecks_current_script_even_when_keys_match() {
    let (p, w, j) = sample_panel(PANEL);
    let old = fs::read(p.patch()).unwrap();
    j.inspect_with(None, None, probe).unwrap();
    fs::write(p.script(), PANEL.replace("title=thing", "title=playername")).unwrap();
    assert!(j.repair_lookups_with(&w, None, probe).is_err());
    assert_eq!(fs::read(p.patch()).unwrap(), old);
}

#[test]
fn lookup_rejects_other_calls_catalog_mutations_and_hidden_sources() {
    for variant in [
        format!("{PANEL}screen toggle():\n    textbutton \"Preview\" action Show(\"tooltip\")\n"),
        format!("{PANEL}label modify:\n    $ stock[\"Bread\"][\"detail\"] = visitor\n"),
        format!("{PANEL}label modify:\n    $ stock.update(other)\n"),
        PANEL.replace("stock = {", "stock = {**custom, "),
        PANEL.replace(
            "row = stock[thing]",
            "row = stock[thing]\n        $ row[\"detail\"] = visitor",
        ),
    ] {
        let (_p, w, j) = sample_panel(&variant);
        let report = j.inspect_with(Some(&w), None, probe).unwrap();
        assert_eq!(report.translation_state.repairable, 0, "{variant}");
    }
}
#[test]
fn lookup_can_never_take_over_a_shared_key_on_package_import() {
    let (p, w, j) = sample_panel(PANEL);
    j.inspect_with(Some(&w), None, probe).unwrap();
    j.repair_lookups_with(&w, None, probe).unwrap();
    let file = p.0.join("portable.dlpatch");
    j.export_package(
        &w,
        &file,
        crate::jobs::tasks::patches::ExportOptions {
            author: "A".into(),
            patch_version: "087".into(),
            format: "dlpatch".into(),
            terms: vec![],
        },
    )
    .unwrap();
    let (q, workspace, target) = sample_panel(&PANEL.replace("title=thing", "title=player"));
    let preview = target.preview_package(&file).unwrap();
    target
        .install_package(&workspace, &file, &preview.digest, false)
        .unwrap();
    assert!(Game::open(&q.0)
        .unwrap()
        .read_patch()
        .unwrap()
        .lookups
        .is_empty());
    assert!(!fs::read_to_string(q.patch()).unwrap().contains("title!t"));
}

#[test]
fn lookup_missing_example_precedes_unresolved_display_values() {
    let mut script = String::from("label start:\n    \"Elixir\"\nscreen shop():\n");
    for i in 0..35 {
        script.push_str(&format!("    text \"[quantity{i}]\"\n"));
    }
    script.push_str("    $ chosen = \"Elixir\"\n    text \"[chosen!t]\"\n");
    let (_p, w, j) = sample_panel(&script);
    let report = serde_json::to_value(j.inspect_with(Some(&w), None, probe).unwrap()).unwrap();
    let state = &report["translationState"];
    assert_eq!(state["missing"], 1);
    assert_eq!(state["examples"][0]["source"], "[chosen!t]");
    assert_eq!(state["examples"].as_array().unwrap().len(), 30);
}
