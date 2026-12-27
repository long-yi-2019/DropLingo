<p align="center">
  <img src="docs/images/night-train.svg" width="100%" alt="DropLingo · Ren’Py 游戏汉化工具，英语、日语转简体中文">
</p>

<p align="center">
  <a href="https://github.com/long-yi-2019/DropLingo/releases/tag/v1.1.0"><img src="https://img.shields.io/badge/release-v1.1.0-2864DC?logo=github&amp;logoColor=white" alt="Release v1.1.0"></a>
  <a href="https://github.com/long-yi-2019/DropLingo/releases/download/v1.1.0/DropLingo-1.1.0-windows-x64.zip"><img src="https://img.shields.io/badge/Windows-x64-0078D4" alt="Windows x64 便携版"></a>
  <a href="docs/verification/v1.1.0/README.md"><img src="https://img.shields.io/badge/Ren%27Py-8.6.2_tested-A43F77" alt="Ren’Py 8.6.2 已测试"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-237F54" alt="License GPL-3.0-only"></a></p>

<p align="center">
  <strong>装好补丁，关掉 DropLingo，照常开玩。</strong><br>
  自备 API 翻译游戏，已有补丁可离线安装。
</p>

<p align="center">
  <a href="https://github.com/long-yi-2019/DropLingo/releases/download/v1.1.0/DropLingo-1.1.0-windows-x64.zip"><strong>⬇️ 下载 Windows 便携版</strong></a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#翻译模式">三种模式</a> ·
  <a href="#查漏译">查漏译</a> ·
  <a href="docs/guide.md">玩家手册</a> ·
  <a href="https://github.com/long-yi-2019/DropLingo/releases/tag/v1.1.0">发布说明</a>
</p>

| 《夜班列车》 · 原版 | 安装简中补丁后 |
|:---:|:---:|
| ![日文选项，列車に乗る、駅で待つ](docs/verification/japanese-original.png) | ![中文选项，上车、在车站等](docs/verification/japanese-translated.png) |

<details>
<summary><strong>再看一段英文对白</strong>　变量和换行会保留吗？</summary>

| 《银月学院》 · 原版 | 安装简中补丁后 |
|:---:|:---:|
| ![Alice 告诉玩家还有 10 点魔力](docs/verification/hello-original.png) | ![爱丽丝告诉玩家还有 10 点魔力](docs/verification/hello-translated.png) |

[脚本](tests/games/hello/game/script.rpy)里写的是 `You have [mana] Mana.\nReady?`。[译文](tests/fixtures/zh.json)保留了 `[mana]` 和换行，画面上的 `10` 仍由游戏决定。DropLingo 会检查变量和标签，防止模型误改它们。

</details>

两组截图都来自自制样例，使用随包离线词典。翻译自己的游戏时，译文质量取决于模型和原文。

<a id="快速开始" name="快速开始"></a>

> **V1.1 新功能**　[游戏库](docs/guide.md#v11-游戏库)会从本地读取封面和图标。可切换昼夜主题，点击三花猫暂停动画。翻译时关闭「防剧透」，就能[查看最近 8 条已保存的译文](docs/guide.md#翻译时查看进度与译文)。

## 🚀 快速开始

**[下载 DropLingo 1.1.0 · Windows x64](https://github.com/long-yi-2019/DropLingo/releases/download/v1.1.0/DropLingo-1.1.0-windows-x64.zip)**　[校验值](https://github.com/long-yi-2019/DropLingo/releases/download/v1.1.0/SHA256SUMS.txt) · [全部附件](https://github.com/long-yi-2019/DropLingo/releases/tag/v1.1.0) · [从源码构建](docs/development.md#从源码开发)

玩家只需下载 `DropLingo-1.1.0-windows-x64.zip`，文件名含 `source` 的压缩包供开发者使用。

核对 SHA-256 后，将 ZIP **完整解压到新目录**，双击 `DropLingo.exe`。需要 WebView2，无需另装 Python 或 Ren’Py。当前便携版未做代码签名，[首次启动说明](docs/guide.md)包含运行时问题的处理方法。

[V1.1.0 发布回归](docs/verification/v1.1.0/README.md) · [整作成本与译文盲评](docs/verification/v0.9.1/README.md)

**从旧版升级**　先[备份工作区与存档](docs/guide.md#续传与升级)。把原游戏目录添加到新版游戏库，扫描不收费。已有补丁时可先做[完整性检查](docs/guide.md#补全旧补丁中的界面文字)，按需补全遗漏的界面文字。

> **已经有 `.dlpatch`？** 退出游戏，把补丁拖进[主窗口](docs/verification/v1.1.0/home.png)，选好游戏，核对版本和匹配条数后安装。全程离线，不用配置 API。也可以[导出补丁、恢复备份或卸载](docs/guide.md#离线安装和分享补丁)。

**游戏可能已经有中文。** 先拖入游戏，无需密钥。发现较完整的中文时，DropLingo 会[建议你先打开游戏](docs/verification/v0.9.0/offer.png)。到语言菜单里切换中文，可能一次模型请求都用不上。点「仍要翻译」可以查看三档模式，发送游戏文本前仍需确认。[了解判断依据与两款游戏的实测结果](docs/verification/v0.9.0/README.md)

### 用自己的模型翻译

1. **拖入游戏。** 备份存档，退出游戏。把游戏副本的 EXE 或文件夹拖进窗口，本机扫描会列出兼容性、待译条数和初步估算。
2. **先定预算。** 在「设置」填入 OpenAI 兼容接口、模型名和密钥。模型需能返回 JSON。在「计价与预算」填写单价和上限。
3. **试译再继续。** 初次推荐「质量」。点「AI 分析游戏」确认译名，再选「试译并估算」。满意后继续即可，已保存的试译会复用。
4. **回到游戏。** 安装后照常从游戏原来的 EXE 启动，保持原始语言，看看菜单、对白和选项。遇到方框或文字挤出边框，可单独调字体和字号，无需重译。

| 🌙 夜间 · 实时译文 | ☀️ 白天 · 实时译文 |
|:---:|:---:|
| [![夜间主题，翻译进度、费用与双语对照](docs/verification/v1.1.0/studio-night.png)](docs/verification/v1.1.0/studio-night.png) | [![白天主题，游戏库、原文与简中译文](docs/verification/v1.1.0/studio-day.png)](docs/verification/v1.1.0/studio-day.png) |

<sub>V1.1.0 实机截图，使用自制故事和本机模拟接口。图中的速度、费用与缓存命中率仅供演示。点击可查看大图。</sub>

<a id="翻译模式" name="翻译模式"></a>

## 🎛️ 翻译模式

| 模式 | 适合的场景 | 生成补丁 |
|---|---|---|
| ⚡ 快速 | 想尽快开玩。按场景分批，参考相邻对白，跳过 AI 术语分析和校对 | 校验后自动安装 |
| ✨ 质量 | 几十小时的长篇。先统一人名，按剧情线参考前文，默认用 AI 校对重点句子 | 检查通过后自动安装 |
| 🛠️ 专家 | 想亲自改译。逐句修改、锁定译文，调整术语、规则、提示词和并发数 | 保存草稿，手动生成 |

**翻到一半要关机？** 三档都能[暂停和续传](docs/guide.md#续传与升级)。游戏出了新版，还能[关联旧项目](docs/guide.md#游戏更新后怎么翻)，先看有多少译文可沿用，再决定要重译多少。

<a id="查漏译" name="查漏译"></a>

## 🔎 查漏译

### 为什么台词都翻完了，捡到的物品还是英文？

战利品气泡可能只写了 `[title]：[detail]`。捡到物品时，游戏才把名称和说明填进去。即便两者都有译文，直接填入变量也可能显示英文。

DropLingo 从显示位置往回追，检查文字来自哪里、走过哪些分支、填入时有没有查找译文。打开「兼容性详情 → 翻译状态分析」，就能看到[判断依据和候选原文](docs/verification/v0.8.8/risks.png)。

| 同一个位置可能显示什么 | DropLingo 怎么处理 |
|---|---|
| 背包数量 `3`、玩家自己取的名字 | 能确认来源时，折叠到「无需翻译」 |
| 战斗命中时显示 `-12`，闪避时显示 `MISS` | 保留英文分支，提示可能漏译 |
| 有中文译文，气泡却直接填入英文名称和说明 | 对符合条件的模板提供修复预览，确认后离线备份、修复并复测 |

**旧补丁也能查漏。** 在《Cosy Cafe》0.14.2 的[离线回归](docs/verification/v1.1.0/README.md#真实游戏)中，保留了旧稿的 25,744 条译文，并补全了 135 条菜单和提示等文字。其中 84 条使用此前核定的译文。

**在《Goddesses’ Whim》0.4.7 中，修复一个模板后，8 个受测气泡全部显示中文。** [查看物品与气泡回归](docs/verification/v0.8.7/README.md)

<details>
<summary>还有多少位置需要人看？展开 158 处动态显示的核对结果</summary>

在这款游戏的 158 处样本中，65 处数值和 2 处玩家命名可以排除。17 处提示可能漏译，另外 74 处仍待核实。15 处既可能显示数字又可能显示文字的位置都保留了。

使用隔离的 Ren’Py 8.6.2 和预设状态定向验证。部分升级提示和彩色人名仍显示英文，未走完所有路线。[逐项分类与测试边界](docs/verification/v0.8.8/README.md)

</details>

<a id="常见问题" name="常见问题"></a>

## 💬 常见问题

<details>
<summary><strong>能先试用，不花 API 费用吗？</strong></summary>

可以。把发行包中的 `tests\releases\hello\archive` 拖进窗口，应该能看到 10 条待译文本。用[离线词典示例](docs/guide.md#cli-两分钟离线验收)还能走完安装和卸载流程。词典只覆盖随包样例。

</details>

<details>
<summary><strong>只有 RPA 或 RPYC，能翻译吗？</strong></summary>

支持 UTF-8 `.rpy`、RPC2 格式的 `.rpyc`、标准 RPA-3.0 归档内的编译脚本及混合布局。主要验证 Ren’Py 8.6.2。暂不支持 APK、加密或定制封包。图片文字、复杂脚本和未走到的分支仍可能漏译。

请只处理来源可信且获准使用的游戏。静态扫描不启动游戏。完整性检查中的引擎回放会在隔离环境运行副本脚本，抽查菜单和开场，不读取玩家存档。

</details>

<details>
<summary><strong>哪些内容会发给模型？费用怎么算？</strong></summary>

扫描、查看估算、离线安装补丁都不调用模型。AI 分析、试译、翻译和校对会向所选服务发送相关文本与上下文，可能产生费用。「测试连接」可能单独计费，不受游戏预算限制。[计价与预算](docs/guide.md#计价与预算)

原文与译稿以明文保存在本机工作区。密钥默认仅用于本次运行，选择记住后存入 Windows 凭据管理器。[隐私与故障处理](docs/guide.md#隐私与故障处理)

</details>

<a id="参与开发" name="参与开发"></a>

## 🛠️ 参与开发

Rust 核心与 CLI · Tauri 2 + React + TypeScript 桌面端 · SQLite 本地工作区

请将仓库放在 D 盘，按[开发指南](docs/development.md)准备环境。常规测试可使用自制样例和本地模拟接口。[系统设计与流程图](docs/architecture.md) · [翻译质量评测](docs/quality.md) · [开发路线](ROADMAP.md)

遇到漏译或乱码，欢迎[提交 Issue](https://github.com/long-yi-2019/DropLingo/issues)。请附软件和引擎版本、复现步骤及预期文字，最好有一小段自制脚本。请隐去个人路径，不要上传密钥、工作区、存档或完整游戏。

<a id="许可证" name="许可证"></a>

## 📜 许可证

DropLingo 自有代码采用 [GNU GPL 第 3 版](LICENSE)（`GPL-3.0-only`），附[第 7 条汉化补丁输出例外](PATCH-EXCEPTION.txt)。

- **制作补丁**　可在补丁或使用该补丁的游戏中使用、修改和分发工具自动写入的自有模板及说明。仅因包含这些内容，无需为补丁或游戏采用 GPL 或提供源码。
- **修改工具**　分发 DropLingo 本身或其受 GPL 覆盖的修改版时，仍须遵守 GPL 第 3 版，包括提供相应源码。补丁输出例外不涵盖翻译工具本身。
- **第三方内容**　例外不授予发布游戏原作、译文、[字体](assets/fonts/README.md)或[第三方组件](docs/third-party.md)的权利。请分别遵守其授权条件。
