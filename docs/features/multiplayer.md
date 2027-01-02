# 联机与 Bridge

状态与其他领域见[功能索引](../FEATURES.md)。

### R. Multiplayer（虚拟局域网，P1）


- **R1 (P1)** 联机页只做虚拟局域网；Steam 联机仍走游戏内方式，不提供模式切换；切页不丢已填房间码。
- **R2 (P0)** 状态卡：Idle / WaitingPeer / Connected（虚拟 IP · 端口）/ Failed。EasyTier 未就绪时，联机页显示前往联机设置的入口。Windows 上单独提示 TUN 权限。Starting / Stopping 由按钮显示进行中状态。
- **R3 (P0)** 在「设置 → 多人游戏」下载 EasyTier 2.6.4（约 33 MB，SHA-256 校验），或保存已有的安装目录。设置显示就绪状态及下载结果，任务中心显示进度。下载失败可以重试。EasyTier 就绪后，联机页显示开房和加入表单。
- **R4 (P0)** 开房：生成 C1 房间码，大号字显示、可复制；端口默认 7790 可改；离开前二次确认。
- 新版通过唯一的 EasyTier 房主通告自动发现端口；客人可手填端口限定候选。客人发现房主且回环 TCP 和 UDP 都已监听后，才可使用该入口连游戏。房主端口变化后更新转发，游戏内手动恢复。
- **R5 (P0)** 加入：粘贴房间码（大小写、`-`、空格不敏感，前缀可省，room.rs 20 个单测覆盖）；发现轮询 1.5 s，约 60 s 仍无房主时提示「还没找到房主」；「手动填 IP:端口」退路未做（P2）。
- **R6 (P0)** 已连接：状态机切换为单屏联机遥测面板，显示虚拟 IP、角色、邀请码与复制入口、游戏直连地址及对端表（主机名 / 虚拟 IP / 通道类型 `P2P`/`RELAY` / 延迟 `ms` / 本机标记）；权限正常时顶部以紧凑 `TUN: OK` 标签收起，权限缺失时顶部展示信号橙警示条（遵循 R10 不自提权）；拿到地址不自动替玩家进游戏。
- **R7 (P0)** 错误文案：房间码错、权限不足、下载/网络、核心目录无效、启动失败、找不到房主、其它；不出现「内核」「RPC」「网络密钥」。`PortInUse` 与 `TunUnavailable` 未细分（P2）。
- **R8 (P0)** `multiplayer.json`（0600，原子写）只存 `lastRoom{role,code}`、`corePath`、`relayOverride`；密钥只从房间码在内存派生，不落盘、不进日志。
- **R9 (P0)** 同一时刻只允许一个隧道；重复开房或加入先停旧进程再起新的。隧道终态失败时回收当前房间。房主换端口在新实例就绪后确认，初始化失败时尝试恢复旧端口。
- **R10 (P0)** 提权：不自提权。Windows 用 `platform::elevated()`（`Shell32!IsUserAnAdmin`）判断当前进程，不足时状态卡常显提示「以管理员身份重新打开 Cuprum」，点击开房/加入直接报权限错；Linux/macOS 不做进程级预检查，由 EasyTier core 文件能力（如 `cap_net_admin+ep`）在 exec 时取得 TUN 权限。不弹 UAC、不循环重试。
- **R11 (P1)** 桥（W1–W6 条件触发）：`mp.state` 扩展 `transport` / `virtual_ip` / `lan_port` / `room_code`，`mp.join` 接受这些字段；联机 mod 作者确认前保留复制粘贴兜底。桥宿主与 C# 插件 MVP 已落地，Multiplayer 页尚未消费桥事件。
- **R12 (P1)** 单测：房间码往返/校验/多命中、CLI JSON、参数生成、release 解压，以及替身进程下的查询超时、失败清理、换端口回滚与转发就绪。Linux 本机已用两个 EasyTier 2.6.4 无 TUN 实例验证 UDP 转发和换端口。完整应用双实例、双机同/异 NAT、真实内核退出清理仍待实测。

### W. 游戏内联动（Bridge）

宿主 cuprum 与游戏进程（BepInEx 插件）之间的桥。协议契约见 `docs/bridge/protocol.md`，模块说明见 `docs/core/bridge/overview.md`。

- **W1 (P0)** 固定端点与握手：宿主只在游戏运行时监听 `127.0.0.1:41297`；插件直连该端口，token 或协议 major 不符即拒。不再写/读 `bridge.json`，token 是两端共享的固定常量（只防误连，不是安全边界）；端口被占用时在状态栏报错，不 panic。
- **W2 (P0)** 连接状态：状态栏显示“游戏未运行 / 游戏运行但桥未连接 / 已连接（pid）”，最近一次握手失败（坏 token、版本不符、忙）与端口占用也显示出来；Local Mods 每行按 hello 的 guid 快照标“运行中已加载”。桥的任何失败都不影响游戏启动，也不阻塞主线程。
- **W3 (P0)** 联机只读：Multiplayer 页顶部只读卡片显示 `mp.state` 的 available / running / client / server / host 与 KrokMpVersion；房间与玩家列表仍未接（CUCoreLib 没有公开 API），页面其余部分仍是 EasyTier。
- **W4 (P0)** 联机控制：`mp.host` / `mp.join` / `mp.leave` 走 `control` 档，默认关闭，由 Multiplayer 桥卡片的「游戏内控制」开关开启（只授权 `dev.cuprum.bridge` 的 `mp.host` / `mp.join`）；房主在桥会话就绪时自动开房一次，客人在隧道连上后自动加入、最多 3 次退避（0/3/8 秒），两边都保留手动按钮与重试；`denied` / `invalid_params` 立即停。`mp.kick` 走 `mutate`，逐次确认。游戏房间端口自动检测：桥经 `mp.state` 上报游戏实际监听端口，应用按「上报 > 手填 > 默认 7790」选端口并显示来源（自动检测 / 手动 / 默认）；游戏在房时手填只提示不一致并可一键采纳，不静默换号；端口变化经 350ms×2 采样与 6 秒窗口确认后重建隧道，房主侧跟随，客人侧提示「房主已换房，请用房间码重进」。四类交接：进入房间、换房/重进、游戏退出、房主离开或换端口。
- **W5 (P0)** 存档只读：`save.list` / `save.current` 显示槽位与时间；存档备份归存档 mod 自己管，`backup` 模块不接管。
- **W6 (P0)** 存档危险操作：`save.save` / `save.load` / `save.restore` 一律 `mutate`，两段式确认写清“当前进度将丢失”与目标槽位。
- **W7 (P1)** 皮肤 mod：`skin.current` / `skin.list` 只读接入 Skins 页；`skin.apply` / `skin.reload` 走 `control`。
- **W8 (P1)** 权限管理：设置页的桥区块列出每条命令与三档权限，默认只读；任何授权变更写日志（旧值、新值、来源）。
- **W9 (P2)** 第三方接入：发布 `CuprumBridge.Core` 的接入说明与最小示例，协议文档作为跨语言契约。
- **W10 (P0)** 安装入口：联机组件卡片从 CUR 获取 Bridge 发布版本，打开普通事务预览，用户确认后下载并校验 SHA-256、插件 GUID、包版本和协议常量。Bridge 0.1.3 起要求 Cuprum 至少 0.1.0 和 1.x 协议，可从受旧宿主上限阻塞的 0.1.2 显式升级。Bridge 固定部署到 `Plugins/CuprumBridge`。已启用的旧 `cuprum:bridge` 来源仅在用户明确选择较新的 CUR Bridge 版本并确认替换预览时迁移；其他来源占用同一 Store ID 时拒绝覆盖。独立仓库 CuprumBridge 负责构建双 DLL ZIP，桌面发行不再附带。
- **W11 (P1)** 开发者模式 BepInEx 实时日志：协议次版本升至 `1.1`（向后兼容 `1.0`），通过 `hello`/`hello.ok` 协商 `"logs.v1"`。游戏侧 `CuprumBridge.Plugin` 保持双 DLL 布局并声明对 `net.cucorelib`、`CasualtiesMP` 的 `SoftDependency`，在静态构造器与 `Awake` 首行幂等挂载 `ILogListener` 并只读回填前置 `LogOutput.log`，经 `logs.tail`（`Policy::Read`）一次性回填早挂载缓冲、经 `evt: logs.batch` 后台实时推流。宿主 `BridgeLogBuffer` 最多保留 5000 条并按 `seq` 去重保序，游戏退出后保留日志直至新进程连接或手动清空。桌面端仅在开启「开发者模式」时于侧栏 `TOOLS` 分组显示「BepInEx 日志」页，支持连接与早挂载状态条、自动跟随（Follow）、清空、复制当前视图、导出 `.log`、六级日志筛选（`FATAL`/`ERROR`/`WARN`/`MSG`/`INFO`/`DEBUG` 计数）、来源筛选、关键字实时搜索与内联高亮（命中词、异常类名、托管堆栈帧、`:line` 行号），默认渲染最近 500 行并支持展开更早记录；未安装 Bridge 或连接旧版 `1.0` Bridge 时展示引导与更新入口。


边界：不做通用 RPC、不做任意文件读写、不做进程注入；命令表只增不删；Nexus key 与 GitHub token 永不进桥。
