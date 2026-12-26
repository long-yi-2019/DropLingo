# Windows 便携包的第三方组件

[开发指南](development.md) · [生成器](../scripts/third_party.py) · [校验用例](../scripts/test-third-party.py)

便携包中的 `THIRD_PARTY_NOTICES.txt` 列出组件、版本、来源和本地许可文件。机器可读清单在 `licenses/index.json`。同一份文本只保存一次，文件名为内容的 SHA-256。DropLingo 自有代码采用 [GPL-3.0-only](../LICENSE)，附[汉化补丁输出例外](../PATCH-EXCEPTION.txt)。自有许可文件放在软件包根目录，第三方材料按各自条款使用。

## 清单覆盖范围

- Rust 使用两份锁文件。对 CLI 和启用 `custom-protocol` 的桌面程序运行离线 `cargo metadata`，目标为 `x86_64-pc-windows-gnu`。从应用根节点沿普通依赖和构建依赖遍历，包含过程宏及代码生成器。表中列出构建相关组件，不能仅据此判断每个组件是否链接进 EXE。
- 前端从锁文件选取生产依赖，并额外纳入生成样式的 Tailwind CSS。逐一核对本地安装的包名、版本及许可。同版 Tauri 对话框插件的 npm 包只含 SPDX 元数据，附上配套 Rust 包的许可原文。
- Rust 标准库使用本机工具链的 `share/doc/rust/COPYRIGHT-library.html` 转为纯文本，附同目录的许可文本。SQLite 版本与版权说明来自 `libsqlite3-sys` 随附的 `sqlite3.h`。
- [Ren’Py](https://www.renpy.org/doc/html/license.html) 的隔离回放组件包含 LGPL 等多种许可，保留 `replay/sdk/LICENSE.txt`。[CPython 嵌入版](https://www.python.org/ftp/python/3.13.17/) 和 [unrpyc](https://github.com/CensoredUsername/unrpyc/releases/tag/v2.0.4) 的许可在 `worker/`。[Noto Sans SC 的 OFL](../assets/fonts/README.md) 在 `assets/fonts/OFL.txt`。

## 仓库中的测试摘录

[离线游戏测试](../scripts/test-real-games.py)引用两款作品的小段原文、菜单项及测试译文，用于识别线路和核验翻译。这些材料不适用 DropLingo 的自有代码许可，也不打进软件包。

- [Ace in Another World](https://anigrams.itch.io/ace-in-another-world)，Anigrams Productions。作品采用 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)，[上游代码](https://github.com/cera-white/ace-in-another-world/tree/4b7e589e5795c4aa55a7967c47dbb3317f4cb245)采用 MIT。测试选取部分文本并添加中文对照。
- [The Question](https://github.com/renpy/renpy/tree/master/the_question) 来自 Ren’Py SDK。日语本地化片段用于菜单、语义和回归测试，中文对照为测试材料。作品与其本地化的权利归各自权利人。

## 特殊来源

| 上游材料 | 取用与校验 |
|---|---|
| [WebView2Loader.dll 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47/License) | 取 NuGet 许可页的正文，解码 HTML 实体，去除行末空白，使用 LF 和末尾换行。[本地副本](../scripts/notices/WebView2Loader.txt) SHA-256 为 `9995174528dba139ca753d02d8667dbec49f65ab17e65c643a914f2b58cfb4a2`。DLL 须与锁定 Rust 包中的 x64 文件逐字节相同，另有文件摘要检查。 |
| [webview2-rs 绑定](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE) 与[宏](https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE) | 两个源码修订的 MIT 文本相同。[本地副本](../scripts/notices/webview2-rs.txt) SHA-256 为 `0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73`。锁定组件的源码修订变化时须再次核对。 |
| [selectors](https://crates.io/crates/selectors) 和 [tauri-plugin](https://crates.io/crates/tauri-plugin) | 前者保留源码的 MPL-2.0 声明并附本地 cssparser 的同版许可全文，后者取同一仓库同一修订的 tauri 许可。 |

## 复测与发布前复核

按开发指南准备 SDK、解析器、前端依赖及 Windows GNU 发布构建后，执行以下命令。打包只读取本地依赖，不下载许可。

```powershell
. ./scripts/dev-env.ps1
python -B -X utf8 scripts/test-third-party.py
python -B -X utf8 scripts/package.py
```

打包时重新生成期望清单，比较 ZIP 内每份声明和外置的四份许可。遇到未知加载器、缺失文本、重复路径或内容不一致会阻止交付。第三方组件变更时，应检查上游来源、版本、正文和回归结果，再更新固定摘要。

公开发布前，仍需人工核对实际分发的 Microsoft 运行库、GNU 工具链运行组件、[Ren’Py 的许可与源码说明](https://www.renpy.org/doc/html/license.html)和其他 LGPL、MPL 组件的源码提供方式。自动检查验证清单与本机依赖的一致性，不能替代分发授权审查。
