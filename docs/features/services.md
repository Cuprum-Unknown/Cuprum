# Nexus、公告、启动与诊断

状态与其他领域见[功能索引](../FEATURES.md)。

### C. 模组浏览中的 Nexus 目录

- **C1 (P0)** 数据源：社区元数据 `nexusmods.json`（GitHub raw），整个列表一次取回，本地分页 50 条/页；页面底部 “Page X of Y · N mods”。
- **C2 (P0)** 缓存策略：成功列表缓存 6 小时（成人标记会变，所以不能久）；请求带 `If-None-Match`/`If-Modified-Since`，304 复用缓存；网络失败退回离线缓存；两者皆无时显示错误态但不阻塞本地模组管理。
- **C3 (P0)** 搜索：匹配 名称 / 作者 / 描述（描述先做 BBCode 去标记再匹配）。
- **C4 (P0)** 过滤下拉：All mods / Installed / Not installed / Updates available。
- **C5 (P0)** 排序下拉：Most downloaded / Most endorsed / Name A-Z / Author A-Z。
- **C6 (P0)** 成人内容筛选默认关闭，关闭时隐藏标记为 `ContainsAdultContent` 的模组。筛选按钮与卡片标记在简体中文下使用 `R18`，英文和日文下使用 `NSFW`。提供悬停提示。
- **C7 (P0)** 双视图：tiles（封面 + 底部名称/作者/下载数）与 list（小缩略图 + 名称 + 作者 + 单行摘要 + 下载数 + 认可数）；切换按钮为分段控件，选择跨启动记忆。
- **C8 (P0)** 详情：网格和列表共用详情，宽窗左侧临时使用紧凑列表，窄窗单独显示详情。返回按钮或 Esc 恢复原视图和当前项焦点。
- **C9 (P0)** 右键菜单：模组动作（Download/Open Download/Update/…）、显示/隐藏详情、View mod page on Nexus、Copy Nexus link。
- **C10 (P0)** 状态徽标：Installed / Update available / Disabled，用文字色区分（accent / warn / danger）+ 卡片左缘 2px 同色竖条，不铺底色。
- **C11 (P0)** 封面图：Thunderstore 和 Nexus 共用 `IconCache`（按 URL 的 SHA-256 截断命名）。启动时后台预读本地首页封面，不额外联网。进入页面先显示内存和磁盘命中，再按需补齐缺图。并发上限 4，每轮对同一 URL 最多尝试一次，重新进入可重试。仅请求允许的 HTTPS 封面，失败时保留占位。
- **C12 (P1)** 描述渲染：去 BBCode（`[url=]…[/url]` 留文字、`[br]`/`<br>` 归一为换行、其余标签剥除、HTML 实体解码、3 行以上空行压成 1 行）；仅在作者留空行处出现段间距（单倍行距）。
- **C13 (P1)** 动作语义：无 Premium key → “Open Download” 打开 Nexus Files 页（`?tab=files`）；有 key → “Download” 走直连；本地副本过期 → “Open Update”；本地已禁用 → “Re-enable in Local Mods”；模组被来源表指到 GitHub／自定义页时，按 U 的规则换成 “Open release” / “Open source page”（见 U1）。
- **C14 (P1)** 外链按钮（↗）：打开普通模组页；复制链接进剪贴板。
- **C15 (P1)** 依赖行：来自依赖目录，“Requires: …”，无数据时 “No known dependencies”。
- **C16 (P1)** 无游戏目录态：整页替换为空态卡片（No game folder set + 三个按钮）。
- **C17 (P2)** 统计展示：下载数、唯一下载数、认可数（含 hover tooltip 全量数字），紧凑格式。
- **C18 (P2)** 描述为空的兜底文案：“No description was supplied by the mod author.”。
- **C19 (P1)** 刷新按钮：强制重取目录（忽略缓存），期间置 loading 态。

Nexus 保留像素网格与紧凑列表，在「排序与视图」菜单切换。宽窗在结果旁打开详情，窄窗切换到详情。名称、版本、安装状态和下载操作在正文上方，宽窗封面随正文独立滚动，窄窗将封面作为标题卡右侧背景，文字下方保持主题实底，封面缺失、加载失败或标题卡过窄时使用纯色背景。描述支持有限的 BBCode/HTML 格式。独占一行的裸链接收进可展开、可复制的链接区，装饰徽标链接省略，正文资源保持只读。封面只请求 Nexus 静态 CDN 的 HTTPS 模组资源。现有官方 API 下载与浏览器下载页两条路径保留。

> 上游还有一个 Nexus GraphQL “popular mods” 客户端（`NexusService`，POST `api.nexusmods.com/v2/graphql`，取前 50），当前 Nexus 页签走社区目录。重写建议：只在需要官方数据时保留，默认不实现。

### L. Hub Home（公告与发布信息）

当前实现：顶部集中显示游戏状态、启动或设置入口及多人游戏入口。游戏目录、已安装、模组浏览和 BepInEx 为可拖拽的概览卡，窄窗切为单列。松手时按卡片中心选择最近槽位，受影响卡片吸附到新位置后保存 `homeOrder`。公告从现有缓存读取，有内容时呈现。L1–L10 记录完整目标。

- **L1 (P1)** 顶部公告卡：发布者公告正文 + 发布时间；Check now（30s 冷却，按钮显示 `Check now (23s)` 倒计时）。
- **L2 (P1)** Previous announcements：本机保存、可回看最近 3 条（即使订阅源已不再列出）。
- **L3 (P1)** What changed in this build：从内嵌发布说明读 “What changed” 列表（`-` → `•`）；无文件时 “What changed notes are not available for this build.”。
- **L4 (P1)** Release information（可展开）：“Release information” 段，回落 “Testing note”；都无则 “No additional release information is available.”。
- **L5 (P1)** Links：Release history / Nexus page / Discord（配置里没有则禁用并 tooltip）/ Credits。
- **L6 (P1)** 配置频道：预发布构建读 `v1/prerelease/hub.json`，正式构建读 `v1/hub.json`；30 分钟刷新间隔，聚焦时推迟；聚焦即读缓存不发请求。
- **L7 (P1)** 只接受 https 链接，非 https 直接丢弃并隐藏对应按钮；公告必须有 Id + Message。
- **L8 (P2)** 在线/离线指示：绿/红状态点或文案“Announcements up to date.” / “Could not reach the Hub configuration.”。
- **L9 (P2)** 版本行：“Installed version: x.y.z”。
- **L10 (P2)** Credits：方形贡献者卡片（姓名、角色、描述、照片位；缺照片用同尺寸 “Pending Picture” 占位）。

### M. Nexus 凭据与直连下载

- **M1 (P1)** 保存/清除个人 API key：输入框密码态，Save / Clear；空值即清除。
- **M2 (P1)** 落盘加密：信封 `CHK1` + 12B nonce + 16B tag + AES-256-GCM 密文；目录 0700、文件 0600；Windows 用 DPAPI(CurrentUser) 包裹密钥，其它平台裸存 0600；解密失败提示重新输入（不崩）。
- **M3 (P1)** 兼容旧格式（裸 DPAPI blob），读取时重写为新格式。
- **M4 (P1)** 直连下载：`GET /v1/games/scavprototype/mods/{id}/files.json` → 选 `category_id` 1（MAIN）或 2（UPDATE）里 `uploaded_timestamp` 最新者 → `…/files/{fileId}/download_link.json` → 取 `URI` 下载到下载目录；文件名做非法字符净化；超时 5 分钟。
- **M5 (P1)** 错误文案：无 key / 403 / 非 Premium 分别给可操作提示，并且**永不**伪装成能下载。
- **M6 (P2)** 进度反馈：下载中状态、完成后提示“已放入下载目录，收件箱会询问是否安装”。

### N. Steam 启动

- **N1 (P0)** 必须经 `steam://rungameid/{appId}`（Proton 下直接跑 exe 会跳过兼容层，BepInEx 不加载）；先由游戏根反查 app id（比对各库已装游戏，或从路径向上找 `steamapps` 读 manifest 匹配 installdir）。
- **N2 (P0)** 回退链：系统 handler 打开 URL 失败 → `steam -applaunch {appId}`（Windows 用注册表 Steam 根下 steam.exe）→ 报错 “Could not reach Steam…”（含 app id）。
- **N3 (P1)** 找不到 manifest 时文案：“…cannot be launched through Steam. Start it from your Steam library instead.”。
- **N4 (P1)** Steam 库发现：Windows 注册表 3 处 + Program Files 兜底；Linux 6 处（含 Flatpak）并解符号链接去重；读 `steamapps/libraryfolders.vdf` 与 `config/libraryfolders.vdf`（现代 + 旧式两种布局）。
- **N5 (P1)** VDF 解析器：真 tokenizer（引号字符串、C 风格转义、`//` 注释、对象嵌套、无值键、深度上限 32）。
- **N6 (P1)** 状态栏反馈：“Asked Steam to launch Casualties Unknown.” / “Could not launch: …”。

### Q. 日志 / 诊断 / 崩溃报告

已接入的操作报告覆盖 EasyTier 下载、档案设置和 Thunderstore 安装。报告用事件编号关联任务卡与本地日志。设置页可打开日志文件夹，优先使用 NSH 桌面 runner 暴露的滚动日志，未提供时打开 Cuprum 会话日志目录。记录 HTTP 状态、I/O 错误类别等可安全输出的字段。房间码、带签名 URL、原始路径和异常文本不纳入可分享的报告摘要。主内容区使用 NSH 错误边界，在组件 panic 时提供刷新视图的入口。

以下条目描述此前的功能目标，完整调试页、自动崩溃报告和命令行诊断仍待接线。

- **Q1 (P0)** 每会话一个 `Logs/Log yyyy-MM-dd_HH-mm-ss.log`；三级 INFO / ACTIVITY（`[Area] msg`）/ ERROR（含完整异常）；内存里保留最新 500 条供页面显示（新→旧）。
- **Q2 (P0)** 保留策略：会话日志、诊断日志、崩溃报告各留最近 5 个，超出删除最旧。
- **Q3 (P0)** Debug 页：实时活动列表（等宽字体）、Auto-scroll、Refresh、Clear view、Copy log、Open current log、Open BepInEx crash log（`LogOutput.log`，找不到再试 `LogOut.log`）、Create crash report、Open logs folder。
- **Q4 (P0)** 崩溃报告内容：Hub 版本、OS、运行时版本、配置与活动模组快照、本会话日志、未处理异常全文。
- **Q5 (P1)** 诊断日志内容：最近 10 分钟活动 + 环境 + 游戏/插件快照。
- **Q6 (P1)** CLI `--diagnostics`（无窗口）：打印版本/OS/用户名（root 标注）、数据目录（非绝对路径要报错）、日志目录、应用目录；检查三个内嵌资源存在与否；Steam 段列出库、app id、真实大小写、DLL 数量与非小写扩展名计数；输出 RESULT 行并以退出码表示成败。
- **Q7 (P1)** CLI `--selftest`（无显示器）：构建全部页面、设置向导与对话框各一次，报告 OK/FAILED；有皮肤时额外合成一次正面与镜像预览并校验件数（可落 PNG）。等价于 CI 冒烟。
