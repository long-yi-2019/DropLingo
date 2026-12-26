# V0.8.7 翻译状态与战利品气泡回归

2026-12-26 · Windows x64 · 离线验证 · 真实模型请求 0 次

[设计与流程图](../../architecture.md) · [确认修复](lookup-confirm.png) · [修复后复测](lookup-pass.png)

## 《Goddesses’ Whim》0.4.7

同一份英文游戏与 V0.8.6 的本地译稿作对照。战利品提示原来只翻译了模板，名称和说明随后以原文填入。V0.8.7 只修改生成补丁中的这一个模板，两处变量各加一次 `!t`。原译稿、游戏脚本、玩家名字和掉落逻辑不变。

| 隔离验证项目 | 旧补丁 | 新补丁 |
|---|---:|---:|
| 物品表逐件执行模板替换，符合预期 | 0 / 46 | 46 / 46 |
| 实际气泡控件显示中文 | 0 / 8 | 8 / 8 |
| 预设结算物品，再用鼠标移入游戏按钮 | 0 / 3 | 3 / 3 |
| 与原稿逐条核对的译文 | 46,490 / 46,490 | 46,490 / 46,490 |

三组验证有重叠。预设数据包含治疗药水，未证明有敌人自然掉落该物品。玩家使用同名英文名字时保持原样。536 组文字渲染未发现中文缺字，任务、木棍、鱼、商店、背包和战斗提示的已有回归通过。正常开场回放另外记录了 101 次排版，到达菜单、输入框和对白，未发现缺字或汉字斜体。

- **扫描**　60,987 处可译记录的内容、顺序及 14 个语言冲突键与 V0.8.6 一致。136 条任务正文、117 条通知全部命中。原动态文本分析仍有 353 处，其中 12 处部分解析、53 处未解析，未截断。
- **翻译状态**　含普通插值在内共 449 处显示位置。查找译文 289，直接显示 2，混合 0，未知 158。核对旧补丁时 288 处匹配，1 处可修复。修复后 289 处匹配，0 处可继续修复。等级和伐木伤害两个位置仍提示缺译或原译相同，158 处待核实含计数器等运行时值。这里按显示位置计数，不能推断还有多少英文句子。静态待译表没有缺键。
- **范围**　使用隔离的 Ren’Py 8.6.2 与临时数据。没有运行随游戏提供的 8.3.4 EXE，没有读玩家存档。未走完所有支线或检查图片内文字。原游戏回退后重复木棍通知仍能复现。私有游戏文件、译稿、探针和文字对照只保存在本机，不随软件发布。

## 回归与复现

- [分支和路径](../../../crates/core/tests/flow.rs)及[修复流程](../../../crates/desktop/src/jobs/tests/workflow/integrity.rs)按 TDD 先复现再修复。覆盖互斥分支、跨函数传参、原文与查找混合、缺键、超限、动态改表、多处引用、保护玩家输入、备份恢复、换字体和导入后重验。超过 30 条示例时优先列出可操作的问题。
- [真实副本](../../../crates/desktop/tests/gw086.rs)跑通检查、备份、修复、复测、两种导出、标准包预览和卸载。两次导出的 ZIP 字节一致。桌面版检查真实游戏后取消预检，无模型请求。自制样例测试先取消修复，确认补丁未改动，再确认并复测，未配置 API 也能完成。另用本机模拟服务验证一次补译及复测，5 / 5 通过。截图来自自制样例。
- 默认 Rust 测试 467 项通过，32 项按配置跳过。大型样本与私有游戏回归另行运行。前端 161 项 Vitest、6 项 Node 测试通过，3 种窗口尺寸下的 4 种报告状态均未横向溢出。工作区和桌面壳格式检查、Clippy 严格检查通过。Vite 主包 512.06 kB，有体积提醒。
- [长篇压力](../../../crates/core/tests/flow_scale.rs)单次 Release 扫描 10 万行约 104 ms、30 万行约 329 ms。分别追踪新增 200 和 600 条，无截断。计时仅覆盖本机合成脚本扫描，未含解包和模型请求。
- Windows 包通过英日各四种脚本布局、缺失解析组件时阻止扫描和独立卸载测试。核对压缩包校验和及全部 1,384 个文件。

在已配置开发环境的项目根目录运行下列命令。最后一项另需本机授权的私有测试副本、旧译表和 SDK。

```powershell
. ./scripts/dev-env.ps1
cargo test --offline --locked --workspace
cargo test --offline --locked --release -p droplingo-core --test flow_scale -- --ignored --test-threads=1 --nocapture
npm.cmd --prefix apps/desktop test
node scripts/test-desktop.mjs dist/DropLingo-0.8.7-windows-x64/DropLingo.exe --lookups
node scripts/test-desktop.mjs dist/DropLingo-0.8.7-windows-x64/DropLingo.exe --integrity
$env:DROPLINGO_RENPY_SDK = (Resolve-Path .tools/renpy-8.6.2-sdk).Path
cargo test --offline --locked --release -p droplingo-desktop --test gw086 gw087_repair_and_export -- --ignored --nocapture
```
