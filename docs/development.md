# DropLingo 开发指南

[项目首页](../README.md) · [玩家手册](guide.md) · [源码构建](#从源码开发) · [引擎回归与打包](#引擎回归与打包)

## 项目导航

| 想了解什么 | 从这里开始 |
|---|---|
| 做到哪了，下一项是什么 | [路线图与功能清单](../ROADMAP.md) |
| 如何扫描、翻译、检查和撤回 | [系统设计、界面交互图和任务流程图](architecture.md) |
| 如何比较提示词、复测游戏 | [翻译质量评测](quality.md) |
| 如何复查 Windows 便携包、三款游戏和补丁撤回 | [1.1.0 验收](verification/v1.1.0/README.md) · [1.0.0 验收](verification/v1.0.0/README.md) · [RC1 实测](verification/v1.0.0-rc.1/README.md) |
| 如何核对整作成本、缓存与双向评审 | [V0.9.1 对照](verification/v0.9.1/README.md) |
| 如何核对界面配置、已有中文和旧补丁 | [V0.9.0 回归](verification/v0.9.0/README.md) |
| 如何复测类型分析、误过滤和动态提示 | [V0.8.8 回归](verification/v0.8.8/README.md) |
| 如何复测变量查找、路径分析和离线修复 | [V0.8.7 回归](verification/v0.8.7/README.md) |
| 如何验证任务、通知、背包和增量补译 | [V0.8.6 回归](verification/v0.8.6/README.md) |
| 如何检查界面、字幕、字体和可见漏译 | [V0.8.5 回归](verification/v0.8.5/README.md) |
| 如何验证自动修复、熔断和长篇恢复 | [V0.8.4 验收记录](verification/v0.8.4/README.md) |
| 如何验证试译校准与动态估算 | [V0.8.3 验收记录](verification/v0.8.3/README.md) |
| 如何验证预检、默认语言表和长游戏恢复 | [V0.8.2 验收记录](verification/v0.8.2/README.md) |
| 如何验证译者提示、拒译与离线补译 | [V0.8.1 验收记录](verification/v0.8.1/README.md) |
| 如何验证字体、分享和恢复 | [V0.8 验收记录](verification/v0.8/README.md) |
| 如何验证增量翻译与语义检查 | [V0.7 验收记录](verification/v0.7/README.md) |
| 如何比较分阶段命中率、未命中输入和费用 | [V0.6.1 实测报告](verification/v0.6.1/README.md) |
| V0.6 长篇记忆、缓存和费用如何验证 | [V0.6 实测报告](verification/v0.6/README.md) |
| V0.5 的术语与校对效果如何 | [V0.5 实测报告](verification/v0.5/README.md) |
| 本版测过什么，还有哪些限制 | [版本记录与验收截图](../CHANGELOG.md) |
| 开发和维护时要同步哪些信息 | [迭代与维护](process.md) |

## V1.1 桌面回归

加载 `. ./scripts/dev-env.ps1` 后在脱敏仓库内开发。所有测试副本留在项目 `target` 内，保留的私人资料放在 Git 忽略的 `workspaces` 内。下列原生窗口用例使用隔离配置、自写英日样例和本机模拟接口。运行时不要操作测试窗口。

```powershell
$app = 'dist/DropLingo-1.1.0-windows-x64/DropLingo.exe'
node scripts/test-desktop.mjs $app --studio
node scripts/test-desktop.mjs $app --displays
node scripts/test-desktop.mjs $app --modes --upgrade-from dist/DropLingo-1.0.1-windows-x64/DropLingo.exe
```

前端测试同时覆盖昼夜主题、游戏库、预览开关和专家任务。Rust 回归覆盖 Windows 缩略图、并发批次、拒译、修复与预览生命周期。发布时还需执行下方的引擎、打包及源码归档检查。

## V1.0.1 界面补全复测

从 D 盘检出目录运行 `. ./scripts/dev-env.ps1`，随后使用下文的 Rust、前端及桌面构建命令。完成便携目录后可单独验证。

```powershell
cargo test --locked --offline -p droplingo-core --test flow
cargo test --locked --offline -p droplingo-desktop --lib display_
node scripts/test-desktop.mjs dist/DropLingo-1.0.1-windows-x64/DropLingo.exe --displays
```

真实游戏迁移用例见 `crates/desktop/tests/display_upgrade.rs`，默认跳过。仅对准备好的可丢弃副本设置 `DROPLINGO_DISPLAY_FIXTURE`，须保留游戏自带的默认语言表（包括 `tl/None/*.rpym`），以免重复提取已有条目。用例会修改副本、恢复旧补丁并导入新包。私有译文、游戏与运行记录不进仓库。

## 从源码开发

本次使用 Windows x64、Rust GNU、MinGW-w64、Node.js 24、Python 3.10 和已安装的 WebView2 运行时。请将仓库放在 D 盘。开发脚本会拒绝 C 盘路径，解析器的自动下载仅允许使用 D 盘。先在项目根目录加载会话脚本，设置 Cargo、npm 和临时目录。项目内有便携 Rust 时优先使用。脚本不修改系统设置。

```powershell
. .\scripts\dev-env.ps1
python scripts/prepare_worker.py --download
cargo test --workspace --locked --all-targets
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo build --release --locked -p droplingo
.\target\release\droplingo.exe --version
.\target\release\droplingo.exe scan .\tests\games\hello
```

首次运行 `prepare_worker.py --download` 会从 [Python](https://www.python.org/ftp/python/3.13.17/) 和 [unrpyc](https://github.com/CensoredUsername/unrpyc/releases/tag/v2.0.4) 下载两个固定版本的 ZIP 到 D 盘项目的 `.tools/v03`，核对 SHA-256 后组装辅助进程。后续可省略 `--download` 离线运行。清理构建目录或编辑 `scripts/worker.py` 后需重新组装。仅做源码扫描或常规单测可跳过此步。

仓库根目录使用 `.\target\release\droplingo.exe`。测试用本地 HTTP 服务模拟兼容接口，不调用付费 API。源码样例在 `tests/games`，编译样例由下面的 `--prepare-only` 生成到 `target/v03-fixtures`。

### 桌面端

共享库和 CLI 属于根工作区。Tauri 入口使用独立的 Cargo.lock，便于只开发命令行时跳过桌面依赖。先构建前端，再把资源编入 EXE。

```powershell
npm.cmd --prefix apps/desktop ci
npm.cmd --prefix apps/desktop test
npm.cmd --prefix apps/desktop run build
$manifest = 'apps/desktop/src-tauri/Cargo.toml'
cargo build --manifest-path $manifest --locked --release --features custom-protocol
cargo clippy --manifest-path $manifest --locked --all-targets --release --features custom-protocol -- -D warnings
.\apps\desktop\src-tauri\target\release\DropLingo.exe
```

直接运行源码构建的桌面程序做引擎回放时，请先按下节设置 `DROPLINGO_RENPY_SDK` 的绝对路径。开发调试使用 `npm.cmd --prefix apps/desktop run tauri -- dev`。桌面端实际运行需要系统 WebView2。本机 GNU 构建会在 EXE 旁生成加载器。打包时保留它。

改动缓存或计费时，先跑[模型计量测试](../crates/model/tests/usage.rs)、[任务复用与调度测试](../crates/desktop/src/jobs/tests/workflow/engine.rs)和上面的前端测试。[分阶段统计](../apps/desktop/src/UsageStats.test.tsx)覆盖加权命中率、缺失明细和旧账本，[桌面交互](../apps/desktop/src/App.test.tsx)覆盖分析复用、强制刷新和手动修改保护。比较不同版本时，分别记录首次请求、再次运行和本地复用，避免把游戏累计值当成单轮结果。

### 引擎回归与打包

打包脚本将 [玩家手册](guide.md) 作为 ZIP 内的 `README.md`，在根目录附带 [GPL 第 3 版全文](../LICENSE)和[补丁输出例外](../PATCH-EXCEPTION.txt)。对外提供可执行包时，需同时落实对应源码的提供方式，包括实际构建所用的修改、必要脚本和构建说明。选择在线同址下载方式时，将对应源码与二进制放在同一下载位置并清楚标明，核对版本和第三方组件义务。历史 RC1 标签早于本次许可提交，不能用作较新构建的源码。修改 GitHub 首页不会影响随包说明。

把 Ren’Py 8.6.2 SDK 解压到 D 盘项目的 `.tools/renpy-8.6.2-sdk`。发行包自带经过摘要校验的回放运行时与许可，开发时可设置 `DROPLINGO_RENPY_SDK` 指定同版目录。以下公开样例只使用自制游戏，回放使用独立的临时副本。原生 UI 回归使用 Playwright Core 连接脚本启动的临时 WebView2，仅模拟模型服务，运行时会打开应用和系统文件选择窗口。

```powershell
python scripts/test-distributions.py --prepare-only --output target/v03-fixtures
python scripts/test-worker.py
python scripts/replay/test_sdk.py
$env:DROPLINGO_RENPY_SDK = (Resolve-Path .tools/renpy-8.6.2-sdk).Path
cargo test --locked -p droplingo-desktop --lib rendered_probe_detects_gaps_and_corrected_font_flags -- --ignored
Remove-Item Env:DROPLINGO_RENPY_SDK
cargo test --locked -p droplingo-core -- --ignored
cargo test --locked -p droplingo-desktop windows_vault_round_trip -- --ignored
python scripts/test-distributions.py --sdk .tools/renpy-8.6.2-sdk --cli target/release/droplingo.exe
python scripts/test-renpy.py --cli target/release/droplingo.exe
python scripts/test-context-patch.py --cli target/release/droplingo.exe
npm.cmd install --prefix .tools/desktop-test --ignore-scripts --no-audit --no-fund playwright-core@1
node scripts/test-desktop.mjs
# V1.1 游戏库、窗口布局、昼夜切换。使用 D 盘隔离配置及自制样例
node scripts/test-library-desktop.mjs
# 如果保留了 V1.0.0 便携版，可验证从旧版暂停后在当前版本继续
node scripts/test-desktop.mjs --modes --upgrade-from dist/DropLingo-1.0.0-windows-x64/DropLingo.exe
node scripts/test-desktop.mjs --distributions --modes
python -X utf8 scripts/test-release-gate.py
python -X utf8 scripts/test-third-party.py
python -X utf8 scripts/package.py
node scripts/test-desktop.mjs dist/DropLingo-1.1.0-windows-x64/DropLingo.exe --lookups
node scripts/test-desktop.mjs dist/DropLingo-1.1.0-windows-x64/DropLingo.exe --integrity
node scripts/test-desktop.mjs dist/DropLingo-1.1.0-windows-x64/DropLingo.exe --sharing
node scripts/test-desktop.mjs dist/DropLingo-1.1.0-windows-x64/DropLingo.exe --refusals
node scripts/test-desktop.mjs dist/DropLingo-1.1.0-windows-x64/DropLingo.exe --calibration
node scripts/test-desktop.mjs dist/DropLingo-1.1.0-windows-x64/DropLingo.exe --repair
```

打包时按[第三方清单](third-party.md)收集本地许可，检查桌面、命令行、配置、手册版本和包内文件，验证配套 SHA-256 后才在临时目录解压。可用 `python -X utf8 scripts/test-package.py dist/DropLingo-1.1.0-windows-x64.zip` 复查。摘要用于检查文件传输，不能证明发布者身份。[v1.1.0](https://github.com/long-yi-2019/DropLingo/releases/tag/v1.1.0) 对应构建提交 `2eb5297`。

从仓库根目录构建正式包前，在当前 PowerShell 设置以下变量，让 Rust 替换编译路径。使用单独的干净工作目录，按锁文件准备依赖和 SDK。自定义外部 Cargo 产物目录时请将 `assets/fonts` 放在 EXE 旁。常规源码目录和便携包的 `cli` 子目录可自动定位字体。

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$($PWD.Path)=/droplingo" + [char]31 + "--remap-path-prefix=$env:CARGO_HOME=/cargo"
```

最后六条命令需先把 ZIP 解压到同名目录。`--integrity` 验证自动回放、确认后补译一条和重新检查。`--repair` 验证服务熔断倒计时、自动修复与手动补译。`--calibration` 验证查看估算、取消试译、预算内校准、正式续传和无重复安装。`--refusals` 通过本机模拟服务验证默认表保护、付费前取消、拒译、离线修正和补丁重建。`--sharing` 使用本地 Rust 编译的标记程序验证启动按钮，使用离线词典验证导出导入。

`--prepare-only` 要求输出目录尚不存在，已有样例可直接复用。完整引擎测试每次生成独立副本。测试与打包需要正常的 Windows 用户会话，受限环境可能禁止嵌套 AppContainer。凭据测试只读写临时测试项。打包脚本验证桌面版、CLI、随包解析器和八组样例，在临时目录解压复测，成功后在 `dist` 生成 ZIP 和同名的 `.sha256` 文件。给 `node scripts/test-desktop.mjs` 传入解压后的桌面 EXE 路径即可复测发行包。

### 复核并归档正式版

在 D 盘使用干净的源码目录和固定提交。版本号、随包手册和锁文件须在构建前确定。以下命令假定上面的 Windows 包已经构建并解压到同名目录。复核已有交付物时，请在对应的构建提交上执行，验收记录可能在构建后单独提交。第三方源码首次下载见[分发说明](third-party.md)。如有改动，重新构建全部相关附件。

```powershell
. ./scripts/dev-env.ps1
$commit = git rev-parse HEAD
python -B -X utf8 scripts/test-webview.py dist/DropLingo-1.1.0-windows-x64/DropLingo.exe
python -B -X utf8 scripts/test-release-source.py
python -B -X utf8 scripts/release_source.py --commit $commit --output dist
python -B -X utf8 scripts/test-third-party-sources.py
python -B -X utf8 scripts/third_party.py --sources
```

[项目源码归档](../scripts/release_source.py)逐项核对 Git 文件树、授权、版本及锁文件。它仅从指定提交取文件，未跟踪内容和未提交的修改不进包。另生成的第三方源码位于 `dist/third-party/`。对照三份 ZIP 的同名 `.sha256` 文件，保留构建提交和测试结果。把便携包单独复制到断网 Windows 测试环境，验证系统运行时、中文路径、普通账户、离线译文安装和撤回。自动检查不能代替人工复核私有资料和分发范围。

### 长篇离线压测

以下命令分别测全文候选扫描、长篇剧情检索、SQLite、桌面任务和追加 100 条的增量更新。桌面任务合成含变量的不同原文，模拟模型、暂停、销毁任务对象、重扫、继续、发布和撤回。测试耗时不包含真实网络或模型推理。建议单独运行，保留 D 盘构建和临时空间。

```powershell
cargo test --offline --locked --release -p droplingo-model --test glossary scans_100k_and_300k -- --ignored --nocapture
cargo test --offline --locked --release -p droplingo-model --test long_memory stress_story_path_recall -- --ignored --nocapture
foreach ($size in 100000, 300000) {
    $env:DROPLINGO_STRESS = "$size"
    $tag = if ($size -eq 100000) { '100k' } else { '300k' }
    cargo test --offline --locked --release -p droplingo-desktop "workspace_$tag" -- --ignored --nocapture
    cargo test --offline --locked --release -p droplingo-desktop large_desktop_task -- --ignored --nocapture
    cargo test --offline --locked --release -p droplingo-desktop --lib incremental_long_game -- --ignored --nocapture
}
```

### 试玩两款自制游戏

在上述构建完成且 SDK 位于 `.tools/renpy-8.6.2-sdk` 时运行 `python scripts/make-demos.py --distributions`。脚本复制 Windows 运行时、字体和许可文件，生成已装离线补丁的试玩目录。不会覆盖已有试玩版。追加 `--check-only` 可在临时副本复测。省略 `--distributions` 复现旧的 `dist/playtest` 源码试玩版。试玩目录独立于工具 ZIP。

- 英文《银月学院》位于 `dist/playtest-v0.3/SilverMoon/SilverMoon.exe`，单个 RPA 和编译界面。
- 日文《夜班列车》位于 `dist/playtest-v0.3/NightTrain/NightTrain.exe`，两个 RPA、散装角色脚本和编译界面。

双击后点“开始游戏”，单击推进剧情，任选一条分支。试玩版标题和主菜单由样例界面根据语言显示。角色名、台词、选项和结局由 DropLingo 补丁替换。
