//! Full-game verification uses the production desktop task runner and a
//! disposable, source-only copy. The supplied game is never written to.
use super::*;
use droplingo_desktop::{
    jobs::{tasks::Workspace, Jobs},
    store::Store,
};
use std::collections::BTreeMap;

impl Job {
    pub(super) fn verify_game(&self, client: OpenAiTranslator) -> Result<(), String> {
        if self.count.is_some() || self.offset != 0 || self.script_only {
            return Err("整作评测不能限定语料范围。".into());
        }
        let concurrency = self.concurrency.unwrap_or(2);
        if !(1..=4).contains(&concurrency) {
            return Err("评测器并发上限为 4。".into());
        }
        let warmup = self.warmup.unwrap_or(true);
        let memory = self.memory.unwrap_or(true);
        let src = Game::open(self.game.as_ref().ok_or("未选择游戏。")?)?;
        let original = src.scan()?;
        let path = self.out.as_ref().ok_or("请指定评测词典路径。")?;
        if path.exists() {
            return Err("词典已存在。".into());
        }
        let sandbox = path.with_extension("workspace");
        let dir = sandbox.join("copy/game");
        if !sandbox.exists() {
            fs::create_dir(&sandbox).map_err(|_| WRITE)?;
            fs::create_dir_all(&dir).map_err(|_| WRITE)?;
            for file in fs::read_dir(src.directory()).map_err(|_| WRITE)? {
                let file = file.map_err(|_| WRITE)?;
                let from = file.path();
                if file.file_type().map_err(|_| WRITE)?.is_file()
                    && from.extension().is_some_and(|e| e == "rpy")
                    && file.file_name() != "zz_droplingo.rpy"
                {
                    fs::copy(from, dir.join(file.file_name())).map_err(|_| WRITE)?;
                }
            }
        }
        let copy = Game::open(&dir)?.scan()?;
        if copy.entries != original.entries || copy.scenes != original.scenes {
            return Err("副本未涵盖全部原文，或来源已改变。请选用审核过的单层源码项目。".into());
        }
        let w = Workspace::new(
            sandbox.clone(),
            client.service_host(),
            self.model.as_deref().ok_or("请指定模型。")?,
        );
        let jobs = Jobs::default();
        let info = jobs.scan(&dir)?;
        let tasks = jobs.tasks(&w)?;
        let quality = self.arm != "game";
        let mode = if quality { "quality" } else { "fast" };
        let polish = self.arm == "game-polish";
        // A resumed comparison must not mix drafts from different fixed profiles.
        if let Some(prior) = tasks.iter().find(|t| t.options.mode == mode) {
            let marker = sandbox.join("fixed-profile");
            if marker.exists() != self.fixed_profile.is_some()
                || self.fixed_profile.as_ref().is_some_and(|p| {
                    p.world != prior.options.world || p.terms != prior.options.terms
                })
            {
                return Err("固定术语或背景变化，请使用另一评测目录。".into());
            }
        }
        let task = if !info.installed {
            let saved = tasks.iter().find(|t| t.options.mode == mode);
            let opts = if let Some(saved) = saved {
                if !saved.compatible
                    || saved.options.polish != polish
                    || saved.options.concurrency != concurrency
                    || saved.options.warmup != warmup
                    || saved.options.memory != memory
                {
                    return Err("评测配置不匹配，请选用新输出目录。".into());
                }
                saved.options.clone()
            } else {
                let mut opt = Options {
                    mode: mode.into(),
                    review: quality,
                    polish,
                    concurrency,
                    warmup,
                    memory,
                    ..Default::default()
                };
                if let Some(profile) = &self.fixed_profile {
                    fs::write(sandbox.join("fixed-profile"), []).map_err(|_| WRITE)?;
                    opt.world = profile.world.clone();
                    opt.terms = profile.terms.clone();
                } else if quality {
                    if sandbox.join("fixed-profile").exists() {
                        return Err("评测配置不匹配，请使用另一评测目录。".into());
                    }
                    let analysis = jobs.analyze(&client)?;
                    opt.terms = analysis.terms;
                    opt.world = analysis.world;
                }
                opt
            };
            jobs.run_task(&w, &client, opts, saved.is_some(), |_| {})?
        } else {
            tasks
                .into_iter()
                .find(|t| {
                    t.options.mode == mode
                        && t.installed
                        && t.compatible
                        && t.done == info.count
                        && t.options.polish == polish
                        && t.stage == "complete"
                })
                .ok_or("此工作区已有其他补丁，请更换评测输出目录。")?
        };
        let db = Store::open(&sandbox, &dir, mode)?;
        let mut dict = BTreeMap::new();
        for start in (0..info.count).step_by(100) {
            for item in db.page("", "all", "", start, 100)?.rows {
                droplingo_core::validate(&item.source, &item.target)?;
                dict.insert(item.source, item.target);
            }
        }
        if dict.len() != info.count {
            return Err("缺少译文，不导出。".into());
        }
        write_row(&mut self.writer()?, &json!(dict))?;
        println!(
            "{}",
            json!({"validated":info.count,"installedInCopy":true,"arm":self.arm,"terms":task.options.terms.len(),"corrected":task.corrected,"flagged":task.flagged})
        );
        Ok(())
    }
}
