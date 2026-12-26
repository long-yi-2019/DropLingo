# 04　竞品与替代方案

[返回第一次评审](../README.md) · 1.3 · 评审稿 0.1 · 2026-12-23

**从拖入游戏 EXE 到生成中文补丁，已有直接对手公开了完整流程。** [LinguaGacha 的 Ren’Py 指南](https://github.com/neavo/LinguaGacha/wiki/BestPracticeForRenPy)写明如何拖入、翻译和审校，玩家仍需准备副本、选择导出方式、放回译文。[GameGlot](https://gameglot.itch.io/gameglot-translator)还把选择启动文件、接入自己的模型、适配字体和移除译文放进同一条流程。仅凭 EXE 入口、自选 API、术语表或三档模式，很难说明玩家为什么要换工具。

本次建议优先验证一个问题。**读不懂原文、只认识游戏启动图标的人，能否少做专业判断，又清楚知道会花什么钱、发出哪些文字、遇到问题怎样恢复？** 这一假设对应[原始需求](01-requirement-inventory.md) BR-001～003、UR-001～004、FR-001～002 和 AI-001～003。恢复能力属于评审建议。

## 怎么读这份比较

- **公开说明**包括作者手册、仓库、许可文件和发行说明。下表默认均属此类。版本号标识本次查到的发行记录，动态手册可能先于或晚于该版本。门槛按玩家实际需要准备的东西和作出的决定描述。
- **单例反馈**单列原帖与背景。**本次实测为零**，未安装竞品、运行游戏或调用翻译接口。作者测试归为自述。没有可比的用时、费用、覆盖率或故障率数据。
- **未核**表示所查资料无法确认。“断点”指同一任务中断后的续做，“增量”指换了游戏版本后沿用旧译。能保存工程、能复用缓存、能撤回已安装的补丁是三件不同的事。

## 从哪里开始，玩家还要做什么

### 能在开玩前生成游戏译文的直接对手

| 工具与版本 | Windows 安装、导入及自动化范围 | 玩家仍需决定或准备的事项 | 源码和授权标识 |
|---|---|---|---|
| LinguaGacha [0.153.0](https://github.com/neavo/LinguaGacha/releases/tag/MANUAL_BUILD_v0.153.0) | ZIP 解压。[助手模式](https://github.com/neavo/LinguaGacha/wiki/BestPracticeForRenPy)可拖 EXE 或目录，确认备份后自动解开 `.rpa`、提取编译脚本。 | 指南要求干净副本。缺 `.rpyc` 时建议先运行原版。完整游戏也可直接批量处理，单独的 `.rpy` 要走助手模式。[两条路径的区别](https://github.com/neavo/LinguaGacha/wiki/FAQ) | [当前仓库](https://github.com/neavo/LinguaGacha)公开展示源码，作者声明保留权利并限制修改、分发等，另列译作署名要求。 |
| [GameGlot 4.0.7](https://gameglot.itch.io/gameglot-translator) | 解压，选择游戏 EXE、语言和服务，预先生成译文。项目页明确排除受保护或加密的归档。 | 试用每款游戏最多 1,000 行，完整翻译按游戏取得支持者密钥。模型服务另选。 | 发布页提供成品。源码许可未核。 |
| [RenpyBox 0.10.1](https://github.com/Dclef/renpybox/releases/tag/v0.10.1) | 安装包或 ZIP。[一键向导](https://docs.dclef.com/util/renpybox.html)选游戏根目录，自动解包、补反编译。勾选官方抽取才会在该步骤自动找游戏 EXE 并执行。 | 选择抽取方式、术语及禁翻项。校对、写入和应用是不同操作。另有助手串联流程。 | [公开仓库，AGPL-3.0](https://github.com/Dclef/renpybox) |
| yschdxm/[renpy-translator 0.5.16](https://github.com/yschdxm/renpy-translator/releases) | [安装包或便携版](https://github.com/yschdxm/renpy-translator)。拖目录或 ZIP，识别引擎、匹配并下载开发工具包（SDK）、解包、反编译。 | 仅有编译脚本时，Windows 安装包已带反编译环境，便携版可能要另配。缺精确版本时可回退至同大版本 SDK。 | [LICENSE 标为 MIT](https://github.com/yschdxm/renpy-translator/blob/master/LICENSE)，说明页另有个人使用声明。 |
| MerceMay/[RenpyTranslator 0.2.0](https://github.com/MerceMay/RenpyTranslator/releases) | [Windows x64 ZIP](https://github.com/MerceMay/RenpyTranslator)。选根目录和字体，一键在副本内解包、处理编译脚本、调用引擎抽取、翻译、生成并检查补丁。 | 需要副本空间。游戏自带环境不全时需匹配 SDK。作者明确提示仍会执行游戏初始化代码。 | [公开仓库，GPL-3.0](https://github.com/MerceMay/RenpyTranslator) |

### 玩家或译者可能选择的其他路径

| 工具与版本 | 从输入到结果 | 主要门槛和授权标识 |
|---|---|---|
| Translator++ [公开版 8.8.9](https://dreamsavior.net/download) | Windows 压缩包，需相应运行库。按游戏建翻译工程，编辑或批译后导出补丁。旧版 [RenParser 记录](https://dreamsavior.net/update-info-translator-ver-5-8-12/)已涉及 RPYC 反编译，当前各归档变体及拖 EXE 范围未核。 | 需管理工程和暂存文件。支持者可先用新版。[公开组件](https://dreamsavior.net/files/docs/tpp/js_TranslatorEngine.js.html)标注 GPL-3.0 或后续版本，整包与插件许可未核。 |
| AiNiee [7.3.1](https://github.com/NEKOparapa/AiNiee/releases/tag/AiNiee7.3.1) | 下载桌面包，配置接口、拖入输入文件夹、批译、校对并按原格式导出。可接 Ren’Py 导出文件或 Translator++ 的 `.trans` 工程。 | [作者指南](https://github.com/NEKOparapa/AiNiee)要求游戏另配提取工具或助手，仍需安排回填。公开仓库标注 AGPL-3.0，另有使用声明。 |
| [RenpyLens 2.1.0](https://github.com/liuyuan-wen/RenpyLens/releases/tag/v2.1.0) | Windows x64 便携包，需 WebView2。拖 EXE 启动游戏或接入已运行窗口，在游玩中翻译对白、姓名、选项。 | [项目说明](https://github.com/liuyuan-wen/RenpyLens)列出浮窗、屏幕识别及可选内嵌。核心 GPL-3.0，附插件例外。内嵌、自动收集角色等属会员插件。 |
| [LunaTranslator 12.1.4.11](https://github.com/HIllya51/LunaTranslator/releases/tag/v12.1.4.11) | [解压运行](https://docs.lunatranslator.org/zh/README.html)。从游戏进程取文本（HOOK）或识别屏幕文字（OCR），显示在翻译窗，部分游戏可内嵌。 | 要选取文方式、适配显示。[公开仓库，GPL-3.0](https://github.com/HIllya51/LunaTranslator) |
| Ren’Py 原生，[8.6.2 发行页](https://www.renpy.org/release/8.6.2) | SDK 启动器打开项目，按语言生成或更新 `game/tl/` 下的翻译模板，译者填写对白和界面字符串。 | [标准流程](https://www.renpy.org/doc/html/translation.html#generating-translation-files)需要项目脚本或作者提供模板。另有运行时收集路径。[引擎主体 MIT，部分组件 LGPL 等](https://www.renpy.org/doc/html/license.html) |
| [OmegaT 6.1.1](https://omegat.org/) · 通用计算机辅助翻译（CAT） | 可选[带 Java 环境的 Windows 安装包](https://www.omegat.org/download)。译者建项目，导入 PO 等文件，利用记忆库和术语表逐段翻译，生成目标文件。 | 需另行准备可编辑文本并回填游戏。官网标注自由软件，GPL-3.0。 |

许可栏仅记录公开标识，未逐包审计，也不判断代码、字体、译作或游戏能否再分发。

## 翻译、检查和恢复能做到哪一步

| 工具 | 模型、语境与译名 | 校验、交付与撤回 | 断点与增量 |
|---|---|---|---|
| LinguaGacha | [多家 API、自定义及本地服务](https://github.com/neavo/LinguaGacha/wiki/ModelManagement)。[批译可带前文，默认额外带 0 条](https://github.com/neavo/LinguaGacha/wiki/Settings)。助手可提取人名、地名和术语。 | [助手检查控制符、插值和语法](https://github.com/neavo/LinguaGacha/wiki/BestPracticeForRenPy)。默认覆盖包，另可选独立 `tl` 包，放入游戏后可删除还原。简中自动配字体。直接批译不自动提术语或审校。 | [工程可迁移已完成译文、补译变更](https://github.com/neavo/LinguaGacha/wiki/FAQ)。异常退出后能续到何处未核。 |
| GameGlot | 可选云端 API、自定义地址、本地模型。[按场景提供说话人、前文和姓名表](https://gameglot.itch.io/gameglot-translator/devlog/1754257/gameglot-40-ai-translation-that-knows-whos-talking)。[4.0.7](https://gameglot.itch.io/gameglot-translator/devlog/1876300/gameglot-407-is-out-ai-translation-with-dialogue-context)在专家模式单译一行可附带工程顺序中前两行、后一行。 | [项目页](https://gameglot.itch.io/gameglot-translator)称保留受支持的格式、适配字体、可移除译文，部分游戏可切回原文。遇到结构错误是否阻止安装未核。 | 作者称额度耗尽可下次继续，可补译缺项、保留更新前的人工修改。崩溃恢复和改模型后的复用条件未核。 |
| RenpyBox | [预设免费接口、多家模型及自定义端点](https://github.com/Dclef/renpybox)。可扫描人名、维护角色卡、世界观、术语和禁翻表。 | [任务页](https://docs.dclef.com/util/renpybox.html)可重译失败项、写入 `tl`、应用译文和处理字体。提供缺失扫描、缩进与引号检查。 | 向导支持续译和增量抽取。[0.10.1](https://github.com/Dclef/renpybox/releases/tag/v0.10.1)列出翻译快照恢复入口和回档失败处理。快照覆盖范围不代表能恢复整个游戏。 |
| yschdxm | [OpenAI 兼容接口](https://github.com/yschdxm/renpy-translator)。三档调节批译时使用角色画像、术语和建议的深度，可编辑风格指南。 | 导出游戏时处理姓名、字体、语言入口和百分号，作者称用 SDK 校验并尝试修复编译错误。更新工程可回滚，已安装译文的卸载边界未核。 | [0.5.16](https://github.com/yschdxm/renpy-translator/releases)记录中断保留已校验译文。换版按原文继承，近似句预填后列入复核。 |
| MerceMay | [有道免密钥接口](https://github.com/MerceMay/RenpyTranslator/releases)。无需密钥仍可能限流。自定义模型、跨句语境和术语表未核。 | [作者说明](https://github.com/MerceMay/RenpyTranslator)列出占位符检查、原版与补丁版引擎诊断对照。可装双语或单语补丁，备份同名文件，恢复时遇到手工修改会停止。 | 缓存、断点和失败重试有说明。跨游戏版本识别改句的规则未核。 |
| Translator++ | [公开版含 OpenAI 插件](https://dreamsavior.net/translator-8-8-9-is-going-public/)。[按出现位置分译](https://dreamsavior.net/docs/translator/getting-started/translation-by-context/)的示例用的是 KS 脚本，Ren’Py 适用范围未核。 | [8.11 赞助版说明](https://dreamsavior.net/translator-8-11-built-in-ai-assistants-retro-console-translation-and-faster-workflows/)有批译上下文、长度检查及拦截选项。不能据此推定公开版具备。删除暂存文件可能影响补丁生成。 | [用新版游戏建工程并导入旧 .trans](https://dreamsavior.net/docs/translator/faq/what-should-i-do-if-the-source-material-has-been-updated-or-upgraded/)，也可作词表。批译故障续做未核。 |
| AiNiee | [接口、角色与背景设置](https://github.com/NEKOparapa/AiNiee)，可自动提取术语、配置前文及禁翻项。 | [文译设置](https://github.com/NEKOparapa/AiNiee/wiki/设置‐文译设置)检查原文残留、换行数量等。以文本或工程交付，后续的游戏内显示仍需核对。 | [工作区可保存进度继续](https://github.com/NEKOparapa/AiNiee/wiki/功能‐文本翻译)。自动比对游戏新旧版的范围未核。 |
| RenpyLens | [自带通道、自选 API 或本地模型](https://github.com/liuyuan-wen/RenpyLens)。可用前文、角色备注、人工改名，部分功能依赖插件。 | 实时显示并可移除取文组件。作者提示模型长推理可能拖慢响应，甚至让推理内容混入译文。 | 本地缓存保留人工修改。整包续译与新版补丁迁移不适用于所比实时流程。 |
| LunaTranslator | [模型接口可设地址、密钥、历史句数](https://docs.lunatranslator.org/zh/guochandamoxing.html)。[人名词典](https://docs.lunatranslator.org/zh/transoptimi.html)可从游戏元数据预填。 | [内嵌说明](https://docs.lunatranslator.org/zh/embedtranslate.html)提示字符集、缺字体和等待译文造成的停顿。能显示当前句，无法据此判断未走分支。 | 对所比实时路径，整包断点和游戏升级迁移不适用。 |
| Ren’Py 原生 | [对白按翻译单元区分](https://www.renpy.org/doc/html/translation.html#translation-units)，菜单等同文可用 `{#…}` 标记消歧。所述模板流程由译者填词，未核内置模型或自动术语。 | 按语言加载译文。[Lint 能提示潜在问题](https://www.renpy.org/doc/html/developer_tools.html#lint)，仍需实际游玩检查。 | 译者保存脚本后可继续，重新生成可更新模板。原文变化可能改变单元标识。 |
| OmegaT | 模糊匹配、术语表与[机器翻译 API](https://omegat.sourceforge.io/manual-standard/en/chapter.dialogs.preferences.html)。角色名可作术语，游戏场景理解未核。 | [手册](https://omegat.sourceforge.io/manual-standard/en/chapter.menus.html)支持检查标签，可禁止生成有标签问题的目标文件。对 Ren’Py 控制语法的识别范围未核。 | 定期保存翻译记忆。源文件变更后重载、复用旧译，仍需判断同文在新语境是否适用。 |

## 公开反馈能支持哪些判断

| 单例证据 | 可以提出的问题 | 证据局限 |
|---|---|---|
| [GameGlot 玩家评论](https://itch.io/post/17950186)肯定上手和翻译速度，也提到借助对照文件和 CSV 修正人名、缩写。 | 读不懂原文的人，是否也能看出哪里需要改名？ | 评论涉及多种引擎，未给出统一计时或明确版本。 |
| [LinguaGacha #1255](https://github.com/neavo/LinguaGacha/issues/1255)，2026-12-19。用户找不到跳过试译的设置，维护者答复可在对话中要求改变流程，标记为非缺陷。 | 玩家能否在产生调用前看懂哪些动作可选？ | 无法证明每次导入都会收费，也不能据此认定工具无法关闭试译。 |
| [AiNiee #662](https://github.com/NEKOparapa/AiNiee/issues/662)，2025-06。Ren’Py 用户想换模型润色，文件里仍有译文，重启后却找不到已完成任务。维护者讨论了放宽限制，随后关闭。 | 翻译完成后还能否找回、改译或继续校对？ | 未标版本。没有证据证明译文被删除，也未复现于 7.3.1。 |
| [anonymousException/renpy-translator #59](https://github.com/anonymousException/renpy-translator/issues/59)，2025-02，Windows 2.5.7。用户称一键翻译后进入存档页或读档报错，换服务后没有报错却仍是原文。 | 能否分别识别“译文生效”和“存读档正常”？ | 另一个同名项目。日志涉及时间格式化，未确认根因，也未证明存档损坏。 |

## 供第一次评审的差异化假设

| 待验证的判断 | 最有力的现成对照 | 什么证据会使判断改变 |
|---|---|---|
| 玩家在意从找到 EXE 到看到第一个可理解的选项之间，需要自己决定多少件专业问题。 | LinguaGacha 已能拖 EXE，GameGlot 可预译，RenpyLens 能边玩边译。 | 若有、无 API 经验的玩家主要都卡在获取模型服务，或更愿意即时阅读，继续简化选文件的收益可能很小。 |
| 玩家想选少数容易理解的中文译名，且能放心跳过其余问题。 | yschdxm 已有三档和角色分析，RenpyBox 已能提取姓名。 | 若必须读原文、先看剧情或频繁猜测才能选，质量档的提问可能增加误判和剧透。应关注选择是否改变后续理解。 |
| 玩家愿意为了明确的发送范围、费用和恢复路径，接受少量必要提示。 | GameGlot 单句翻译可带邻句，RenpyBox 有快照，MerceMay 有安装前检查和恢复保护。 | 若玩家仍说不清会发送什么、怎样撤回，或在提示处放弃，就没有证据表明这套流程更易用。 |
| 开源与自选模型有价值，但不足以单独促成迁移。 | 多个公开仓库已能自选模型。MerceMay 另提供免密钥起步路径。 | 若目标玩家主要看重可审查性或本地推理，需分开研究这群人与首次接触 API 的玩家。 |

建议把这些疑问带回[产品定位](02-product-vision.md)和[用户画像](03-user-personas.md)。游戏结构、覆盖盲区与同文异义详见[领域分析](05-domain-analysis.md)。本轮没有证据能断言哪款工具更安全、更快，或 DropLingo 已具备竞争优势。
