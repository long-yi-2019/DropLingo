# DropLingo 开发路线

[项目首页](README.md) · [玩家手册](docs/guide.md) · [开发指南](docs/development.md) · [系统设计和流程图](docs/architecture.md) · [版本记录](CHANGELOG.md) · [迭代与维护](docs/process.md)

**Windows V1.1.0 已正式发布。** [下载便携版](https://github.com/long-yi-2019/DropLingo/releases/download/v1.1.0/DropLingo-1.1.0-windows-x64.zip) · [GitHub Release](https://github.com/long-yi-2019/DropLingo/releases/tag/v1.1.0) · [实测与校验值](docs/verification/v1.1.0/README.md) · [分发说明](docs/third-party.md)。已合入 V1.0.1 的动态界面翻译与旧补丁补全。

**早期记录**　[V0.8.4 验收](docs/verification/v0.8.4/README.md)中长样本自动修复 5/7，低于 95% 目标，2 条保留原文，可手动补译。

这里记录开发顺序、当前进度与验收依据。后续版本号和排列是建议，范围可调整。下一版开始前先提交一份简短计划供项目负责人确认，遇到变化更新此页。

| 顺序 | 阶段 | 玩家能得到什么 | 状态 |
|---|---|---|---|
| 1 | V0.1 · 源码版 CLI | 扫描带 .rpy 的游戏，在线翻译或用词典复现，生成简中补丁，支持撤回 | 已收尾 |
| 2 | V0.2 · Windows 桌面 | 用 Tauri 2 + React + TypeScript 拖入 EXE、配置 API、查看进度和结果 | 已收尾 |
| 3 | V0.3 · 发行包 | 自动读取标准 RPA 归档和 RPYC 编译脚本，继续使用现有汉化与卸载流程 | 已收尾 |
| 4 | V0.4 · 三档翻译 | 快速自动、质量推荐、专家编辑，长篇上下文和 SQLite 断点续传 | 已收尾 |
| 4.1 | V0.4.1 · 提示词与验证 | 默认英日翻译、四组对比、真实模型和游戏验收 | 已收尾 |
| 5 | V0.5 · 术语与校对 | 全文候选、规则检查、异常校对与可选全文精校 | 已收尾 |
| 5.1 | V0.6 · 翻译引擎优化 | 长篇记忆、缓存复用、预算与自适应并发 | 已交付 |
| 5.2 | V0.6.1 · 缓存与成本 | 分阶段用量、稳定提示词、自适应预热、分析复用 | 已交付 |
| 5.3 | V0.7 · 增量翻译与质量 | 同游戏更新、跨目录关联、通用界面复用、语义校对 | 已交付 |
| 5.4 | V0.8 · 游戏兼容性与补丁分享 | 兼容性、字体、导入导出、备份恢复与启动 | 已交付 |
| 5.4.1 | V0.8.1 · 文学翻译与拒译处理 | 共享译者准则，逐项记录、查看和补译 | 已交付 |
| 5.4.2 | V0.8.2 · 兼容性与完整性预检 | 分类处理编译脚本提示，保护已有翻译，付费前检查补丁 | 已交付 |
| 5.4.3 | V0.8.3 · 时间与费用估算 | 分层试译、模型历史和实时剩余预测 | 已交付 |
| 5.4.4 | V0.8.4 · 翻译稳定性 | 控制符保护、自动修复与服务异常恢复 | 已交付，长样本修复率未达标 |
| 5.4.5 | V0.8.5 · 自动完整性检查 | 交叉提取、字体回退、隔离回放、补译复测 | 已交付，待验收 |
| 5.4.6 | V0.8.6 · 动态文本 | 从显示位置追踪变量、调用和容器，展示来源及未知项 | 已交付，待验收 |
| 5.4.7 | V0.8.7 · 翻译语义 | 识别插值漏译，预览并离线修复，保留原有译稿 | 已交付，待验收 |
| 5.4.8 | V0.8.8 · 类型推断 | 区分数值、玩家输入、混合路径与潜在漏译 | 已交付，待验收 |
| 5.5 | V0.9.0 · 兼容性与已有中文 | 识别配置、语言资源和原生翻译，减少重复付费 | 已收尾 |
| 5.6 | V0.9.1 · 质量与成本 | 参考已有中文，对照新译文 | 已完成，[实测结果](docs/verification/v0.9.1/README.md) |
| 5.7 | V0.9.2 · 体验与可靠性 | 首次使用、失败恢复、备份及撤回 | 已完成，整包复验通过 |
| 6 | V1.0 RC → V1.0 · Windows 发布 | 干净环境、游戏验收、许可清点及本地候选包 | 已验收并发布 V1.0.0 |
| 6.1 | V1.0.1 · 翻译引擎 | 最终显示文本提取、覆盖检查、补丁增量修复 | 已完成本地验收 |
| 7 | V1.1 · 桌面前端重构 | 游戏库与本地封面、昼夜布局、三花猫、实时译文和防剧透 | 已验收并发布 V1.1.0 |
| 8 | V1.x · APK | 在电脑上翻译 Android 安装包，另行评估安装及存档影响 | 后置 |

Agent 与 APK 后置。后续新增版本先确认计划。

## V1.1 · 分段验收

1. **首轮已完成**　已完成本地游戏库、昼夜模式和主界面布局。已验证旧版暂停任务续传、目录移动、窄窗口和重启恢复。参见[游戏库用法](docs/guide.md#v11-游戏库)和[测试记录](CHANGELOG.md)。
2. **第二轮已验收**　游戏封面和图标自动识别、三花猫动画、三档任务配置与进度、[实时译文与防剧透](docs/guide.md#翻译时查看进度与译文)、本轮术语和问题统计。已用隔离环境验证旧任务续传和补丁补全。
3. **正式版已完成**　[发布回归](docs/verification/v1.1.0/README.md)覆盖三款游戏、桌面升级、长篇任务与断网沙盒。后续版本先确认范围。

## V1.0.1 · 动态界面翻译

1. 用自制菜单先复现传参、大小写变换和旧补丁漏译，再扩展跨 Screen 数据流、常量传播与有限字符串分析。
2. 在完整性检查中对照最终显示文本与已装补丁。保留既有译稿，优先本地复用，冲突交给玩家核对，验证备份和恢复。
3. 在独立副本回归 Cosy Cafe、Goddesses’ Whim、Lycoris Radiata。图片内文字不在本轮范围。

**本地结果**　Cosy Cafe 保留 25,744 条旧译文并补全 135 条，抽查的 64 个不同显示文本均渲染为中文。另两款游戏的扫描与兼容性回归通过。[实测范围与限制](CHANGELOG.md#101--本地验收版) · [玩家操作](docs/guide.md#补全旧补丁中的界面文字)。随 V1.1 整合，未单独发布。

## Windows V1.0 正式版

| 顺序 | 范围 | 验收方式 | 状态 |
| --- | --- | --- | --- |
| 15.1 | 许可与分发 | 组件与授权清单、源码附件、最终包隐私检查 | 已完成 |
| 15.2 | 环境 | 断网沙盒与本机普通权限分别通过，含中文路径和缺运行时提示 | 已完成 |
| 15.3 | 使用体验 | 修复任务档位、设置等待和 WebView2 提示 | 已完成 |
| 15.4 | 回归 | 双游戏离线回归和最终便携版 9 组原生桌面流程 | 已完成 |
| 15.5 | 构建 | 从构建提交 `d09c444` 重建，核对 3 份附件和校验值 | 已完成 |
| 15.6 | 发布材料 | 首页、玩家手册、版本记录和发布说明 | 已完成 |
| 15.7 | 对外发布 | 标签 `v1.0.0` 指向构建提交 `d09c444`，7 份附件已匿名复核 | 已发布 |

## Windows V1.0 候选版开发顺序

| 顺序 | 工作 | 验收依据 |
|---|---|---|
| 12.1 | 已完成，V0.9.1 · 固定 0.9.0 对照、提取私有语料 | 按剧情 ID 对齐，翻译输入不含自带中文，调优与验收分开 |
| 12.2 | 已完成，匿名评审工具与语义检查 | 交换候选顺序、保留平局与错例，检查条件、指代、剧情线及控制符 |
| 12.3 | 已完成，真实盲评、请求成本与回归 | 两版 1,473 键通过，365,277 → 350,588 Token，独立验收 7 胜 2 平 11 负 |
| 13.1 | 已完成，V0.9.2 · 首次使用、预检与中断恢复 | 明示本机扫描，服务变更重新确认，断点继续，读取失败可恢复 |
| 13.2 | 已完成，补丁升级和撤回 | 核对可导出性、备份兼容与卸载提示，复测备份恢复 |
| 14.1 | 已完成，V1.0 RC · 交付检查 | 清点第三方许可，核验版本、组件、私有数据隔离及离线运行 |
| 14.2 | 已完成，Windows x64 本地候选包 | 从干净源码构建，解压实测，双游戏回归，校验摘要。原始交付保留 |
| 14.3 | 已完成，自有源码许可和补丁例外 | [独立重建与兼容验证](docs/verification/v1.0.0-rc.1/README.md#带许可文件的本地重建)通过。RC1 仅作本地验收，正式包见 V1.0.0 |

## V0.9.0 开发顺序与验收

| 顺序 | 工作和状态 | 验证 |
|---|---|---|
| 11.1 | 已完成，冻结旧版基线 | 《Lycoris Radiata》1,514 条，68 处误提共 41 键，1,590 个剧情标识。《Goddesses’ Whim》46,490 条和 158 处动态样本 |
| 11.2 | 已完成，[界面作用域](crates/core/src/extract.rs) | 新游戏中 68 处误提全部消除，保留其余 1,727 处有效候选 |
| 11.3 | 已完成，[中文识别](crates/core/src/extract/native.rs) | 分语言核对剧情标识和字符串表，排除空译、原译相同、音频文件名等干扰 |
| 11.4 | 已完成，[桌面提示](apps/desktop/src/NativeChinese.tsx) | 先看游戏原有中文，分开显示工具补丁。确认前不发请求，保留补丁及续传入口 |
| 11.4a | 已完成，[校正分支索引](crates/core/src/game/precheck.rs) | 旧补丁回归发现，排除默认译表后可能把对白关联到其他选项。已用三选项样例复现并修复 |
| 11.5 | 已完成，[Lycoris](scripts/test-lycoris.py) 与 [GW](crates/desktop/tests/gw086.rs) | 两款游戏预检取消均为零请求，中文切换、补丁和撤回通过。旧包按语境匹配 45,464 条，新包完整匹配 46,429 条 |
| 11.6 | 已完成，[交付与复测](docs/verification/v0.9.0/README.md) | Windows x64 便携包、双游戏实测、文档与本地标签 v0.9.0，待项目负责人验收 |

## V0.8.8 开发顺序与验收

| 顺序 | 工作和状态 | 验证 |
|---|---|---|
| 10.1 | 已完成，[基础类型推断](crates/core/src/extract/flow/types.rs) | 数值、布尔、字符串、容器与未知 |
| 10.2 | 已完成，抽象值 | 常量、有限集合、格式化和循环上限 |
| 10.3 | 已完成，[联合类型与收窄](crates/core/tests/types.rs) | 数值与文字同源、互斥条件、调用点 |
| 10.4 | 已完成，来源分析 | 玩家命名、固定名称、输入提示和数字转换 |
| 10.5 | 已完成，[分类与风险](crates/core/src/extract/flow/state.rs) | 只过滤证据充分的显示值，保留文案与模板 |
| 10.6 | 已完成，[界面](apps/desktop/src/TranslationState.tsx)与[交付](docs/verification/v0.8.8/README.md) | 排除 67/158 处，达到至少 64 处的目标，已知文字零误排。旧稿、引擎、30 万行和打包回归通过 |

## V0.8.7 开发顺序与验收

| 顺序 | 工作和状态 | 验证 |
|---|---|---|
| 9.1 | 已完成，复现旧气泡漏译 | 旧模板 0/46，实际气泡 0/8，悬浮 0/3 |
| 9.2 | 已完成，[翻译状态](crates/core/src/extract/flow/state.rs) | 分开检查显示时查找与译表覆盖，标出未知与原译相同的候选 |
| 9.3 | 已完成，[有限路径分析](crates/core/src/extract/flow/paths.rs) | 关联互斥分支和调用点，超限保守处理 |
| 9.4 | 已完成，[受控修复](crates/desktop/src/jobs/tests/workflow/integrity.rs) | 保留控制符校验，验证备份恢复、字体与补丁交换 |
| 9.5 | 已完成，[预览](docs/verification/v0.8.7/lookup-confirm.png)与[复测](docs/verification/v0.8.7/lookup-pass.png) | 本地修复无需 API，取消不改文件，另测模拟补译 |
| 9.6 | 已完成，[引擎回归和交付](docs/verification/v0.8.7/README.md) | 46,490 条原译稿不变，气泡 8/8，悬浮 3/3，30 万行与 Windows 包通过 |

## V0.8.6 开发顺序与验收

| 顺序 | 工作和状态 | 验证 |
|---|---|---|
| 8.1 | 已完成，固定独立基线 | V0.8.5 缺 136 条任务正文和 117 条通知 |
| 8.2 | 已完成，局部控制流、到达定义与字符串常量 | 分支合并、遮蔽、循环限制、模板 |
| 8.3 | 已完成，逆向追踪、函数与容器 | 跨文件传参、字段、改名、逻辑键反例 |
| 8.4 | 已完成，增量复用及来源报告 | 三档共享，保护旧译文、手改、语言冲突键 |
| 8.5 | 已完成，[实际游戏、压力测试和交付](docs/verification/v0.8.6/README.md) | 已知漏译 253 条全部命中，十万及三十万行、实机文字回放、全量模拟续传和打包通过 |

## V0.8.5 开发顺序与验收

| 顺序 | 工作和状态 | 验证 |
|---|---|---|
| 7.1 | 已完成，[屏幕文字与输入提示](crates/core/src/extract/visibility.rs) | 源码及 RPYC、资源名反例、变量和空格 |
| 7.2 | 已完成，[自定义字体回退、中文正体](crates/core/src/replace_fonts.rpy.in) | 样式、内联标签、语言切换、旧格式 |
| 7.3 | 已完成，[隔离引擎回放](crates/desktop/src/replay.rs) | 实际菜单字形、起名前后文本、不可用时明确标记 |
| 7.4 | 已完成，[桌面验收与补译复测](apps/desktop/src/Integrity.tsx) | 离线检查不发请求，确认、锁定行及补丁保护 |
| 7.5 | 已完成，[实际游戏回归与打包](docs/verification/v0.8.5/README.md) | 复用译稿和本地词典，新增 385 条，开场抽查通过 |

## V0.8.4 开发顺序与验收

| 顺序 | 工作和状态 | 验证 |
|---|---|---|
| 6.1 | 已完成批内标记保护、严格还原和冲突检查 | [控制符和协议测试](crates/model/tests/control_recovery.rs) |
| 6.2 | 已完成失败项重试、单条拆分和合格初稿保留 | [恢复测试](crates/desktop/src/jobs/tests/workflow/recovery.rs) |
| 6.3 | 已完成 SQLite 尝试记录、末尾补译和重启保护 | [恢复记录](crates/desktop/src/store/recovery.rs) |
| 6.4 | 已完成修复额度、熔断、退避和恢复探测 | [熔断验证](crates/model/src/circuit/tests.rs) · [计量](crates/model/src/usage.rs) |
| 6.5 | 已完成三档进度、异常列表、手动补译和专家设置 | [前端验收](apps/desktop/src/App.test.tsx) |
| 6.6 | 已完成 45,719 条故障注入、续传、校验和卸载 | [整作回归](crates/desktop/tests/gw084.rs) |
| 6.7 | 320 处两组真实对照通过。2,000 处长样本无人工中断，修复用量占 1.84%，自动修复率 71.4%，未达 95% | [评测工具](scripts/repair_study.py) |
| 6.8 | 已更新说明、流程图和版本记录，Windows 解压包复测通过 | [验收记录](docs/verification/v0.8.4/README.md) |

## V0.8.3 开发顺序与验收

| 顺序 | 工作与状态 | 验证 |
|---|---|---|
| 1 | 已完成分阶段数值统计，保留并发预留与计费规则 | [计量与限额](crates/model/tests/usage.rs) |
| 2 | 已完成按剧情依赖和文本特征分层试译、独立限额及续传 | [校准和长篇](crates/desktop/src/jobs/tests/workflow/calibration.rs) |
| 3 | 已完成正则化最小二乘、在线更新和分模型历史 | [拟合](crates/model/src/forecast/tests.rs) · [剩余量](crates/desktop/src/jobs/tests/workflow/estimates.rs) |
| 4 | 已完成试译对话框、预测依据和区间展示，直接翻译无需试译 | [前端测试](apps/desktop/src/Forecast.test.tsx) · [原生复测](scripts/test-desktop.mjs) |
| 5 | 已完成旧账本回放、45,719 条离线恢复、320 处真实试译和 Windows 包验证 | [结果和限制](docs/verification/v0.8.3/README.md) |
| 6 | 精度目标部分未验证。首次费用误差 29.7%，真实样本的 10% 和 50% 记录在中断时缺失 | [评测工具](crates/desktop/examples/forecast_study.rs)已改为逐点记录，后续真实复验须另行确认 |

## V0.8.2 开发顺序与验收

| 顺序 | 已完成的工作 | 验证 |
|---|---|---|
| 1 | 在用户游戏副本和自制样例复现旧版阻塞 | [旧版情况](docs/verification/v0.8.2/README.md) |
| 2 | 分类处理 RPYC 延迟提示，保留隔离和损坏检查 | [核心测试](crates/core/src/game/tests.rs) |
| 3 | 保护已有语言表，过滤、重连上下文，复核导入和发布 | [补丁测试](crates/desktop/src/jobs/tests/workflow/sharing.rs) |
| 4 | 付费前检查正文、配置、字体、写入与空间，模拟补丁生成 | [预检测试](crates/desktop/src/jobs/tests/workflow/preflight.rs) |
| 5 | 三档整作估算、详情与首次付费前确认 | [原生桌面回归](scripts/test-desktop.mjs) |
| 6 | 完整副本离线模拟、重启续传、引擎存读档与获准的 80 处片段试译 | [本地长篇测试](crates/desktop/tests/gw082.rs) |
| 7 | 同步说明与设计，复测 Windows 便携包 | [版本记录](CHANGELOG.md) |

## V0.8.1 开发顺序与验收

1. 为三档共用的系统提示词加入视觉小说译者身份和忠实保留文风、尺度、双关、暗示与留白的要求。
2. 单独记录明确拒译的条目，初译留原文，校对或精校保留已有译文。其他条目继续，提供本机复查和修正入口。
3. 用本机模拟接口验证三档、缓存、续传和错误边界，复测便携包，不连接真实模型。

以上三项已完成。见[验收步骤与截图](docs/verification/v0.8.1/README.md)。本轮未评估真实服务的译文和拒译率。

## V0.8 开发顺序

每项先用本地反例复现缺口，再实现并回归。Rust 负责检测及写盘，React 提供确认与结果反馈。安装标准包不依赖 API。补丁备份与 V0.7 的翻译任务历史分开管理。

| 顺序 | 工作 | 验收目标 | 状态 |
|---|---|---|---|
| 8.1 | 兼容性检测 | 引擎、游戏信息、归档、中文、字体、冲突和写入权限分级 | 已完成 |
| 8.2 | 中文字体 | 自动推荐、搜索、导入、预览、缺字检查、四类样式与字号 | 已完成 |
| 8.3 | 导出标准与独立补丁 | 数据包排除脚本和本地路径，ZIP 可脱离工具安装 | 已完成 |
| 8.4 | 离线导入 | 版本、内容和语境校验，部分安装确认及补译 | 已完成 |
| 8.5 | 备份与恢复 | 三份备份、恢复、清理、卸载，保留其他文件 | 已完成 |
| 8.6 | 启动与诊断 | 明确选择启动程序，故障给出处理建议 | 已完成 |
| 8.7 | 桌面交互 | 拖入标准包，免密钥安装，兼顾小窗口 | 已完成 |
| 8.8 | 验证与交付 | 自制及真实游戏、10 万和 30 万条、引擎回放、便携包 | 已完成 |

验收入口包括[兼容性与发布流程](docs/architecture.md#离线分享和恢复)、[导入和恢复测试](crates/desktop/src/jobs/tests/workflow/sharing.rs)、[字体](crates/core/tests/fonts.rs)、[独立 ZIP 回放](crates/desktop/tests/portable.rs)、[原生窗口测试](scripts/test-desktop.mjs)。补丁使用原语言机制，游戏动态样式和其他版本仍需玩家试用。

## V0.7 开发顺序

| 顺序 | 实现 | 状态和检查 |
|---|---|---|
| 7.1 | [本机翻译记忆](crates/desktop/src/store/memory.rs) | 已完成。[旧库升级、历史快照、原子重建和清理](crates/desktop/src/store/tests/memory.rs) |
| 7.2 | [更新后增量翻译](crates/desktop/src/jobs/tasks/incremental.rs) | 已完成。[增删改、语境变化、手改与锁定](crates/desktop/src/jobs/tests/workflow/incremental.rs) |
| 7.3 | [跨目录关联和界面复用](apps/desktop/src/TranslationMemory.tsx) | 已完成。[隔离剧情、显式关联与可选相似句](crates/desktop/src/jobs/tests/workflow/incremental.rs) |
| 7.4 | [精简上下文](crates/model/src/context/window.rs) | [长篇与分支隔离](crates/model/tests/long_memory.rs)通过。全译输入减少 8.53%，未命中量、估算费用与耗时目标未达成 |
| 7.5 | [语义校对](crates/model/src/rules/semantics.rs) | 已完成。[英日指代、否定条件、主体、遗漏和增译](crates/model/tests/semantic.rs)及[数字异常补译](crates/model/tests/usage.rs) |
| 7.6 | [三档交互和记忆管理](apps/desktop/src/MemorySettings.tsx) | 已完成。[原生窗口回归](scripts/test-desktop.mjs)含更新预览、全部重译和清理 |
| 7.7 | [游戏更新回放](crates/desktop/tests/game_updates.rs)与交付 | 已完成。[10 万和 30 万条压力测试、两款游戏回放、便携包、全译和双向评审](docs/verification/v0.7/README.md) |

## V0.6.1 开发顺序

| 顺序 | 工作 | 状态 |
|---|---|---|
| 1 | [拆分分析、正文、校对和精校计量](crates/model/src/usage.rs) | 已完成。[历史兼容、计价及缓存](crates/model/tests/usage.rs) |
| 2 | [四层提示词、核心术语与章节记忆](crates/model/src/context/prefix.rs) | 已完成。[分支隔离与长篇检索](crates/model/tests/long_memory.rs) |
| 3 | [根据命中信号预热、同类前缀优先调度](crates/desktop/src/jobs/tasks/schedule.rs) | 已完成。限流、降速与依赖测试 |
| 4 | [复用、刷新与删除本地术语分析](crates/desktop/src/jobs/tasks.rs) | 已完成。[离线恢复和跨窗口测试](crates/desktop/src/jobs/tests/workflow/engine.rs) |
| 5 | [固定术语和背景，多轮交叉对照](scripts/cache_trial.py) | 离线、玻尔各 20 组完成。[用量与计价对比](docs/verification/v0.6.1/compare.html) |
| 6 | [真机验收、说明和 Windows 交付](docs/verification/v0.6.1/README.md) | 解压包、原生窗口及新旧译文 24 个游戏回放用例通过，待负责人验收 |

## V0.6 交付清单

| 顺序 | 工作 | 状态 |
|---|---|---|
| 6.1 | 保留 V0.5 对照和用量基线 | [已完成](docs/verification/v0.5/README.md) |
| 6.2–6.3 | [人物、事件和分支记忆](crates/model/src/context/memory.rs)，SQLite 保存与修订 | 已完成。[长篇检索](crates/model/tests/long_memory.rs)与[双语故事](scripts/test-continuity.py) |
| 6.4 | [稳定提示词前缀](crates/model/src/context/wire.rs)，控制上下文长度 | 已完成。[相同内容的排序实验](scripts/test-prompt-lab.py)与真实缓存统计 |
| 6.5 | [本地译文复用](crates/desktop/src/store/reuse.rs)与动态分批 | 已完成。整批验证、强制重译、重开续传 |
| 6.6–6.7 | [依赖调度](crates/desktop/src/jobs/tasks/schedule.rs)、缺项补发与准确性检查 | 已完成。[桌面任务](crates/desktop/src/jobs/tests/workflow/engine.rs)与[规则测试](crates/model/tests/rules.rs) |
| 6.8 | [预算与计量](crates/model/src/usage.rs)、速度、缓存和费用界面 | 已完成。[计费回归](crates/model/tests/usage.rs)与[原生窗口](scripts/test-desktop.mjs) |
| 6.9 | [实测报告](docs/verification/v0.6/README.md)与 Windows 便携包 | 已完成。真实模型对照、两款游戏回放、解压验证，待负责人验收 |

## V0.5 交付清单

| 顺序 | 功能与位置 | 验收依据 |
|---|---|---|
| 5.1 | [SQLite 工作区](crates/desktop/src/store.rs)保存阶段、规则、待校对初稿和修改前的译文 | 已完成。跨进程恢复、旧库兼容和锁定项保护 |
| 5.2–5.3 | [全文候选](crates/model/src/analysis/scan.rs)与[分批分析](crates/model/src/analysis.rs) | 已完成。[英日术语测试](crates/model/tests/glossary.rs)覆盖长篇尾部、过滤和请求数上限 |
| 5.4–5.5 | [译前译后规则](crates/model/src/rules.rs)和[质量检查](crates/model/src/rules/diagnostics.rs) | 已完成。[规则测试](crates/model/tests/rules.rs)覆盖条件、冲突、控制符和误报 |
| 5.6 | [AI 自动校对](crates/desktop/src/jobs/tasks/run.rs) | 已完成。只提交选中的疑点和高风险条目，校验后保存 |
| 5.7 | [三档偏好](apps/desktop/src/Modes.tsx)、[规则](apps/desktop/src/ExpertRules.tsx)和[质量检查](apps/desktop/src/ExpertRows.tsx) | 已完成。解压后用 WebView2 窗口验证筛选、改译、锁定和发布 |
| 5.8–5.9 | 校对续传、费用提示与可选全文精校 | 已完成。[中断回归](crates/desktop/src/jobs/tests/workflow/pipeline.rs)验证初稿复用、精校续传和跳过锁定项 |
| 5.10 | [验证与交付](docs/verification/v0.5/README.md) | 已完成。离线回归、长篇压力测试、真实模型对照、两款游戏和便携包复测 |

## V0.4.1 交付清单

| 顺序 | 工作 | 验收依据 |
|---|---|---|
| 1 | 同行调研、默认指令和复查分工 | [评测方法与设计来源](docs/quality.md) |
| 2 | 英日场景集、盲评与用量统计 | [自写场景](tests/quality)、[匿名评分](scripts/blind-review.py)、[用量账本](crates/desktop/examples/lab/ledger.rs) |
| 3 | 模板独立维护、版本与续传保护 | [模板入口](crates/model/src/prompts.rs)、[工作区](crates/desktop/src/store.rs)和[专家设置](apps/desktop/src/ExpertOptions.tsx) |
| 4 | 语言、风格、角色和上下文 | [规则回归](crates/model/tests/prompts.rs)、[接口校验](crates/model/tests/chat.rs) |
| 5 | 已确认模型和预算下的真实调用 | [评测入口](crates/desktop/examples/prompt_lab.rs)，仅一款模型 |
| 6 | 分析失败案例、调优和留出验证 | [实测报告](docs/verification/v0.4.1/README.md)。英语快速档有退步，未证实全面提升 |
| 7 | 游戏副本安装、分支、读档、撤回 | [两款游戏的离线回放](scripts/test-real-games.py) |
| 8 | 回归与打包 | [版本记录](CHANGELOG.md)、[原生窗口](scripts/test-desktop.mjs)和[便携包](scripts/package.py) |

## V0.4 已完成的八项工作

本版沿用原语言补丁。三档和断点只在桌面版提供。一个游戏目录每档保留一份任务。测试数据和使用限制见[版本记录](CHANGELOG.md)。

| 顺序 | 工作与实现 | 验收依据 |
|---|---|---|
| 4.1 | [SQLite 工作区](crates/desktop/src/store.rs) | 批次事务、异常退出、按游戏和模式隔离、锁定与旧版本写入保护 |
| 4.2 | [场景和路径](crates/core/src/extract/scene.rs)、[上下文预算](crates/model/src/context.rs) | 互斥选项、静态跳转、角色译名、超限处理。[同文异义实验](scripts/test-context-patch.py)确认现有补丁仍为一个原文键对应一个译法 |
| 4.3 | [快速翻译与断点](crates/desktop/src/jobs/tasks/run.rs) | 关闭应用后重新导入，跳过已保存批次。[并发回归](crates/desktop/src/jobs/tests/concurrent.rs)检查快批次及时入库 |
| 4.4 | [质量档](apps/desktop/src/Modes.tsx) | 译名候选、隐藏背景、四种风格及重点复查。检查模型实际收到的偏好和最终补丁 |
| 4.5 | [专家工作区](apps/desktop/src/ExpertWorkspace.tsx)和[编辑操作](crates/desktop/src/jobs/tasks/editor.rs) | 术语与角色、JSON 导入导出、提示词、查看上下文、锁定、跳页、局部重译及手动发布 |
| 4.6 | [桌面交互](apps/desktop/src/App.tsx)与[原生入口](apps/desktop/src-tauri/src/main.rs) | 原文 Token 估算、计费提醒、进度、暂停、清除记录。原文变化、模型切换和读取失败有保护 |
| 4.7 | [长篇任务](crates/desktop/src/jobs/tests/workflow.rs)、[存储压测](crates/desktop/src/store/tests/stress.rs)与[语境测试](crates/model/tests/context.rs) | 10 万和 30 万条均可重开、续传、安装和撤回。用英日固定用例检查上下文及术语 |
| 4.8 | [原生窗口回归](scripts/test-desktop.mjs)、[引擎回归](scripts/test-distributions.py)和[打包](scripts/package.py) | Windows、WebView2、自制发行版、解压后复测及文档 |

## V0.3 已完成的五项工作

目标是玩家仍然拖入 EXE 或游戏目录，软件在本机完成归档识别和脚本处理。第一轮以 Ren’Py 8.6.2 自制发行版的 RPA-3.0、RPC2 为验收基线。仅处理标准、未加保护的格式。旧格式、定制封包、脚本锁、完整源码导出和 APK 暂不纳入。

| 顺序 | 工作与实现 | 验收结果 |
|---|---|---|
| 3.1 | [英日测试样例及失败用例](scripts/test-distributions.py) | 源码、散装 RPYC、RPA 内 RPYC、多包混合，8 组均匹配各自的 10 条已知原文、类型和说话人 |
| 3.2 | [Rust 只读 RPA](crates/core/src/archive.rs)与[脚本选择](crates/core/src/game/inventory.rs) | 按需取脚本，跳过影音，验证多包覆盖及磁盘优先。限制路径、偏移、解压大小和条目数 |
| 3.3 | [RPC2](crates/core/src/rpyc.rs) 和 [Windows 隔离进程](crates/core/src/rpyc/sandbox.rs) | 固定 unrpyc 2.0.4 与内嵌 Python 3.13.17，随包提供许可。测试超时、取消、写入限制与子进程限制。耗时和体积见版本记录 |
| 3.4 | [CLI](apps/cli/src/main.rs)、[桌面任务](crates/desktop/src/jobs.rs)和[扫描界面](apps/desktop/src/Workspace.tsx) | 三阶段进度和取消、默认语言表及补丁冲突、安装前复查。解析失败阻止请求，卸载可独立执行 |
| 3.5 | [引擎回归](scripts/test-renpy.py)、[原生窗口](scripts/test-desktop.mjs)和[便携 ZIP](scripts/package.py) | 64 条引擎路径通过，复测 V0.2 流程、解压后的 8 组样例和两款发行包试玩版。已核对原归档和编译脚本无改写 |

**处理边界**　遵循[引擎的脚本加载规则](https://www.renpy.org/doc/html/language_basics.html#files)。仅在隔离工作目录内处理副本，临时结果不写回游戏。只向模型发送提取到的文字和必要上下文。继续使用单独的 `zz_droplingo.rpy` 补丁。扫描不启动游戏、不注入脚本、不直接对不可信数据调用通用 [pickle 反序列化](https://docs.python.org/3/library/pickle.html)。辅助进程需限制文件访问、联网、运行时间和资源使用，先验证隔离与兼容性再交付。

## V0.2 已完成的六项工作

目标是让已准备好 API 的玩家在一个窗口内完成汉化和撤回。首次设置后，日常流程为拖入游戏 → 本地扫描 → 开始汉化 → 查看结果。沿用 V0.1 的英、日译简中与可读 `.rpy` 范围。

**界面布局**　浅色背景、蓝色主按钮，保留 Windows 标准标题栏。顶栏放 DropLingo、API 状态和设置。中央区域随任务变化，当前模型和语言在下方显示。设置从右侧展开，关闭后保留选中的游戏。默认收起技术详情，不显示剧情文本。

| 顺序 | 工作与位置 | 验收要点 |
|---|---|---|
| 01 | [Tauri 2 桌面工程](apps/desktop/src-tauri/src/main.rs) | Windows GNU 构建与启动。Tauri 命令复用 Rust 核心，保留 CLI |
| 02 | [React 首页](apps/desktop/src/App.tsx)和[拖放与选择](apps/desktop/src/bridge.ts) | 本地扫描显示游戏名、去重条数、补丁状态和警告。仅有归档时说明原因，不调用模型 |
| 03 | [模型设置面板](apps/desktop/src/SettingsSheet.tsx)与[凭据管理](crates/desktop/src/settings.rs) | 可测试连接。记住地址和模型，密钥默认仅本次使用，可选存入 Windows 凭据管理器 |
| 04 | [翻译任务](crates/desktop/src/jobs.rs) | 显示目标与费用提示。按批报告已校验条数。取消后停止后续批次，不安装部分译文，已发请求可能计费 |
| 05 | [结果与失败恢复](apps/desktop/src/Workspace.tsx) | 打开游戏目录，重译和卸载需确认。区分认证、限流、译文校验失败和文件冲突 |
| 06 | [原生回归](scripts/test-desktop.mjs)与[发行打包](scripts/package.py) | 用模拟接口与两款样例验证桌面流程，复跑 CLI 和引擎回归，解压复测，更新说明 |

V0.2 当时未包含解包、三档模式、译文编辑和断点续传。

## V0.1 已确认的十项工作

依赖顺序为 01 → 02 → 03～05 → 06～08 → 09 → 10。接口明确后，可并行实现提取、模型和 SDK 回归。每个功能先运行能暴露缺口的测试，再实现和回归。

| 编号 | 状态 | 功能与位置 | 如何复核 |
|---|---|---|---|
| 01 | 已完成 | [Cargo 工作区](Cargo.toml)，命令行、核心、模型分包 | 单独构建 droplingo，运行 --help 和 --version |
| 02 | 已完成 | [英日自制游戏](tests/games)与[两份预期译文](tests/fixtures) | 各 10 个不同原文键，各有两条分支 |
| 03 | 已完成 | [游戏定位与扫描](crates/core/src/game.rs) | EXE、目录、中文路径、缺源码、混合归档及忽略已有翻译 |
| 04 | 已完成 | [静态提取](crates/core/src/extract.rs) | [解析测试](crates/core/src/extract/tests.rs)覆盖对白、姓名、菜单、UI 与转义 |
| 05 | 已完成 | [中间表示](crates/core/src/lib.rs) | scan 保留原文、文件、行号、类型、说话人，重复项仍可定位 |
| 06 | 已完成 | [模型接口](crates/model/src/lib.rs)、[分批](crates/core/src/translate.rs)、[离线词典](crates/core/src/mock.rs) | [本机模拟服务](crates/model/tests/chat.rs)覆盖请求、乱序、超时、限流和非法结果。词典可脱网运行 |
| 07 | 已完成 | [结构校验](crates/core/src/validate.rs) | 变量、标签、转义、空译和漏项均有反例，损坏时不发布 |
| 08 | 已完成 | [补丁管理](crates/core/src/patch.rs) | 安装、更新、冲突保护、中文字体、卸载及编译副本清理 |
| 09 | 已完成 | [CLI 集成](apps/cli/tests/workflow.rs)与[真实引擎回归](scripts/test-renpy.py) | 原版、汉化、更新和撤回后的两条路线及变量、存读档，区分机器检查和玩家体验 |
| 10 | 已完成 | [Windows x64 打包](scripts/package.py)、README、设计图、验收记录 | [解压复测](scripts/test-package.py)两款样例，记录版本和校验值 |

## 范围与决定

- 自己翻译面向已准备好模型 API 的玩家。使用现成补丁无需 API。质量档让用户从中文候选里选偏好，无需预填术语表。
- 英语和日语同时纳入自制样例，输出为简体中文。玩家判断剧情是否好玩、译文是否满意。工具负责尽量避免改坏脚本，并在失败时说清楚发生了什么。
- 核心和命令行使用 Rust，桌面使用 Tauri 2 + React + TypeScript。V0.3 支持标准发行包，V0.4 增加 SQLite。
- 保留[早期需求调研](docs/01-requirements/README.md)作为决策依据。后续采用小步迭代，旧评审问题和原型技术草案不代表当前计划。
