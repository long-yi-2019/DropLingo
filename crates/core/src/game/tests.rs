use super::*;
use flate2::{write::ZlibEncoder, Compression};
use std::{
    cell::Cell,
    io::Write,
    sync::atomic::{AtomicU32, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "DropLingo 扫描 {}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("game")).unwrap();
        Fixture(root)
    }

    fn write(&self, rel: &str, data: &[u8]) {
        let path = self.0.join("game").join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn archive(&self, rel: &str, name: &str, data: &[u8]) {
        // A single (offset, length) index entry in an RPA-3.0 archive.
        let mut bytes = format!("RPA-3.0 {:016x} 00000000\n", 34 + data.len()).into_bytes();
        bytes.extend_from_slice(data);
        let mut index = ZlibEncoder::new(bytes, Compression::default());
        index.write_all(b"\x80\x05}\x8c").unwrap();
        index.write_all(&[name.len() as u8]).unwrap();
        index.write_all(name.as_bytes()).unwrap();
        index
            .write_all(&[
                b']',
                b'K',
                34,
                b'K',
                data.len() as u8,
                0x86,
                b'a',
                b's',
                b'.',
            ])
            .unwrap();
        self.write(rel, &index.finish().unwrap());
    }

    fn game(&self) -> Game {
        Game::open(&self.0).unwrap()
    }

    fn error(&self) -> String {
        self.game().scan().err().expect("expected scan to fail")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "run scripts/test-distributions.py --prepare-only --output target/v03-fixtures first"]
fn scans_sdk_distributions_like_source() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/v03-fixtures");
    for name in ["hello", "japanese"] {
        let scan = |layout: &str| {
            let game = Game::open(&fixtures.join(name).join(layout)).unwrap();
            let result = game
                .scan()
                .unwrap_or_else(|e| panic!("{name}/{layout} {e}"));
            let expected = match layout {
                "archive" => (1, 1),
                "mixed" => (2, 1),
                "compiled" => (0, 1),
                _ => (0, 0),
            };
            assert_eq!((result.archives, result.compiled), expected);
            if layout == "mixed" {
                assert_eq!(result.warnings.len(), 2);
                assert!(result
                    .entries
                    .iter()
                    .any(|e| e.file.contains("patch.rpa") && e.file.contains("script.rpyc")));
                assert!(result.entries.iter().any(|e| e.file == "cast.rpy"));
            }
            let mut entries = result.entries;
            assert!(entries.iter().all(|e| !e.file.is_empty() && e.line > 0));
            entries.sort_by(|a, b| a.source.cmp(&b.source));
            entries
                .into_iter()
                .map(|e| (e.source, e.kind, e.speaker))
                .collect::<Vec<_>>()
        };
        let plain = scan("source");
        for layout in ["archive", "compiled", "mixed"] {
            assert_eq!(scan(layout), plain, "{name}/{layout}");
        }
    }
}

const SCRIPT: &[u8] = b"label start:\n    \"Hello!\"\n";

#[test]
fn precheck_default_table_module_keeps_story_and_excludes_all_shared_keys() {
    let f = Fixture::new();
    f.write(
        "script.rpy",
        b"label start:\n    \"Before\"\n    \"Shared\"\n    \"Shared\"\n    \"After\"\n",
    );
    f.write(
        "tl/None/common.rpym",
        b"translate None strings:\n    old \"Shared\"\n    new \"Existing\"\n",
    );
    let result = f.game().scan().unwrap();
    assert_eq!(
        result
            .entries
            .iter()
            .map(|e| e.source.as_str())
            .collect::<Vec<_>>(),
        ["Before", "After"]
    );
    assert_eq!(result.scenes.len(), 2);
    assert_eq!(result.scenes[1].previous, Some(0));
    assert_eq!((result.occurrences, result.original_unique), (4, 3));
    assert_eq!(result.excluded, ["Shared"]);
}

#[test]
fn precheck_reindexes_branch_heads_without_borrowing_a_sibling_choice() {
    let f = Fixture::new();
    f.write(
        "start.rpy",
        br#"label start:
    "Protected"
    menu:
        "East":
            "Garden"
        "Protected":
            "Woods"
            "Climb"
        "West":
            "Beach"
"#,
    );
    f.write(
        "tl/None/common.rpym",
        b"translate None strings:\n    old 'Protected'\n    new 'Existing'\n",
    );
    let scan = f.game().scan().unwrap();
    let heads = scan
        .scenes
        .iter()
        .map(|s| scan.entries[s.branch - 1].source.as_str())
        .collect::<Vec<_>>();
    assert_eq!(heads, ["East", "East", "Woods", "Woods", "West", "West"]);
    assert_eq!(scan.scenes[2].previous, None);
    assert_eq!(scan.scenes[3].previous, Some(2));
}

#[test]
fn precheck_keeps_distinct_languages_and_exactly_decodes_default_keys() {
    let f = Fixture::new();
    f.write(
        "start.rpy",
        br#"label start:
    "Back"
    "back"
    "Next"
    "Continue"
    "Leave"
    "Last"
"#,
    );
    f.write(
        "patch.rpy",
        br#"translate None strings:
    old "B\x61ck"
    new "Translation"
translate spanish strings:
    old "Next"
    new "Otro"
translate None strings:
    old "Cont\u0069nue"
    new "Translation"
"#,
    );
    f.write(
        "start.rpym",
        b"translate None strings:\n    old 'Leave'\n    new 'Done'\n",
    );
    f.write("start.rpymc", b"old compiled cache");
    let result = f.game().scan().unwrap();
    assert_eq!(result.excluded, ["Back", "Continue", "Leave"]);
    assert_eq!(
        result
            .entries
            .iter()
            .map(|e| e.source.as_str())
            .collect::<Vec<_>>(),
        ["back", "Next", "Last"]
    );
    assert_eq!(
        result.scenes.iter().map(|s| s.previous).collect::<Vec<_>>(),
        [None, Some(0), Some(1)]
    );
}

#[test]
fn precheck_blocks_duplicate_and_unresolved_registration_before_translation() {
    for extra in [
        "translate None strings:\n    old 'Elsewhere'\n    new 'Other'\n",
        "translate None strings:\n    old key\n    new 'Other'\n",
        "translate None strings:\n    old 'Incomplete'\n",
        "translate None strings:\n    new 'Incomplete'\n",
        "translate None strings:\n    old 'Name'\n    new ('Hi' + key)\n",
        "init python:\n    renpy.translation.add_string_translation(None, key, value, None)",
    ] {
        let f = Fixture::new();
        f.write("story.rpy", SCRIPT);
        f.write(
            "a.rpy",
            b"translate None strings:\n    old 'Elsewhere'\n    new 'Taken'\n",
        );
        f.write("z.rpym", extra.as_bytes());
        let message = f.error();
        assert!(message.contains("z.rpym"), "{message}");
    }
}

#[test]
fn precheck_includes_both_loose_and_archived_compiled_modules() {
    let f = Fixture::new();
    f.write("script.rpy", SCRIPT);
    f.write("tl/None/common.rpymc", b"broken");
    f.archive("assets.rpa", "strings.rpymc", b"bad");
    let message = f.error();
    assert!(
        message.contains("tl/None/common.rpymc") && message.contains("assets.rpa!strings.rpymc"),
        "{message}"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "Requires prepared worker and normal Windows AppContainer support"]
fn precheck_deferred_notices_need_both_engine_and_script_approval() {
    let f = Fixture::new();
    f.write("script.rpy", SCRIPT);
    // Inert protocol-2 fixture. Metadata has two property notices, AST is empty.
    let data=b"\x80\x02}q\x00(X\x03\x00\x00\x00keyq\x01X\x08\x00\x00\x00unlockedq\x02X\x07\x00\x00\x00versionq\x03J\xf8VL\x00X\x15\x00\x00\x00deferred_parse_errorsq\x04}q\x05X\x1c\x00\x00\x00check_conflicting_propertiesq\x06]q\x07(X\x01\x00\x00\x00Aq\x08X\x01\x00\x00\x00Bq\tesu]q\n\x86q\x0b.";
    let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
    z.write_all(data).unwrap();
    let payload = z.finish().unwrap();
    let mut bytes = b"RENPY RPC2".to_vec();
    for n in [2u32, 46, payload.len() as u32, 0, 0, 0, 0, 0, 0] {
        bytes.extend(n.to_le_bytes());
    }
    bytes.extend(payload);
    bytes.extend([0; 16]);
    f.write("room.rpyc", &bytes);
    let engine = f.0.join("renpy");
    fs::create_dir(&engine).unwrap();
    assert!(f.error().contains("room.rpyc"));
    fs::write(
        engine.join("config.py"),
        "check_conflicting_properties = False",
    )
    .unwrap();
    assert!(f.error().contains("room.rpyc"));
    fs::write(engine.join("parser.py"),"if renpy.config.check_conflicting_properties:\n    release(\"check_conflicting_properties\")\nelse:\n    pop(\"check_conflicting_properties\")").unwrap();
    let scan = f.game().scan().unwrap();
    assert!(scan
        .warnings
        .iter()
        .any(|s| s.contains("room.rpyc") && s.contains('2')));
    f.write(
        "strict.rpy",
        b"define config.check_conflicting_properties = True",
    );
    assert!(f.error().contains("room.rpyc"));
    f.write(
        "strict.rpy",
        b"define config.check_conflicting_properties = package.option",
    );
    assert!(f.error().contains("room.rpyc"));
    f.write("strict.rpy", b"# no local override");
    fs::write(
        engine.join("config.py"),
        "check_conflicting_properties = True",
    )
    .unwrap();
    assert!(f.error().contains("room.rpyc"));
}

#[test]
fn precheck_detects_indirect_property_overrides_without_flagging_dialogue() {
    for (script, expected) in [
        (
            r#"$ config.__dict__['check_conflicting_properties'] = True"#,
            true,
        ),
        (
            r#"$ setattr(config, 'check_conflicting_properties', True)"#,
            true,
        ),
        (r#"$ config.check_conflicting_properties = False"#, false),
        (r#""check_conflicting_properties""#, false),
    ] {
        let mut collector = extract::Collector::new(&|| false);
        collector.scan("script.rpy", script, false).unwrap();
        assert_eq!(collector.tables.property_override, expected, "{script}");
    }
}

#[test]
fn precheck_reports_bad_scripts_together_instead_of_stopping_at_first() {
    let f = Fixture::new();
    f.write("script.rpy", SCRIPT);
    f.write("first.rpyc", b"damaged");
    f.write("last.rpyc", b"bad");
    f.write("other.rpy", b"\"unclosed");
    let error = f.error();
    for name in ["first.rpyc", "last.rpyc", "other.rpy"] {
        assert!(error.contains(name), "{error}");
    }
}

#[test]
fn scene_flow_keeps_nested_choices_separate_and_links_static_jumps_and_calls() {
    let f = Fixture::new();
    f.write(
        "a.rpy",
        r#"label start:
    "At the gate"
    menu:
        "入る":
            "Inside"
            if danger:
                "Don't!"
            else:
                "Welcome!"
            "We entered."
            jump .hall
        "帰る":
            "Outside"
            call bus from _call_bus
            "On the way"
    "After the choice"
label .hall:
    "The hall"
    jump expression "bus"
    "Unreachable"
"#
        .as_bytes(),
    );
    f.write("b.rpy", b"label bus:\n    \"Home\"\n    return\n");
    let scan = f.game().scan().unwrap();
    assert_eq!(scan.entries.len(), 13);
    assert_eq!(scan.scenes.len(), scan.entries.len());
    let labels = &scan.scenes;
    assert_eq!(labels[2].name, "start");
    assert_eq!(labels[10].name, "start.hall");
    assert_eq!(labels[12].name, "bus");
    assert_ne!(labels[1].branch, labels[6].branch);
    assert_ne!(labels[3].branch, labels[4].branch);
    assert_eq!(labels[1].branch, labels[2].branch);
    assert_eq!(
        labels.iter().map(|s| s.previous).collect::<Vec<_>>(),
        [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(2),
            Some(2),
            Some(0),
            Some(6),
            Some(7),
            Some(0),
            Some(5),
            None,
            Some(7)
        ]
    );
}

#[test]
fn shared_jump_target_does_not_assume_the_last_branch() {
    let f = Fixture::new();
    f.write(
        "a.rpy",
        br#"label a:
    menu:
        "Sea":
            jump end
        "Train":
            jump end
label end:
    "See you later!"
"#,
    );
    let scan = f.game().scan().unwrap();
    assert_eq!(scan.scenes[2].previous, None);
}

#[test]
fn a_broken_archive_or_compiled_script_stops_even_a_partial_scan() {
    for (path, data) in [
        ("audio.rpa", b"RPA-2.0 unsupported".as_slice()),
        ("scripts.rpa", b"RPA-3.0 corrupt"),
        ("chapter/2.rpyc", b"invalid"),
        ("tl/ja/strings.rpyc", b"invalid"),
    ] {
        let f = Fixture::new();
        f.write("script.rpy", SCRIPT);
        f.write(path, data);
        let error = f.error();
        assert!(error.contains(path), "{error}");
    }
}

#[test]
fn ren_py_patch_collision_blocks_scan_and_preflight_at_game_root_only() {
    let fixture = Fixture::new();
    fixture.write("story.rpy", SCRIPT);
    fixture.write("chapter/zz_droplingo_ren.py", b"# separate stem");
    let game = fixture.game();
    game.scan().unwrap();
    game.preflight(None).unwrap();
    fixture.write("zz_droplingo_ren.py", b"# alternate source");
    let error = fixture.error();
    assert!(error.contains("zz_droplingo_ren.py") && error.contains("冲突"));
    assert!(game
        .preflight(None)
        .unwrap_err()
        .contains("zz_droplingo_ren.py"));
}

#[test]
fn ren_py_collision_after_preflight_preserves_patch_and_allows_uninstall() {
    let fixture = Fixture::new();
    let game = fixture.game();
    let translations = std::collections::BTreeMap::from([("Hello!".into(), "你好！".into())]);
    let (patch, revision) = game.install_checked(&translations, None, None).unwrap();
    let original = fs::read(&patch).unwrap();
    game.preflight(Some(revision)).unwrap();
    fixture.write("zz_droplingo_ren.py", b"# alternate source");
    let update = std::collections::BTreeMap::from([("Hello!".into(), "您好！".into())]);
    assert!(game.install_checked(&update, None, Some(revision)).is_err());
    assert_eq!(fs::read(&patch).unwrap(), original);
    game.uninstall_checked(revision).unwrap();
    assert!(!patch.exists());
    assert!(game.install_checked(&update, None, None).is_err());
    assert!(!patch.exists());
    assert_eq!(
        fs::read(game.directory().join("zz_droplingo_ren.py")).unwrap(),
        b"# alternate source"
    );
    assert!(!game.directory().join(".droplingo-install.tmp").exists());
}

#[test]
fn reserved_patch_names_in_archives_stop_before_translation() {
    for path in ["zz_droplingo.rpy", "ZZ_DROPLINGO.rpyc"] {
        let f = Fixture::new();
        f.write("script.rpy", SCRIPT);
        f.archive("data.rpa", path, b"bad");
        let error = f.error();
        assert!(error.contains(path) && error.contains("补丁"), "{error}");
    }
}

#[test]
fn case_ambiguity_is_not_silently_merged() {
    let f = Fixture::new();
    f.write("chapter/story.rpy", SCRIPT);
    f.archive("a.rpa", "chapter/Story.rpyc", b"bad");
    let error = f.error();
    assert!(error.contains("大小写"), "{error}");
}

#[test]
fn japanese_paths_colliding_after_nfc_are_ambiguous() {
    let f = Fixture::new();
    f.write("序章/が.rpy", SCRIPT);
    f.archive("本編.rpa", "序章/か\u{3099}.rpyc", b"bad");
    let error = f.error();
    assert!(
        error.contains("冲突") && error.contains("序章/が") && error.contains("本編.rpa"),
        "{error}"
    );
}

#[test]
fn source_wins_over_its_cache_and_the_cache_shadows_an_archive() {
    let f = Fixture::new();
    f.write("chapter/script.rpy", SCRIPT);
    f.write("chapter/script.rpyc", b"stale");
    f.archive("base.rpa", "chapter/script.rpyc", b"ignored");
    f.archive("audio.rpa", "music.ogg", b"ignored");
    f.archive("source.rpa", "story.rpy", SCRIPT);
    let result = f.game().scan().unwrap();
    assert_eq!((result.archives, result.compiled), (3, 0));
    assert_eq!(result.entries.len(), 1);
    assert_eq!(result.entries[0].file, "chapter/script.rpy");
    assert!(result
        .warnings
        .iter()
        .any(|w| w.contains("base.rpa") && w.contains("覆盖")));
}

#[test]
fn a_loose_source_alone_and_an_archived_compiled_script_cannot_be_merged() {
    let f = Fixture::new();
    f.write("script.rpy", SCRIPT);
    f.archive("base.rpa", "script.rpyc", b"ignored");
    let error = f.error();
    assert!(
        error.contains("冲突") && error.contains("base.rpa"),
        "{error}"
    );
}

#[test]
fn archived_script_failure_reports_highest_priority_stem_and_member() {
    let f = Fixture::new();
    f.archive("patch.rpa", "story.rpyc", b"old");
    f.archive("patch-new.rpa", "story.rpyc", b"new");
    let error = f.error();
    assert!(
        error.contains("patch-new.rpa") && error.contains("story.rpyc"),
        "{error}"
    );
}

#[test]
fn asset_only_and_tl_only_projects_have_no_source_scripts() {
    let f = Fixture::new();
    f.archive("art.rpa", "images/cat.png", b"png");
    f.archive("source.rpa", "script.rpy", SCRIPT);
    f.write("tl/ja/script.rpy", SCRIPT);
    f.write("saves/data.rpy", SCRIPT);
    f.write("cache/data.rpy", SCRIPT);
    f.write(".hidden.rpy", SCRIPT);
    assert!(f.error().contains("未找到"));
}

#[test]
fn existing_default_strings_even_under_tl_are_a_conflict() {
    let f = Fixture::new();
    f.write("script.rpy", SCRIPT);
    f.write(
        "tl/None/manual.rpy",
        b"translate None strings:\n    old \"Hello!\"\n    new \"Hi!\"\n",
    );
    let error = f.error();
    assert!(error.contains("tl/None/manual.rpy") && error.contains("translate None strings"));
}

#[test]
fn incomplete_scripts_do_not_yield_partial_translations() {
    for text in [
        "\"Hello!\"\n\"unfinished",
        "\"Hello!\"\n$ unused = (",
        "\"Hello!\"\n\"bad \\uD800\"",
    ] {
        let f = Fixture::new();
        f.write("partial.rpy", text.as_bytes());
        let error = f.error();
        assert!(error.contains("partial.rpy"), "{error}");
    }
}

#[test]
fn never_opens_a_script_outside_the_selected_directory() {
    let f = Fixture::new();
    fs::write(f.0.join("outside.rpy"), SCRIPT).unwrap();
    let game = f.game();
    assert!(read_loose(game.directory(), "../outside.rpy").is_err());
    let absolute = f.0.join("outside.rpy");
    assert!(read_loose(game.directory(), absolute.to_str().unwrap()).is_err());
}

#[test]
fn an_excessive_number_of_archives_stops_before_processing() {
    let f = Fixture::new();
    for i in 0..257 {
        f.write(&format!("{i}.rpa"), b"broken");
    }
    assert!(f.error().contains("256"));
}

#[test]
fn scans_report_all_stages_and_honour_cancellation_in_each() {
    let f = Fixture::new();
    f.archive("art.rpa", "images/cat.png", b"png");
    f.write("script.rpy", SCRIPT);
    let mut log = vec![];
    f.game()
        .scan_with_progress(|p| log.push((p.stage, p.done, p.total)), &|| false)
        .unwrap();
    assert_eq!(log.first(), Some(&("archives", 0, 0)));
    for stage in ["archives", "scripts", "extract"] {
        assert!(log.contains(&(stage, 1, 1)), "{log:?}");
        let cancelled = Cell::new(false);
        let result = f
            .game()
            .scan_with_progress(|p| cancelled.set(p.stage == stage), &|| cancelled.get());
        assert_eq!(result.err().as_deref(), Some("已取消扫描。"));
    }
}

#[test]
fn a_cancelled_decoder_preserves_the_cancellation_message() {
    let f = Fixture::new();
    f.write("intro.rpyc", b"bad");
    let parsing = Cell::new(false);
    let polls = Cell::new(0);
    let result = f
        .game()
        .scan_with_progress(|p| parsing.set(p.stage == "scripts"), &|| {
            if !parsing.get() {
                return false;
            }
            polls.set(polls.get() + 1);
            // Signal only once, at the decoder's first cancellation check.
            polls.get() == 3
        });
    assert_eq!(result.err().as_deref(), Some(SCAN_CANCELLED));
}

#[test]
fn oversized_script_stops_before_reading_it() {
    let f = Fixture::new();
    f.write("huge.rpyc", b"");
    fs::File::options()
        .write(true)
        .open(f.0.join("game/huge.rpyc"))
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    let error = f.error();
    assert!(
        error.contains("huge.rpyc") && error.contains("64 MiB"),
        "{error}"
    );
}

#[test]
fn visibility_counts_new_keys_not_repeated_or_protected_sources() {
    let f = Fixture::new();
    f.write(
        "script.rpy",
        br#"label start:
    "Common"
    show text "Common"
    show text "One  morning"
    show text "Protected"
    $ name = renpy.input("Choose a name")
    show text ("One  morning")
    show text make_caption("secret")
    $ name = renpy.call_screen("input", prompt=name_prompt)
    "End"
screen status():
    text amount
    text "Status"
    textbutton _("Help") action Return()
"#,
    );
    f.write(
        "tl/None/common.rpym",
        b"translate None strings:\n    old \"Protected\"\n    new \"Keep\"\n",
    );
    f.write(
        "tl/es/translated.rpy",
        b"show text \"No\"\nshow text invisible\n",
    );
    let scan = f.game().scan().unwrap();
    assert_eq!(scan.entries.len(), 8);
    assert_eq!(scan.occurrences, 9);
    assert_eq!(scan.original_unique, 7);
    assert_eq!(scan.excluded, ["Protected"]);
    assert_eq!(scan.scenes.len(), scan.entries.len());
    assert_eq!(scan.scenes[3].previous, Some(2));
    assert_eq!(scan.scenes[5].previous, Some(4));
    assert_eq!(scan.supplemental, 2);
    assert_eq!(scan.supplemental_occurrences, 4);
    assert_eq!(scan.uncertain, 3);
}
