# 正式版第三方游戏翻译

对应 [0.2.0](https://github.com/Cuprum-Unknown/Cuprum/milestone/1) 的 [#2](https://github.com/Cuprum-Unknown/Cuprum/issues/2)。范围仅限玩家制作、由游戏自己加载的完整译本。官方浏览、下载、更新由游戏负责。排除 Demo、CCL、编辑器、自动翻译、Bridge 和 macOS。

## 已验证的事实

2026-12-17 在本机只读检查 Windows 正式版，Steam AppID 4576490，Build 26666273。日志版本与 EN 均为 1.0.2。用 Mono.Cecil 查看 Assembly-CSharp.dll 的类型、调用点和 IL 分支，SHA-256 为 `48c7f2296fc4a659faae3b1822884ca5b7ff73d6767ef159e6a6c2bc0b2d38f1`。未运行第三方程序集。以下是静态证据，未做游戏内操作。

- SettingsMenu.SelectTab 调用 Locale.GetAllLanguages，只枚举 Application.dataPath/Lang 顶层的 `*.json`，逐个 ReadAllText 和 JsonConvert.DeserializeObject<Language>。菜单显示 name 加不含扩展名的文件名，用 description 做说明。无排序和同名去重。解析异常单列 Invalid，引用为 error。游戏进行中菜单按钮禁用。
- ChangeLanguage 把文件名主干写入 PlayerPrefs 的 locale，清空 currentLang 并重载当前场景。读文本时惰性加载，菜单扫描与当前对象是两次读取。未见文件监视。Proton 前缀 user.reg 可见 Software\\Orsoniks\\CasualtiesUnknown 下带散列后缀的 locale 键。Cuprum 不读写偏好。
- LoadLanguage 在偏好为空时对 Chinese、ChineseSimplified、ChineseTraditional 选 zh-CN，其他选 EN。直接读主干加 .json。缺文件或反序列化异常会创建空 Language 并触发 LANGWARNING，未见回退 EN。version 与 Application.version 字符串不等只触发过期提示，菜单也标出版本差异。
- GetString 对类型 0–3 依次查 main、buildings、moodles、other。缺键或未知类型回传键，命中的空白及 null 原样返回。缺字段由构造器初始化，显式 null 可能使后续访问失败。没有英文合并，增量字典不能作为完整译本。
- GetCharacter 直接按角色下标访问字典数组，缺省只构造一项，实际 EN 有三项。缺键时列表重载返回只含键的列表，带文本序号的重载缺键或序号越界返回空串。GetNote 按组随机抽三元组，空组可能越界。GetPdaNote 按下标取二元组。两者外层越界返回空元组。GetPauseQuote 对缺键或空列表使用硬编码提示。
- BatteryItem.GetBatteryInfo 与 Body.WearWearable 等调用点用 Replace 替换 `<>`、`<1>`、`<2>`。EN 另含 sprite、color、size、i 等富文本。按键比较占位符并保留数组顺序，标签差异不能一概判错。

## 证据限制与推断

[社区正式版 EN](https://github.com/Orsoniks/scavgame-locale/blob/main/release/EN.json) 文件对象 d14b9008 标记 1.1.0，含 forceUnifont。本机 1.0.2 的 Language 类型没有该字段，程序集内未定位到官方在线更新流程，仅见测试语言生成写入 TEST.json。新版字体行为、下载覆盖范围与刷新时机待新版程序集核验，不能从更新日志或 CCL 推导。跨平台扩展名匹配由运行时和文件系统决定。独立小写扩展名预计可降低碰撞风险，不能保证外部更新不会改写文件。

## 批准方案与失败边界

- Hub 通过正式版 AppID、游戏 EXE 和数据目录确认安装。列表只读，未登记文件全部保护，不按名称猜测归属。单独导入无需激活模组档案。每份译本新建独立的 `cu-<16 位十六进制>.json`，初始取内容摘要前缀，旧位置仍被另一受管版本使用时重新派生。更新沿用目标，卸载前提示先在游戏中切换语言。游戏内选择与安装状态分开。
- 读取上限 8 MiB。严格检查 UTF-8（允许 BOM）、重复键、容器和已知值类型、角色与笔记结构。保留原始字节和扩展字段。以同安装 EN 的 version 及全部文本结构（`main`、`buildings`、`moodles`、`other`、`character`、`notes`、`pdaNotes`、`pauseQuotes`）作兼容性参考，无法读取则标为未知。它不能证明 Unity 运行时版本，Steam BuildID 和 Unity 引擎版本也不可替代。EN 刻意留白的条目保留在分母中：缺键或越界缺失不计入覆盖，目标槽位存在（留白或填入文字均可）即计入覆盖；非空 EN 条目被清空时不计入覆盖。`notes` 与 `pdaNotes` 按条计数，检查元组全部字段并核对 `<>`、`<1>`、`<2>` 占位符差异。缺键、空白、版本或占位符差异仅警告。
- 复用 [cupkg](../profiles/cupkg.md) 的本地暂存与入库。内容摘要决定 Store 身份，固定本地载荷修订 1 与游戏版本分离。更新由用户选定旧译本，禁止按显示名替换。导出只允许内容匹配的受管副本。
- [部署协调器](../../../crates/core/src/hub/deployment_transaction.rs)复用共享锁、游戏关闭检查、确认计划重验和恢复入口。首次写入才登记安装 ID，不改变活动档案。应用数据 Localizations.json 按安装和目标名记录来源、摘要及可选的 CUR 归属元数据（`cur_source`、`cur_version`），Localization-pending.json 仅保存一次操作。Store 清理保护所有安装的引用，记录损坏或恢复未完成时停止清理。
- CUR 翻译包安装、升级或随 `.cupkg` 导入部署时，自动按 `cur_source`（或对旧账本按原文件名）定位已有受管槽位：内容一致时幂等补写来源元数据，内容更新时原地替换该槽位以保留游戏内菜单引用；在「游戏翻译」页对 CUR 托管译本点击「更新」将查询对应 CUR 仓库最新可用版本并进入标准 CUR 事务确认弹窗。
- 在 Lang 内按本次操作独占创建临时目录，准备独立副本，保留已验证旧件。写入恢复记录前中断可能留下未发布的暂存目录，后续操作不会接管或清除它。通过同卷临时硬链接只向空位发布，原子替换归属记录为提交点。文件系统须支持硬链接，Store 与游戏文件始终保持独立。提交前恢复旧件，提交后仅清理本次临时文件。遇到链接、范围变化、未知内容或状态矛盾保留现场并阻止写入。游戏外部启动不受应用锁约束。
- [混合包](../profiles/cupkg.md)中的 CUR 翻译条目随档案发布后自动原地安装/更新；手工附带的本地译本仍由用户逐份确认安装。跳过或失败不撤销档案。不向 Plugins、配置继承或依赖图注入语言文件。

## 验收

2026-12-17 Linux 只读运行 `scan_retail_installation`，本机两份 JSON 均可解析，EN 的四个文本字典共有 2411 键。用一次性应用数据目录读取真实安装，未改写游戏。复查时设置 `CUPRUM_RETAIL_DIR` 指向正式版游戏根，按[验证指南](../../TEST-PLAN.md)设置 PATH，运行 `cargo test --locked -p cuprum-core --lib scan_retail_installation -- --ignored --nocapture`。

临时安装覆盖同名并存、更新、删除、外部改写、失效预览、符号链接、锁竞争、断点恢复、Store 清理及混合包往返。Windows 与 Linux/Proton 实机另核对语言菜单、场景重载、当前语言被移除、游戏内更新和 Steam 校验后的变化。只记录结果和版本，不提交游戏文件、反编译产物或玩家数据。
