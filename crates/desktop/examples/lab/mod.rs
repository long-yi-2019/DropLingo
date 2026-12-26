mod corpus;
mod game;
mod ledger;
use droplingo_core::{Game, Scan};
use droplingo_desktop::{jobs::tasks::check_terms, settings::SettingsStore};
use droplingo_model::{
    prompts::{Variant, VERSION},
    OpenAiTranslator, Options, Plan,
};
use ledger::{Ledger, Limits};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

const WRITE: &str = "无法写入评测结果。";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixedProfile {
    terms: Vec<droplingo_model::Term>,
    world: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    fixed_profile: Option<FixedProfile>,
    game: Option<PathBuf>,
    #[serde(default)]
    script_only: bool,
    #[serde(default)]
    offset: usize,
    count: Option<usize>,
    batch: Option<usize>,
    arm: String,
    model: Option<String>,
    host: Option<String>,
    mock_url: Option<String>,
    limits: Option<Limits>,
    ledger: Option<PathBuf>,
    out: Option<PathBuf>,
    #[serde(default)]
    max_output: Option<u32>,
    // Omission should exercise the desktop route, including its model defaults.
    direct: Option<bool>,
    questions: Option<PathBuf>,
    concurrency: Option<usize>,
    warmup: Option<bool>,
    memory: Option<bool>,
    #[serde(default)]
    legacy_order: bool,
}

impl Job {
    fn arm(&self) -> Result<Variant, String> {
        match self.arm.as_str() {
            "A" | "legacy" => Ok(Variant::A),
            "B" => Ok(Variant::B),
            "C" => Ok(Variant::C),
            "D" | "fast" => Ok(Variant::D),
            _ => Err("请选择 A/B/C/D 或 fast。".into()),
        }
    }
    fn corpus(&self) -> Result<Scan, String> {
        let raw = Game::open(self.game.as_ref().ok_or("请指定游戏副本。")?)?.scan()?;
        corpus::select(
            &raw,
            self.script_only,
            self.offset,
            self.count.unwrap_or(usize::MAX),
        )
    }
    fn options(&self) -> Options {
        // Fix the split for all four arms, including space for the review draft.
        Options {
            budget: 8192,
            batch_size: self.batch.unwrap_or(10),
            review: true,
            mode: if matches!(self.arm.as_str(), "fast" | "legacy") {
                "fast"
            } else {
                "quality"
            }
            .into(),
            ..Options::default()
        }
    }
    fn client(&self, live: bool, ledger: Option<&Ledger>) -> Result<OpenAiTranslator, String> {
        let model = self.model.as_deref().ok_or("请先指定获准模型。")?;
        let base = if live {
            if self.mock_url.is_some() {
                return Err("真实评测不能从任务文件读取服务地址。".into());
            }
            let client = settings()?.translator()?;
            if self.host.as_deref() != Some(client.service_host()) {
                return Err("配置的服务与确认的主机不一致。".into());
            }
            client
        } else {
            let url = self.mock_url.as_deref().ok_or("未指定本机模拟服务。")?;
            let client = OpenAiTranslator::new(url, model, "", Duration::from_secs(10))?;
            if client.service_host() != "127.0.0.1" {
                return Err("模拟模式只允许 127.0.0.1。".into());
            }
            client
        };
        let meter = Arc::new(ledger.ok_or("缺少用量记录。")?.for_arm(&self.arm));
        let client = match self.direct {
            Some(enabled) => base.direct_generation(enabled),
            None => base,
        };
        client
            .with_trial(model, self.max_output.unwrap_or(4096), meter)
            .map(|client| client.trial_order(self.legacy_order))
    }

    fn execute(&self, phase: &str, ledger: Option<&Ledger>) -> Result<(), String> {
        if let Some(profile) = &self.fixed_profile {
            if !matches!(self.arm.as_str(), "game-quality" | "game-polish")
                || phase == "plan"
                || profile.world.chars().count() > 2000
            {
                return Err("固定术语和背景只用于整作质量与精校对照，背景至多 2000 字。".into());
            }
            check_terms(&profile.terms)?;
        }
        let live = match phase {
            "live" => true,
            "mock" | "plan" => false,
            _ => return Err("请输入 plan、mock 或明确指定 live。".into()),
        };
        if matches!(self.arm.as_str(), "game" | "game-quality" | "game-polish") && phase != "plan" {
            return self.verify_game(self.client(live, ledger)?);
        }
        if matches!(self.arm.as_str(), "judge" | "judge-091") {
            if phase == "plan" {
                return Err("请使用已生成的匿名题目。".into());
            }
            let file = self.questions.as_ref().ok_or("请提供匿名题目。")?;
            return judge(self, file, self.writer()?, self.client(live, ledger)?);
        }
        let arm = self.arm()?;
        let scan = self.corpus()?;
        let mut opt = self.options();
        let plan = Plan::new(&scan.entries, &scan.scenes, &opt)?;
        if phase == "plan" {
            println!(
                "{}",
                json!({"version":VERSION,"arm":self.arm,"occurrences":scan.entries.len(),"unique":plan.unique.len(),"batches":plan.batches.len(),"maxRequests":if self.arm=="D"{1+plan.batches.len()*2}else{plan.batches.len()}})
            );
            return Ok(());
        }
        let mut out = self.writer()?;
        let client = self.client(live, ledger)?.with_variant(arm);
        if self.arm == "D" {
            (opt.terms, opt.world) = client.analyze(&scan.entries, &|| false)?;
            check_terms(&opt.terms)?;
            let notes = json!({"terms":opt.terms,"world":opt.world});
            let meta = self.out.as_ref().unwrap().with_extension("context.json");
            write_row(&mut File::create_new(meta).map_err(|_| WRITE)?, &notes)?;
        }
        let enhanced = Plan::new(&scan.entries, &scan.scenes, &opt)?;
        let mut history = HashMap::new();
        let mut submitted = 0;
        for batch in &plan.batches {
            let ids = &batch.ids;
            let entries: Vec<_> = ids
                .iter()
                .map(|&i| scan.entries[plan.unique[i]].clone())
                .collect();
            let context = enhanced.context(&scan.entries, ids, &opt, &history);
            let mut targets = client.contextual(&entries, &context, &|| false)?;
            if self.arm == "D" {
                // Measure a full second pass separately from prompt-only arms.
                targets = client.review(&entries, &context, &targets, &|| false)?;
            }
            for ((&id, item), mut target) in ids.iter().zip(&entries).zip(targets) {
                if let Some(t) = opt.terms.iter().find(|t| t.source == item.source) {
                    target.clone_from(&t.target);
                }
                droplingo_core::validate(&item.source, &target)?;
                let scene = &scan.scenes[plan.unique[id]];
                let row = json!({"version":VERSION,"arm":self.arm,"model":self.model,
                "scene":scene.name,"branch":scene.branch,"id":id,"source":item.source,
                "target":target,"speaker":item.speaker,"kind":format!("{:?}",item.kind),
                "conflict":enhanced.conflict(id,&target)});
                write_row(&mut out, &row)?;
                // A/B/C use exactly the same input, independent of earlier generations.
                if arm == Variant::D || self.arm == "legacy" {
                    history.insert(id, target);
                }
                submitted += 1;
            }
            out.sync_data().map_err(|_| WRITE)?;
        }
        println!(
            "{}",
            json!({"validated":submitted,"arm":self.arm,"version":VERSION})
        );
        Ok(())
    }
    fn writer(&self) -> Result<File, String> {
        File::create_new(self.out.as_ref().ok_or("请指定新的结果文件。")?)
            .map_err(|_| "结果文件已存在或无法创建，未发送任何请求。".into())
    }
}

fn write_row(file: &mut File, row: &Value) -> Result<(), String> {
    writeln!(file, "{row}").map_err(|_| WRITE.into())
}

impl Job {
    fn verify_severity(&self, scores: &[Value], length: usize) -> Result<(), String> {
        if self.arm != "judge-091" {
            return Ok(());
        }
        let err = "严重错误必须按当前场景的局部行号列出，每项一次。";
        for row in scores {
            let mut seen = std::collections::HashSet::new();
            for id in row["severe"].as_array().ok_or(err)? {
                let id = id.as_u64().ok_or(err)?;
                if id >= length as u64 || !seen.insert(id) {
                    return Err(err.into());
                }
            }
        }
        Ok(())
    }
}
fn judge(job: &Job, path: &Path, mut out: File, client: OpenAiTranslator) -> Result<(), String> {
    let contents = fs::read_to_string(path).map_err(|_| "无法加载盲评题目。")?;
    for (index, line) in contents.lines().enumerate() {
        let q: Value = serde_json::from_str(line).map_err(|_| "题目 JSON 无效。")?;
        let token = q["reviewId"]
            .as_str()
            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("缺少盲评批次标识。")?;
        let data = blind_question(&q, index)?;
        let result = if job.arm == "judge-091" {
            if data["candidates"].as_array().map(Vec::len) != Some(2) {
                return Err("双向评审只接受两组候选。".into());
            }
            client.assess_scene(data)?
        } else {
            client.assess(data)?
        };
        let scores = result["scores"].as_array().ok_or("缺少评分。")?;
        check_scores(scores, q["candidates"].as_array().unwrap().len())?;
        job.verify_severity(scores, q["items"].as_array().unwrap().len())?;
        write_row(
            &mut out,
            &json!({"id":index,"reviewId":token,"scores":scores}),
        )?;
        out.sync_data().map_err(|_| WRITE)?;
    }
    Ok(())
}

fn blind_question(q: &Value, index: usize) -> Result<Value, String> {
    let err = "匿名评测题的条目、候选、编号或译文不完整。";
    let rows = q["items"].as_array().ok_or(err)?;
    let groups = q["candidates"].as_array().ok_or(err)?;
    if q["id"] != index || !(1..=10).contains(&rows.len()) || !(2..=12).contains(&groups.len()) {
        return Err(err.into());
    }
    let mut items = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if !r["source"].is_string()
            || !(r["speaker"].is_string() || r["speaker"].is_null())
            || !r["kind"].is_string()
        {
            return Err(err.into());
        }
        items.push(json!({"id":i,"source":r["source"],"speaker":r["speaker"],"kind":r["kind"]}));
    }
    let mut candidates = Vec::new();
    for (i, g) in groups.iter().enumerate() {
        let texts = g["targets"].as_array().ok_or(err)?;
        if g["id"] != i || texts.len() != rows.len() || !texts.iter().all(Value::is_string) {
            return Err(err.into());
        }
        candidates.push(json!({"id":i,"targets":texts}));
    }
    Ok(json!({"items":items,"candidates":candidates}))
}

fn check_scores(rows: &[Value], n: usize) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    let err = "评分条目不完整、编号重复或超出范围。";
    if rows.len() != n {
        return Err(format!(
            "评审应返回 {n} 组候选总分，实际返回 {} 组。",
            rows.len()
        ));
    }
    for row in rows {
        let id = row["id"].as_u64().ok_or(err)?;
        let scores = row["values"].as_array().ok_or(err)?;
        if !seen.insert(id)
            || id >= n as u64
            || scores.len() != 5
            || !scores.iter().all(|v| v.as_u64().is_some_and(|i| i <= 10))
            || !row["reason"].as_str().is_some_and(|s| !s.trim().is_empty())
        {
            return Err(err.into());
        }
    }
    Ok(())
}

fn settings() -> Result<SettingsStore, String> {
    let base = env::var_os("LOCALAPPDATA").ok_or("找不到桌面设置。")?;
    Ok(SettingsStore::new(PathBuf::from(base).join("DropLingo")))
}

pub fn run() -> Result<(), String> {
    let phase = env::args().nth(1).unwrap_or_default();
    if phase == "status" {
        let s = settings()?.get()?;
        println!(
            "{}",
            json!({"model":s.model,"configured":s.configured,"hasKey":s.has_key})
        );
        return Ok(());
    }
    let input: Value = serde_json::from_reader(
        io::stdin()
            .lock()
            .lines()
            .next()
            .ok_or("需要评测配置。")?
            .map_err(|_| "读取配置失败。")?
            .as_bytes(),
    )
    .map_err(|_| "评测配置无效。")?;
    let jobs: Vec<Job> = serde_json::from_value(if input.is_array() {
        input
    } else {
        json!([input])
    })
    .map_err(|_| "评测配置无效。")?;
    let first = jobs.first().ok_or("评测任务为空。")?;
    if jobs.len() > 4
        || jobs
            .iter()
            .map(|j| {
                if matches!(j.arm.as_str(), "game" | "game-quality" | "game-polish") {
                    2
                } else {
                    1
                }
            })
            .sum::<usize>()
            > 4
        || jobs.iter().any(|j| {
            j.model != first.model
                || j.limits != first.limits
                || j.ledger != first.ledger
                || j.host != first.host
                || j.mock_url != first.mock_url
        })
    {
        return Err("同一轮最多四个任务，须共用模型、服务和预算。".into());
    }
    let ledger = if phase == "plan" {
        None
    } else {
        let db = ledger::persistent(first.ledger.as_deref().ok_or("缺少用量记录路径。")?)?;
        Some(Ledger::open(
            db,
            first.limits.ok_or("缺少预算。")?,
            first.model.as_deref().ok_or("请指定模型。")?,
            &first.arm,
        )?)
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .map(|job| scope.spawn(|| job.execute(&phase, ledger.as_ref())))
            .collect();
        let mut failures = Vec::new();
        for (job, h) in jobs.iter().zip(handles) {
            if let Err(e) = h.join().map_err(|_| "任务中断")? {
                failures.push(format!("{} {e}", job.arm));
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join(" / "))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_generation_override_preserves_desktop_default() {
        let default: Job = serde_json::from_value(json!({"arm":"game-quality"})).unwrap();
        assert_eq!(json!(default.direct), Value::Null);
        for direct in [true, false] {
            let custom: Job =
                serde_json::from_value(json!({"arm":"game-quality","direct":direct})).unwrap();
            assert_eq!(json!(custom.direct), json!(direct));
        }
    }
    #[test]
    fn a_judge_must_review_all_candidates_once_and_only_see_text() {
        let q = json!({"id":0,"items":[{"id":0,"source":"a","speaker":null,"kind":"Dialogue","private":"secret"}],
            "candidates":[{"id":0,"targets":["甲"],"model":"secret"},{"id":1,"targets":["乙"]}]});
        assert!(!blind_question(&q, 0)
            .unwrap()
            .to_string()
            .contains("secret"));
        let mut row = json!({"id":0,"values":[9,7,5,4,8],"reason":"够准确"});
        assert!(check_scores(&[row.clone(), row.clone()], 2).is_err());
        let first = row.clone();
        row["id"] = json!(1);
        check_scores(&[first.clone(), row.clone()], 2).unwrap();
        row["values"][4] = json!(20);
        assert!(check_scores(&[first, row], 2).is_err());
    }
}

#[cfg(test)]
mod scene_review {
    use super::*;
    #[test]
    fn rejects_ambiguous_or_out_of_scene_errors() {
        let job: Job = serde_json::from_value(json!({"arm":"judge-091"})).unwrap();
        let s = json!({"id":0,"values":[5,8,8,7,7],"reason":"wrong speaker","severe":[0]});
        for (errors, ok) in [
            (json!([0]), true),
            (json!([]), true),
            (json!([1]), false),
            (json!([-1]), false),
            (json!([0, 0]), false),
            (Value::Null, false),
        ] {
            let mut score = s.clone();
            score["severe"] = errors;
            assert_eq!(job.verify_severity(&[score], 1).is_ok(), ok);
        }
    }
}
