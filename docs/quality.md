# 提示词与翻译质量评测

[V0.6.1 分阶段对照](verification/v0.6.1/README.md) · [替换单价](verification/v0.6.1/compare.html) · [新旧译文对读](verification/v0.6.1/stories.html) · [V0.6 实测](verification/v0.6/README.md) · [V0.6 故事](verification/v0.6/stories.html) · [V0.5 校对实测](verification/v0.5/README.md) · [V0.4.1 提示词实验](verification/v0.4.1/README.md) · [提示词源码](../crates/model/src/prompts.rs) · [设计与流程图](architecture.md) · [开发路线](../ROADMAP.md)

## V0.9.1 的对照方法

[查看全作、分阶段缓存和匿名评审结果](verification/v0.9.1/README.md)。

1. 用[本机导出测试](../crates/core/src/extract/native/lycoris.rs)按剧情标识和字符串原文对齐已有中文。只导出原文给两个独立的质量档任务，关闭跨版本复用。评审时才读取中文对照。
2. [离线工具](../scripts/lycoris_review.py)的 `prepare` 固定独立的调优集和验收集。每段上限 10 处，三份译文两两比较，顺序打乱并反转再评。完全一致的两份直接计平。可在本机打开生成的 `review.html`，逐题打分，下载进度后继续，最后加载对应 `key.json` 解盲。
3. 评审输入仅含原文、说话人和候选。用 `report` 检查题号、批次、分值和严重错误位置。准确、自然、一致、语气、游戏表达权重为 40%、25%、20%、10%、5%。按段取两次分差均值，单列顺序翻转、平局及任一评审标记的去重位置。模型自评有偏差，标记仍需核实。参考中文也可能有错。
4. 用同一个独立账本汇总新旧翻译、校对、重试、英日短篇和双向评审。缓存命中是输入的一部分。原文、译文、盲评题、密钥和账本均留在本机，不进仓库或发行包。

## 玩家能看到的变化

直接使用默认设置即可。每批自动选择英日规则，质量档提供四种风格，专家档可关闭示例、补充偏好。校验会阻止数字、变量、控制标签损坏的译文写入补丁。语义、幽默和称谓仍需试玩判断。

V0.8.1 把[译者准则](../crates/model/src/prompts/role.txt)固定在初译、校对和精校的系统消息开头。原文有双关、隐喻或性暗示时尽量传达，含蓄处保留读者判断空间。[离线验收](verification/v0.8.1/README.md)验证提示词实际发送、拒译处理和手动修正，不衡量服务商的实际拒译率或译文优劣。下文旧版实测使用各自当时的模板。

设计参考了 [GalTransl 的翻译与校对分工](https://github.com/GalTransl/GalTransl/blob/main/GalTransl/Backend/Prompts.py)、[AiNiee 的翻译指导和示例](https://github.com/NEKOparapa/AiNiee/wiki/功能‐提示词与翻译指导)及 [SakuraLLM 的日中翻译场景](https://github.com/SakuraLLM/SakuraLLM)。本项目独立编写[中文规则和示例](../crates/model/src/prompts)，按 Ren’Py 场景和分支组织数据。

## V0.7 增量与全量分开验证

[本轮记录](verification/v0.7/README.md) · [用量和费用换算](verification/v0.7/compare.html) · [英日故事逐句对照](verification/v0.7/stories.html)

- **更新已有游戏**　[增量回归](../crates/desktop/src/jobs/tests/workflow/incremental.rs)验证哪些句子发给模型、哪些手改保留。另用两份实际脚本各改一处，把本次生成的词典接到[更新测试](../crates/desktop/tests/game_updates.rs)上，检查最终词典，再交给 Ren’Py SDK 回放。此项不产生模型费用。
- **首次全量翻译**　沿用下方固定术语与背景的方法，把旧引擎换成 V0.6.1。自写英日短篇和故事各反转顺序再跑一轮，两款游戏各跑一轮。逐组统计正文、校对、失败与恢复。每万条未命中输入按未命中 Token 合计除以去重条目总数再乘一万。
- **译意**　[语义测试](../crates/model/tests/semantic.rs)检验预设错误及正常反例。真实译文按场景分组、随机隐藏版本、交换展示顺序复评。完全相同组不评分。评审与翻译用同一模型，需结合案例看差异，无法据此证明接近人工精校。

若本机已有两份授权样例及 SDK，下面的命令可用离线词典复现更新。第一次执行 `--prepare-only` 需要空的样例目录，已有 `target/v041-games` 可跳过。将环境变量 `DROPLINGO_DICTIONARIES` 指向含 `ace-new-1.json` 和 `question-new-1.json` 的文件夹会加载对应词典，未设置时使用原文作为测试译文。

```powershell
. ./scripts/dev-env.ps1
python -X utf8 scripts/test-real-games.py --prepare-only
cargo test --offline --locked -p droplingo-desktop --test game_updates -- --ignored --nocapture
```

## V0.6.1 固定背景与术语

[交叉评测脚本](../scripts/cache_trial.py)依次运行两版 `prompt_lab`，默认仅用本机模拟。两版都需支持 `fixed_profile`。本次用 V0.6 原引擎、原调度及本版评测入口编译旧组。每份语料准备一个同名 JSON，只含 `terms` 和 `world`，两版共用。结果、词典和 SQLite 账本放在 D 盘独立目录。测试脚本可先用 `python -X utf8 scripts/test-cache-trial.py` 校验汇总逻辑。

```powershell
. ./scripts/dev-env.ps1
python -X utf8 scripts/cache_trial.py --old target/v061-baseline/profile_v060.exe --new target/release/examples/prompt_lab.exe --profiles target/v061-profiles --out target/paired-check --cases en ja story-en story-ja --calls 1500 --tokens 3000000
```

- 语料按参数相邻配对，分别按旧新新旧、新旧旧新运行。每轮用空工作区，`--first-pair` 仅跑两版各一次。固定分析跳过 AI 出词，不启用全文精校。模拟只核对流程与请求尺寸。相邻消息只比较到首个不同的字节，系统消息完全一致才继续比较用户内容。
- 真实模型需另行批准服务、语料和双重预算。首次与重复运行分列，无法强制清空服务商缓存。相同设置断点恢复须沿用原语料、顺序、输出目录和账本。已结算的失败与补发请求合并归入同一组，存在未结算请求则停下核账。
- 每组记录各阶段输入、输出、命中、未命中、未报告缓存明细的输入、累计网络耗时及实际等待时间。正文与校对的合并率按有缓存明细的输入加权。每万条成本按同一批去重原文折算，需有可信计价。命中目标 50%，同时看未命中输入、输出、时间和质量，避免为了比例引入多余文本。

## V0.6 一致性与缓存

- 用 [连续剧情样本](../tests/continuity)检查相隔多幕的回指和互斥支线。运行 `python -X utf8 scripts/test-continuity.py` 核对扫描与场景，追加 `--dictionary-dir 目录` 可检查已授权生成的 `en.json` 和 `ja.json` 中的关键词。近义词、漏译和增译仍需[逐句读](verification/v0.6/stories.html)。
- [本机模拟](../scripts/test-prompt-lab.py)用同样的译文、背景和上下文比较排序。每种语言 20 批，每批 5 句，核对系统消息、JSON 值和总字节数相同后，量相邻两批用户消息共有的开头字节。真实命中率只用服务端返回的缓存输入总量除以有可信明细的输入总量。缺失或冲突视为未知。
- 整作实验可传 `concurrency`（1–4，默认 2）、`warmup`、`memory`（均默认开启）和 `legacy_order`（默认关闭）。旧排序只改变 JSON 键顺序，仍使用本版提示词。每组用独立输出名，续传须保持参数不变。同轮使用同一账本，失败、补发和盲评都计费。用进程墙钟时间比较玩家等待，另报请求耗时之和。两者在并发下会不同。

## 整作评测

[评测器](../crates/desktop/examples/lab/game.rs)在临时源码副本运行桌面任务。原游戏和带标签的上下文必须与副本扫描结果一致。每个实验组独立建库，三者使用相同的结构检查和补丁流程。

| 组别 | 对应操作 |
|---|---|
| `game` | 快速档，不分析术语、不调用校对 |
| `game-quality` | 质量档，采用所有推荐术语，开启针对性校对 |
| `game-polish` | 质量档，另开全文精校，跳过锁定项、角色声明和完全匹配术语 |

三个组均不传 `offset` 或 `count`。在完成出词典前意外中断时，保留相同模型、账本、输出路径和选项重试可恢复已提交批次。账本尚有未结算请求时先核账。真实 API 只在单独确认模型、文本和预算后接入。

质量与精校两组各自分析、各自翻译。比较同一次运行的原稿和终稿需按工作库中 `mode` 与 `id` 关联 `entries` 和 `originals`，后者只保存首次被自动修改前的译文。两次独立运行的均分差包含术语和初稿差异。详见[本轮口径与实例](verification/v0.5/README.md)。

## V0.4.1 提示词比较方法

| 组别 | 对照内容 |
|---|---|
| A | 保留 V0.4 桌面翻译指令，输入格式与其他组对齐 |
| B | 结构保护、按文本类型翻译、英日专项规则 |
| C | B 加风格和英日示例 |
| D | C 加角色和术语分析、历史译文、每批完整复查 |
| legacy / fast | 同时保留历史译文，分别用旧指令和新版快速指令，无额外分析与复查 |

实验统一按 8192 的预算预留复查空间，最多 15 条一批，遇到分支会切分。A/B/C 不带动态历史。D 同时改变上下文和调用次数，不能把差异单独归因于文案。桌面快速档默认预算 4096、批量 24，质量档只复查重点条目。评测工具的 `game` 模式走桌面完整快速流程。

[英文](../tests/quality/en/game/script.rpy)与[日文](../tests/quality/ja/game/script.rpy)各 10 个自写场景。前 80 条开发，末 20 条留出。先截取范围再构造分析与语境。盲评按连续场景和分支分组，每题不超过 10 句，每题等权。随机排列各候选，编号表只留本机。五维从 0 到 10 分，准确 35%、自然 25%、人物 15%、语境 15%、术语 10%。另报格式失败和重试，不能只看均分。

## 本机复测

在仓库根目录执行，依赖和 SDK 位置见 [开发指南](development.md#引擎回归与打包)。以下命令均不发真实模型请求。

```powershell
. ./scripts/dev-env.ps1
cargo build --locked --offline --release -p droplingo
cargo build --locked --offline --release -p droplingo-desktop --example prompt_lab
python scripts/test-quality-corpus.py --cli target/release/droplingo.exe
python scripts/test-prompt-lab.py
python -X utf8 scripts/test-blind-review.py
'{"game":"tests/quality/en","arm":"D","offset":0,"count":80,"batch":15}' | ./target/release/examples/prompt_lab.exe plan
python scripts/test-real-games.py --game question --cli target/release/droplingo.exe
```

只有明确执行 `live` 才会使用桌面保存的凭据。先确认授权文本、服务、模型、价格和整轮预算。配置为单行 JSON，从标准输入读取，不写密钥。以下为字段示例，金额未知时用请求和 Token 双限。输出目录须已存在，结果文件须为新文件。

```json
{"host":"open.bohrium.com","model":"deepseek-v4.1-flash-1214","game":"tests/quality/en","arm":"fast","offset":80,"count":20,"batch":15,"direct":true,"max_output":4096,"limits":{"tokens":50000,"calls":12},"ledger":"target/example.db","out":"target/en-fast.jsonl"}
```

- 同轮使用同一账本。每次请求先按请求字节数、封装余量和最大输出预留，再按服务返回的用量结算。若超预留、无用量或超时，停止新增调用，先查账。该机制依赖服务实际遵守输出限制。桌面版正常翻译不受实验预算约束。
- 按相同范围生成 `legacy` 后，执行 `python scripts/blind-review.py prepare target/en-legacy.jsonl target/en-fast.jsonl --out target/en-blind`。人工读 `questions.jsonl`，填写 `scores-template.jsonl` 的五维分数和理由。模型盲评可改用 `arm=judge` 和 `questions` 文件路径，仍计入总预算。最后用 `python scripts/blind-review.py report --key target/en-blind/key.json --scores target/en-blind/scores-template.jsonl --baseline legacy` 汇总。
- [真实游戏工具](../scripts/test-real-games.py)顶部注明来源及准备方法。首次用 `--prepare-only` 创建只供扫描的副本。整作评测传 `arm=game`，省略范围，输出为单个词典对象。用 `--game ace` 或 `--game question` 加 `--dictionary 词典路径` 在新副本上离线回放。省略词典只用少量预设译文做冒烟测试。
- 工作区、第三方游戏原译文、匿名题、存档和计费账本留在本机。版本库可以保留自写语料的译文和读本、汇总、模拟界面截图和测试代码。
