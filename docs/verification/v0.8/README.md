# V0.8.0 验收记录

2026-12-24 · Windows x64 · [使用说明](../../../README.md) · [设计与流程图](../../architecture.md#离线分享和恢复) · [路线图](../../../ROADMAP.md)

本轮用本地词典、模拟接口和此前保存的译文。真实模型调用 0 次，未读取或使用玩家保存的密钥。

## 两分钟试用

1. 在本次交付的 `dist/playtest-v0.8` 中打开 `NightTrain/NightTrain.exe`，先看日文，退出。试玩版与工具 ZIP 分开存放。
2. 打开解压后的 DropLingo，把 `NightTrain.dlpatch` 拖入首页，选择刚才的 EXE，核对 10 / 10 后安装。在“补丁管理”启动游戏，开场应为“黄昏时分，我到了车站。”。两条路线可分别选“上车”和“在车站等”。
3. 退出游戏，进入“字体设置”改对白字号，检查缺字并应用。到“补丁管理”恢复上一版，最后卸载。原文应恢复，译稿与补丁备份独立保存。
4. 如想测试无工具安装，另取干净副本，按 `NightTrain.zip` 里的 `README.txt` 操作。不要把两种补丁叠装。

[试玩版匹配结果](demo-install.png) · [实际引擎与游戏版本](demo-report.png) · [启动入口](demo-manager.png)

## 原生窗口截图

[首页](home.png) · [兼容性](compatibility.png) · [字体预览](fonts.png) · [小窗口字体](fonts-small.png) · [补丁管理](patches.png) · [小窗口管理](patches-small.png)

[标准包导出](standard.png) · [独立 ZIP](zip.png) · [先选包](pending.png) · [匹配预览](install.png) · [安装结果](installed.png) · [部分匹配](partial.png) · [补译工作区](complete.png)

## 复测结果

| 场景 | 结果 |
|---|---|
| 常规回归 | Rust 全目标 340 项通过，18 项按条件默认跳过。前端 Node 6 项、Vitest 116 项通过。格式检查、两个 Rust 工作区的 Clippy、TypeScript 和生产构建通过，43 个前端调用已注册。 |
| [导入与恢复](../../../crates/desktop/src/jobs/tests/workflow/sharing.rs) | 预览后改包或改游戏版本会阻止安装。读翻译记忆时预览可等待。失败保留旧版，最近三份恢复与删除通过。25 / 26 条场景先离线建稿，再切换模拟模型并重建，只补译缺的 1 条。 |
| [打包后真实窗口](../../../scripts/test-desktop.mjs) | WebView2 和系统选择器实测。先无密钥导入、检查字体、换字号、导出两种格式、恢复、卸载。10 / 11 条需主动勾选，新建稿后仅向本地模拟接口发送新增的 1 条。启动按钮用本地编译的标记程序验证。旧版三档流程、增量、重启和手改保护通过。 |
| [引擎与字体](../../../crates/core/tests/fonts.rs) | Ren’Py 8.6.2 自制游戏 64 条发行布局路径通过，含两种语言、分支、存读档、更新和还原。另跑 4 项隔离解析和 2 项字体 SDK 测试。7.8.7 通过单独的[纯编译脚本测试](../../../scripts/test-sdk7.py)。 |
| [独立 ZIP](../../../crates/desktop/tests/portable.rs) | 8.6.2 读取实际屏幕文字布局，7.8.7 用引擎 FreeType 离屏绘制。两版安装后均以相对路径载入 Noto，显示“末班车。”，字号 30，4 个字形。按说明撤回后显示 Last train.，字号 24，11 个字形。均无缺字。 |
| [真实游戏脚本](../../../crates/desktop/tests/game_updates.rs) | Ace in Another World 的 280 条和 The Question 的 194 条在独立目录中导入，与 V0.7 词典逐条一致并成功卸载。再用导入后的词典经 CLI 在 8.6.2 回放原文、安装和撤回，共 12 个用例、132 次断言通过。仅覆盖已获准的脚本和测试路线。 |
| 《夜班列车》试玩副本 | 空白配置下用发行版导入 10 / 10 条。两个独立副本分别用桌面安装生成的脚本、手动解压的独立 ZIP，在实际 EXE 上各跑原版、中文、撤回三个阶段，覆盖两条分支与存读档。交付目录保留未安装的日文版。 |
| Windows 便携包 | CLI 和桌面版本一致，解压复测 8 组自制发行样例，缺少解析器时仍可单独卸载，内置字体与许可校验通过。 |

## 长篇标准包

[Release 包专项](../../../crates/desktop/src/package/tests.rs)共 15 项通过，含 2 项大包测试。计时从已有条目生成文件开始，读取包含校验和逐条匹配，未计入构造样例、扫描游戏、翻译、写入脚本或 UI 时间。

| 自制不同原文 | 文件字节 | 写入 | 读回并核对 |
|---:|---:|---:|---:|
| 100,000 | 8,195,670 | 0.356 秒 | 0.409 秒 |
| 300,000 | 24,607,871 | 1.098 秒 | 1.629 秒 |

在项目根目录先执行 `. ./scripts/dev-env.ps1`。常规构建、发行布局和打包见[项目说明](../../development.md#引擎回归与打包)。下列专项需要 D 盘已准备好的两个 SDK、测试副本及旧版词典。

```powershell
cargo test --offline --locked --workspace --all-targets
cargo test --offline --locked -p droplingo-desktop --release --lib package::tests -- --include-ignored --nocapture --test-threads=1
cargo test --offline --locked -p droplingo-desktop --test portable -- --ignored --nocapture --test-threads=1
python scripts/test-sdk7.py
python scripts/test-desktop-contract.py
$env:DROPLINGO_DICTIONARIES = (Resolve-Path target/v07-live).Path
cargo test --offline --locked -p droplingo-desktop --test game_updates -- --ignored --nocapture
$exe = 'dist/DropLingo-0.8.0-windows-x64/DropLingo.exe'
node scripts/test-desktop.mjs $exe --sharing
node scripts/test-desktop.mjs $exe --distributions --modes
```

**边界**　兼容性来自静态线索。7.8.7 的离屏测试不代表完整窗口或整个 7.x 系列。原字体、动态变量、特殊样式、溢出和未回放的路线需实际游玩确认。标准包可检错，不能证明署名真实。独立 ZIP 含脚本，只安装可信来源，按清单手工卸载。
