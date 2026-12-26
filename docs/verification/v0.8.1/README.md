# V0.8.1 维护更新验收

[项目说明](../../../README.md) · [版本记录](../../../CHANGELOG.md) · [译者准则](../../../crates/model/src/prompts/role.txt)

## 玩家看到的变化

[结果页](refused.png) · [补译面板](repair.png) · [小窗口](repair-small.png) · [重建后](repaired.png)

用自制日语游戏《夜行列車》和本机模拟接口，指定 `おかえり、[guest]！` 这一句拒译。其余九条正常翻译。重新选择同一游戏，点“处理拒译”，将这句改成“欢迎回来，[guest]！”。保存后游戏里仍是旧补丁，点“重新生成补丁”并确认才写回。脚本检查原始游戏文件未变，拒译句仅送译一次，补译和重建期间没有追加请求。

## 复测范围

本轮 Rust 常规 354 项、前端 130 项通过。另跑两项 10 万条模拟测试，分别验证第 25,000 条暂停重启后没有重复请求，以及追加 100 条时复用全部旧译、只发出 5 批新增文本。桌面便携包通过三档翻译、锁定与重建、字体缩放、补丁导入导出、恢复、卸载和离线重装回归。

- [系统消息](../../../crates/model/tests/prompts.rs)检查英日翻译、校对和精校的实际请求。512 Token 仍保留准则，1,536 Token 下六句自写短对话及校对预算仍能在一批内安排。
- [模型适配](../../../crates/model/tests/chat.rs)覆盖逐条拒译、整批过滤、错误与格式边界。仅识别结构化信号。若接口返回普通说明文字，仍按原有格式校验处理。
- [桌面流程](../../../crates/desktop/src/jobs/tests/workflow/refusals.rs)验证第一批拒译后继续、全拒不覆盖补丁、手改保护、校对中断、写入失败回滚和离线重建。不同步拒译标记到分享包，建议先处理再分享。

复测使用 D 盘独立目录和回环接口。先按[开发说明](../../../README.md)完成构建和解压，再从仓库根目录运行以下命令。

```powershell
. ./scripts/dev-env.ps1
cargo test --offline --locked -p droplingo-desktop --lib workflow::refusals
cargo test --offline --locked --release -p droplingo-desktop --lib -- --ignored large_desktop_task_survives_restart incremental_long_game_appends_once --test-threads=1 --nocapture
node scripts/test-desktop.mjs dist/DropLingo-0.8.1-windows-x64/DropLingo.exe --refusals
```

本轮未向真实服务发送文本。截图中的用量、命中率和速度均来自模拟，不能推断真实模型的翻译质量、拒译率或费用。
