# 05　Ren’Py 汉化领域分析

[返回第一次评审](../README.md) · 1.3 · 评审稿 0.1 · 2026-12-23

**玩家拖入启动文件，希望能读懂剧情、选对分支、从旧存档继续玩。** 找到游戏目录，仍可能读不到剧情。把找到的句子都译完，仍可能漏掉分支。屏幕上出现中文，也不能证明选项含义和存读档都正常。

本节对应[需求来源](01-requirement-inventory.md) U02、U05、U08、U10。建议优先研究英语游戏译为简体中文，日语是否纳入首轮待评审（CR-004）。

引擎行为依据 [Ren’Py 在线手册](https://www.renpy.org/doc/html/translation.html)（查阅时标注 8.6.3），涉及加载细节时另查 [8.6.2.26112614 版本](https://github.com/renpy/renpy/releases/tag/8.6.2.26112614)对应的源码。本节未读取真实游戏，也未运行样例，不能据此认定 DropLingo 已支持任何发行格式或引擎版本。

## 拖入 EXE 后，剧情可能在哪里

| 玩家拿到的文件 | 官方材料能说明什么 | 对自动汉化的影响 |
| --- | --- | --- |
| Windows 启动文件和旁边的目录 | 作者可自定 [EXE 名称](https://www.renpy.org/doc/html/build.html#var-build.executable_name)。通常资源在 [`game/`](https://www.renpy.org/doc/html/language_basics.html#game-directory)，但该版[启动脚本](https://github.com/renpy/renpy/blob/8.6.2.26112614/renpy.py#L32-L71)还会先查与程序同名等目录。 | 选 EXE 是让工具定位安装位置。只复制一个 EXE、选到安装器，或同级有多个候选目录时，不能仅凭扩展名或 `game` 目录名判定目标。 |
| `.rpy` 与 `.rpyc` | 前者是脚本，后者是编译副本。两者可以并存，只有编译副本时引擎仍可加载。[脚本文件规则](https://www.renpy.org/doc/html/language_basics.html#files) | 两份文件可能对应同一段剧情，不能重复计数。没有明文脚本也不能断言没有对白。 |
| 一个或多个 `.rpa` | 作者能将脚本、图片等分装或混装进[资源归档](https://www.renpy.org/doc/html/build.html#archives)。同一扩展名还可能对应[不同格式版本](https://github.com/renpy/renpy/blob/8.6.2.26112614/renpy/loader.py#L123-L214)。 | 看见归档无法确定里面有没有剧情。即使能列出文件，能否读懂其中的编译脚本仍是另一个问题。 |

**作者和玩家掌握的材料不同。** 作者有项目脚本，可在开发工具包（SDK）的[启动器](https://www.renpy.org/doc/html/quickstart.html)里[生成或更新翻译模板](https://www.renpy.org/doc/html/translation.html#generating-translation-files)，通常放在 `game/tl/语言名/` 下。作者还能改原稿、补语境、调整界面再发行。玩家可能只有发行包。官方也介绍了[边玩边收集字符串](https://www.renpy.org/doc/html/translation.html#unsanctioned-translations)的方式，但要运行游戏并看到相应文字。没走过的结局容易漏掉，首次开玩前也拿不到完整清单。

结合 U02 和 U10，建议团队用 SDK 制作和对照样例，玩家无需先学会解包、改脚本或通关。工具没认出游戏、读不到资源、只读到部分内容和未发现可译文字，给玩家的解释应有所区别。

**研究建议（NFR-008）是在分析期间不运行所选程序或游戏脚本。** 即使不启动 EXE，读取文件也有风险。该版引擎读取[归档索引](https://github.com/renpy/renpy/blob/8.6.2.26112614/renpy/loader.py#L135-L144)和[编译脚本](https://github.com/renpy/renpy/blob/8.6.2.26112614/renpy/script.py#L842-L876)时会用到 [pickle 对象还原](https://github.com/renpy/renpy/blob/8.6.2.26112614/renpy/compat/pickle.py#L318-L348)。[Python 官方明确警告](https://docs.python.org/3/library/pickle.html)直接还原不可信数据可能执行代码。

## 哪些字能在开玩前找到

| 玩家看到的内容 | 可提前识别的线索 | 仍有盲区或误译风险 |
| --- | --- | --- |
| 角色名、对白、旁白 | [对白语句和角色定义](https://www.renpy.org/doc/html/dialogue.html)可以写明名字和台词，旁白可省去说话人。 | 名字可能随剧情变化或由玩家输入。角色在脚本中的代号不能当作显示名翻译。 |
| 分支选项和提示 | [菜单](https://www.renpy.org/doc/html/menus.html)可包含固定选项和同屏对白。 | 有的选项只在特定条件下出现。能读到选项不代表当前路线会显示它。应区分选项文字、出现条件和选择后的行为。 |
| 开始、存读档、设置、物品说明 | [界面文字控件](https://www.renpy.org/doc/html/text.html)可以包含固定文案。作者也会用 [`_()` 标出待译文字](https://www.renpy.org/doc/html/translation.html#menu-and-string-translations)。 | 自制界面可能临时取值。部分[引擎自带文字](https://www.renpy.org/doc/html/translation.html#primary-and-alternate-languages)来自公共资源。项目脚本清单无法代表整套界面。 |
| 姓名、余额、状态组合成的句子 | 可识别含有[插值](https://www.renpy.org/doc/html/text.html#interpolating-data)的固定句型。 | [游戏逻辑](https://www.renpy.org/doc/html/python.html)可在运行时拼接内容。译完句型也可能留下外文状态值。 |
| 标题图、地图标记、画进按钮的文字 | 官方支持[按语言替换图片等文件](https://www.renpy.org/doc/html/translation.html#image-and-file-translations)。 | 图片中的字没有对应的脚本文句时，翻译字符串对画面无效。 |

**覆盖率要说明分母。** 假设一条台词在三条路线各出现一次，按原文去重后可能只剩一条。译完这一条，无法证明三处都显示正确，也无法说明未读归档中还有多少句。建议分别说明识别到的出现次数、不同待译文本数、已处理数量及已知盲区。对未知总量不报“全游戏完成率”。注释、文件名、控制逻辑和已有译文也不宜混入原文规模。

## 为什么改一个词可能影响另一条路线

Ren’Py 有两种可以配合使用的文字翻译机制。选择哪种会改变玩家纠正一处翻译时受影响的范围。

| 引擎机制 | 玩家的收益 | 限制 |
| --- | --- | --- |
| 按[对白单元](https://www.renpy.org/doc/html/translation.html#translation-units)翻译 | 引擎按单元标识匹配译文。同一句在不同场景可有不同语气。 | 标识通常与前面的剧情标签及单元内容有关，作者也可[指定标识](https://www.renpy.org/doc/html/translation.html#tips)。游戏更新后，原文与旧译的关系可能变化。菜单和界面还需另看。 |
| 按[原文字符串](https://www.renpy.org/doc/html/translation.html#menu-and-string-translations)翻译 | 相同原文可复用，适合重复按钮和菜单，也能用于没有对应对白翻译的台词。 | 同一语言下，完全相同的原文通常共享一份译文。一次修改可能影响其他场景。 |

例如，存档按钮和救人选项都写着 `Save`。如果两处共用同一原文，译成「存档」会误导救人那一幕。即使 AI 理解前后文，只有一个对应位置时也无法同时呈现两个译法。作者可用 `Save{#file}`、`Save{#rescue}` 这样的隐藏标记区分。该版引擎[先找完整原文，未命中时还会去掉标记重试](https://github.com/renpy/renpy/blob/8.6.2.26112614/renpy/translation/__init__.py#L506-L525)。因此，保留作者给出的区别、说明一处修改会影响哪些地方，比单看去重比例更有用。

**有些字符会改变游戏行为。** 标准[文字显示流程](https://www.renpy.org/doc/html/text.html)先翻译，再代入变量，随后应用样式、排版并绘制。下面是自拟片段。

- `[name!q]` 会保护代入内容中的标签字符，`[mood!t]` 会请求翻译代入值。翻错变量名或漏掉修饰符，可能导致报错、显示错人或中外文混杂。[插值规则](https://www.renpy.org/doc/html/text.html#interpolating-data)
- `{w}` 等待点击，`{nw}` 使一句话显示完后自动继续。两者互换会改变阅读节奏。游戏还可定义自己的标签，不能从外形推断用途。[对白标签](https://www.renpy.org/doc/html/text.html#dialogue-text-tags)与[自定义标签](https://www.renpy.org/doc/html/custom_text_tags.html)
- `[[`、`{{` 和 `\n` 分别可表示字面的左方括号、左花括号和换行。随意去掉重复符号或反斜线会改变含义。[转义规则](https://www.renpy.org/doc/html/text.html#escape-characters)

自动检查能发现部分字段丢失、数值变化和标签损坏。即使结构完整，也仍可能把「不要救他」译成「救他」。快速、质量、专家三档的参与程度可以不同，保护游戏行为的底线应相同。

## 从装上补丁到恢复原版

| 玩家遇到的问题 | 已知原因 | 产品风险判断 |
| --- | --- | --- |
| 补丁装好了，重启仍是外文 | [启动语言](https://www.renpy.org/doc/html/translation.html#default-language)受游戏配置和上次选择等因素影响。原作语言在引擎里称为 `None`，它可以是任何语言。 | 写入文件不能证明中文已启用。强制改语言可能覆盖玩家原有选择，切回原文和卸载都需考虑这个影响。 |
| 游戏已有中文，叠加后报错 | 现有翻译可能随游戏发行。该版引擎在同一语言中[重复登记相同原文会抛出异常](https://github.com/renpy/renpy/blob/8.6.2.26112614/renpy/translation/__init__.py#L479-L504)。 | 两个补丁即使文件名不同也可能冲突。发现可用中文时优先提示，来源或冲突不明时保留玩家现状，避免覆盖或混译。 |
| 对白能读，名字和按钮却是方框或被截断 | [默认字体缺少中文字符](https://www.renpy.org/doc/html/text.html#non-english-languages)，[不同界面元素的字体设置](https://www.renpy.org/doc/html/gui.html#translation-and-gui-variables)可能各自生效。 | 有中文译文仍要看字形、换行、长选项和按钮宽度。默认界面显示正常不足以推断自定义界面也正常。 |
| 更新后旧译错位、旧档读不回去 | [存档](https://www.renpy.org/doc/html/save_load_rollback.html#what-is-saved)包含当前语句、返回位置及变量等状态，[编译脚本中的标识](https://www.renpy.org/doc/html/build.html#the-old-game-directory)影响跨版本恢复。 | 原文匹配和存档定位是两个问题。工具不写玩家存档是可控边界，更新前后的读档兼容还受原作影响。旧译也需重新确认适用范围。 |
| 卸载后中文还在，或中断后无法启动 | [孤立的编译副本仍可加载](https://www.renpy.org/doc/html/language_basics.html#files)。游戏也可能记住语言偏好。 | 恢复范围应限于能确认归属的补丁及其衍生文件。不要清空翻译目录或重置玩家数据。中断、文件被手改或写入受阻时，应保留原有可用状态。 |

## 领域证据对评审的影响

本轮对应 [G1-2 和 G1-3](../open-questions.md)，只评审研究对象和可玩性目标。具体停止条件和文本发送时机留给 G2-2、G2-3，兼容承诺留给 G3。

1. **入口与范围。** Windows 先行。玩家选 EXE，团队用自制项目研究常规目录、编译脚本和归档发行包。把读不到的格式明确列作限制，避免将解包负担转给玩家。
2. **“能玩”的含义。** 优先保证剧情、角色名、关键选项和基本操作可读，保留原有行为与恢复路径。可识别的固定文本和句型属于首轮研究对象。动态拼接、图片中文字、任意自定义界面和不同引擎版本的完整覆盖留待证据支持。
3. **自动处理的停止点。** 目标不明、已有补丁归属不清、关键控制符损坏或任务中断时，建议停止安装并解释原因。若只能读到部分资源，建议先说明可能漏掉哪些剧情，再由后续评审决定能否安装部分译文。送往外部模型的内容还可能包括玩家没走过的路线，应在发送前说明范围。
4. **APK 留作电脑端后续输入。** [Ren’Py 的 Android 发行](https://www.renpy.org/doc/html/android.html#building-android-applications)区分通用 APK 和 Play Bundle，大型游戏还可能[另行下载内容](https://www.renpy.org/doc/html/android.html#very-large-games)。[Android 应用签名](https://developer.android.com/studio/publish/app-signing)影响覆盖安装和更新。即使电脑能读出文本，仍需单独研究安装、更新和进度保留。U08 明确了处理地点，安卓客户端和首轮 APK 支持均在本轮范围外。

**仍缺的证据来自自制游戏。** 同一段剧情在不同发行形式下能找到多少，哪些选择和动态名字实际显示了译文，已有语言设置与中文字体是否正常，旧进度能否跨安装、卸载和更新继续，都需要实机观察。应同时保留未打补丁时的表现，才能区分原作变化与汉化引入的问题。结论只适用于实际观察过的样例、引擎版本和发行形式。

