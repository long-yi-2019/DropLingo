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

## V1.0 分发复核

| 随包内容 | 如何核对和提供源码 |
|---|---|
| WebView2 与系统组件 | 只带上表的加载器及其许可。Windows 10/11 使用[系统着色器编译器](https://learn.microsoft.com/en-us/gaming/gdk/docs/features/common/packaging/packaging-framework-packages?view=gdk-2604)，打包和隔离回放均排除 SDK 中的 `d3dcompiler_47.dll`。回放其余文件仍逐个纳入固定摘要。 |
| CPython 3.13.17 | 解析器的两个 `vcruntime140*.dll` 原样取自 [Windows 官方嵌入包](https://www.python.org/ftp/python/3.13.17/)，只作为该解释器的依赖提供。使用和再分发须遵守 `worker/PYTHON-LICENSE.txt` 的 Microsoft Distributable Code 条件，保留声明、限 Windows 使用，不能暗示微软背书。单独分发 VC++ 运行库须另行核对 [Microsoft 条款](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files?view=msvc-170)。 |
| GNU 工具链 | 没有随包分发编译器。Rust 标准库条目附 GNU 工具链的 [GCC 运行库例外](https://spdx.org/licenses/GCC-exception-3.1.html)文本，适用范围以各目标文件声明和编译方式为准。回放带的 `libwinpthread-1.dll` 使用配套的 MinGW-w64 许可，位于 DLL 同目录。 |
| Ren’Py 8.6.2 | 按[官方许可与源码说明](https://www.renpy.org/doc/html/license.html)和[发布页](https://www.renpy.org/release/8.6.2)，附上引擎、pygame、C 扩展源码、同版本 [renpy-build](https://github.com/renpy/renpy-build/tree/e81edff3e5260a3bd505178126d1cc48aa4655f4) 的构建逻辑、FFmpeg 4.3.1 和 FriBidi 1.0.7 源码及补丁。保留 SDK 的 LGPL 等许可原文，附件提供修改库后重新构建与复测的说明。 |
| MPL 组件 | 按 [MPL 2.0 第 3 节](https://www.mozilla.org/en-US/MPL/2.0/)提供 5 个 Rust 源码包 `cssparser`、`cssparser-macros`、`dtoa-short`、`option-ext`、`selectors`。另附 [Prism 0.18.3](https://github.com/ethindp/prism/releases/tag/v0.18.3) 和 [certifi 2026.10.23](https://pypi.org/project/certifi/2026.10.23/) 源码。回放中的 Prism DLL 与上游 x64 动态发行版逐字节一致，certifi 证书文件与源码包一致。 |

## 生成与校验

按[开发指南](development.md)准备 SDK、解析器、前端依赖及 Windows GNU 发布构建。首次运行以下命令准备第三方源码。下载限 D 盘的 `.tools/release-source-cache`，复用本地材料时去掉 `--download`。便携包本身的构建只读取本地依赖。

```powershell
. ./scripts/dev-env.ps1
python -B -X utf8 scripts/third_party.py --sources --download
python -B -X utf8 scripts/test-third-party-sources.py
python -B -X utf8 scripts/test-third-party.py
python -B -X utf8 scripts/replay/test_sdk.py
python -B -X utf8 scripts/package.py
```

[源码生成器](../scripts/third_party_sources.py)检查上游归档摘要、两份 Cargo 锁文件和 SDK 子集，拒绝摘要不符的输入。输出在 `dist/third-party/`，包含 `DropLingo-1.0.0-third-party-sources.zip` 和校验文件。包内 `sources.json` 可核对上游链接、版本和每个文件的 SHA-256。它只收录本次选用的源码，完整编译仍需按上游说明准备工具链和其余依赖。

对外提供下载时，在同一版本页面一并放置便携包、对应项目源码、第三方源码附件及校验值。保留组件许可和来源，避免把项目的 GPL 授权或补丁输出例外套用到第三方材料。组件版本、编译方式或发布渠道变更时复核相关条款。当前记录只覆盖本次 Windows 构建，未从头重建全部上游二进制。
