# Cuprum 功能索引

Cuprum 是 Casualties Unknown 的桌面模组管理器与 Steam 启动器。修改某个功能时，只需从下表进入对应条目。字母和编号沿用原功能清单，具体行为与验收以链接里的条目为准。

| 功能域 | 编号 | 当前范围 |
| --- | --- | --- |
| [应用壳、外观与设置](features/app.md) | A、O、P | 桌面导航、任务中心、主题、整数缩放、设置向导。 |
| [游戏目录、模组浏览与安装](features/mods.md) | B、E、F、G、X、Y、Z | 游戏目录识别、模组扫描及启停、依赖检查、BepInEx、模组浏览、CUR v3（官方仓库、第三方只读源、本地配方与多目标域部署）、已安装与批量事务队列、模组档案。支持[正式版第三方游戏翻译](features/mods.md#游戏翻译)、[.cupkg 整合包](core/profiles/cupkg.md)与 GitHub Secret Gist 云备份。档案 v2 支持增量启停、Store 只读硬链接、切档运行目录复用、运行数据继承与历史副本清理。Linux 和 Windows 支持联合安装与更新、切档及回滚；支持受限的显式跨源迁移。 |
| [Nexus、公告、启动与诊断](features/services.md) | C、L、M、N、Q | 只读社区目录与普通浏览器 Nexus 下载跳转（`?tab=files`）、GitHub OAuth Device Flow 与私密 Gist 档案云备份、主页概览、Steam 启动、按任务隔离日志与诊断。 |
| [联机与 Bridge](features/multiplayer.md) | R、W | C1、EasyTier 和游戏桥已接线。完整双机、实装插件和 QuickTest 待验收。 |
| [打包](features/packaging.md) | S | Linux、Windows、macOS 打包入口和发行验证目标。 |
| [待接入与已移除功能](features/planned.md) | D、H、I、J、K、T、U、V | 收件箱导入、受保护资源、备份界面、皮肤预览，以及已移除的 CUH1 分享码与旧 GitHub 清单等功能。 |
| [应用数据布局](features/data-layout.md) | — | Store、档案、账本、续装记录、缓存和日志的现行路径。 |

## 接手入口

- [路线图](ROADMAP.md) 维护现状、优先级和待审提案。
- 模块约束和失败行为见 [core](core/hub/overview.md)、[app](app/overview.md) 与 [Bridge 协议](bridge/protocol.md)。
- [验证指南](TEST-PLAN.md) 给出各层命令、前置条件和实机工单。
- 旧清单的选型笔记与里程碑保留在[归档](archive/FEATURES.md)。

## 产品约束

- Nexus Mods 只使用文档化的授权 API 与普通浏览器链接。禁止绕过访问控制、抓网页、伪造或复用抓包链接、冒充其他应用或重托管模组。
- 本机凭据（如可选的 GitHub OAuth 令牌）仅通过 `secret_store` 加密保存并只发往对应服务的文档化授权端点。远端内容视为不可信，按用途核对链接和路径。应用不采集遥测。
- 用户数据位于应用数据根或用户配置的目录。删除、覆盖和还原用户文件或既有部署前，明确确认并写清范围。
