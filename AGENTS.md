# DropLingo 开发入口

- 用户约束：所有下载、依赖缓存和下载临时目录放在 D 盘，不往 C 盘下载。不要在盘符根目录新建文件夹。使用项目内的 `.tools`、`target` 和 `workspaces` 分别存放依赖、测试临时副本和需要保留的本地资料。清理本轮临时产物时保留玩家数据和交付包。Windows 开发前先从项目根目录运行 `. ./scripts/dev-env.ps1`，该脚本只修改当前会话。

- 开工先读 [ROADMAP.md](ROADMAP.md)，确认当前版本、已确认的范围、下一项工作和验收状态。未来版本先列简短计划，等待项目负责人确认。
- [README.md](README.md) 是项目首页。[玩家手册](docs/guide.md) 随发行包提供，[开发指南](docs/development.md) 提供运行、测试和打包命令。[设计与流程图](docs/architecture.md) 说明模块边界。旧调研只供查证。
- 采用 TDD。先运行能复现问题的失败测试，再实现和回归。默认用自制样例、离线词典和本地模拟接口验证。
- 完成一项就同步路线图及对应测试。行为或接口变化时同步说明与设计，版本交付时将实际测试结果和局限写入 [CHANGELOG.md](CHANGELOG.md)。详情见[迭代与维护](docs/process.md)。
