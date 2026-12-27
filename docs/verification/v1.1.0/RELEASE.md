# DropLingo 1.1.0 · Windows x64

这次可以把常玩的 Ren’Py 游戏放进游戏库，随时回来看翻译进度。已经装过汉化的游戏，也可以单独查漏补译。

## 第一次使用

1. 下载 [DropLingo-1.1.0-windows-x64.zip](https://github.com/long-yi-2019/DropLingo/releases/download/v1.1.0/DropLingo-1.1.0-windows-x64.zip) 和 [SHA256SUMS.txt](https://github.com/long-yi-2019/DropLingo/releases/download/v1.1.0/SHA256SUMS.txt)。其余压缩包供开发者使用。
2. 核对校验值，完整解压到新目录，双击 `DropLingo.exe`。需要 Microsoft Edge WebView2 运行时。本版未做代码签名。
3. 先备份存档，退出游戏。将英文或日文游戏副本的 EXE 或目录拖进窗口。扫描在本机完成。提示已有中文时，先检查游戏的语言菜单。
4. 已有 `.dlpatch` 可拖入窗口离线安装。自己翻译需要兼容的模型服务。先看预检和费用估算，再决定是否提交游戏文本，建议从小样试译开始。

## 这次更新了什么

- **游戏库与昼夜主题**　搜索、置顶和重新定位游戏。自动读取本地封面、菜单图或图标，缺图时显示内置咖啡馆插画。点击三花猫可以暂停动画。
- **实时译文**　默认开启防剧透。关闭后可查看最近 8 条已校验并保存的原文和译文，暂停跟随、查术语和查看问题统计。预览不额外调用模型。
- **补全旧补丁**　增强了菜单、悬浮提示和跨界面传参的识别。先复用已有译文，并提供补全预览。写入前会核对变量并备份原补丁。

## 从旧版升级

请先备份工作区和游戏存档，保留旧版目录。在新版添加原游戏目录，核对补丁和任务状态。已完成翻译时，可先做「完整性检查」，无需为了升级整作重译。旧版本的任务和补丁可能只匹配部分文本，请核对提示后再继续。

本版面向 Windows x64，主要验证 Ren’Py 8.6.2。封面暂不读取 RPA 内的图片。图片中的文字、动态生成的文本和特殊脚本仍可能漏译。请只处理有权使用的游戏。真实游戏回归覆盖部分场景，未逐条通关验证。

[玩家手册](https://github.com/long-yi-2019/DropLingo/blob/v1.1.0/docs/guide.md) · [回归记录](https://github.com/long-yi-2019/DropLingo/blob/main/docs/verification/v1.1.0/README.md) · [与 V1.0.0 对比](https://github.com/long-yi-2019/DropLingo/compare/v1.0.0...v1.1.0)

## 源码与校验

[v1.1.0 对应源码](https://github.com/long-yi-2019/DropLingo/tree/v1.1.0)与第三方源码分别打包。使用 PowerShell 的 `Get-FileHash .\DropLingo-1.1.0-windows-x64.zip -Algorithm SHA256` 即可核对便携包。DropLingo 自有代码采用 GPL-3.0-only，附带汉化补丁输出例外。第三方组件沿用各自许可。

| 文件 | SHA-256 |
| --- | --- |
| `DropLingo-1.1.0-windows-x64.zip` | `2f8cd75411390737e64e469e2862bb14e903a28153f6c9085421b3ef8c24bd78` |
| `DropLingo-1.1.0-source.zip` | `2734316e7c6e908f7abda8f029feab98adfa6184bfba494d7f443d279c270e0d` |
| `DropLingo-1.1.0-third-party-sources.zip` | `3c92499caee953d12283de3f931666716ae1edeb7b707473c4fdb8b3e71437d9` |
