# bridge（游戏内联动）

宿主侧的桥：监听固定回环端口、维护与单个游戏进程的连接、执行命令白名单。不负责游戏内的事，也不替 mod 干活。宿主不在 app 启动时起，由 app 按游戏进程状态启停。

## 实现状态（2026-11-20，实验性，不发布）

Rust 宿主已落地：`proto.rs`（帧编解码，协议版本 `1.1`）、`command.rs`（16 条命令表与权限）、`logs.rs`（`BridgeLogBuffer` 5000 条环形缓冲、不可信日志解析与 `seq` 去重保序）、`session.rs`（连接读写、心跳、请求等待、`logs.batch` 直写日志缓冲）、`handshake.rs`（hello 校验、`caps` 协商与 `CAP_LOGS_V1 = "logs.v1"`、共享 token）、`server.rs`（回环端口监听、`start_at` 可注入端口、单会话、最近握手失败、事件、审计、共享日志缓冲）、`mp.rs`（`mp.state` 回包解析，含主机监听端口 `port`），以及 `hub/bridge_host.rs` 上的生命周期、状态快照、联机控制开关、游戏房间端口查询与 BepInEx 实时日志回填/查询接口。

app 已接线（W2/W3）：`Ui::watch_bridge` 每 2 秒通过 `Hub::poll_bridge` 取一次快照。检测到游戏进程才启动桥、退出后停止。轮询在 Hub 锁外向采样时的连接请求 `mp.state`，回包只归入仍属同一连接的快照。状态栏显示未运行 / 未连接 / 已连接（pid）与最近一次握手失败；Local Mods 按 hello 的 guid 快照标“运行中已加载”；Multiplayer 页顶部卡片显示 `mp.state`。W4 接线：桥卡片可开关 `mp.host` / `mp.join` 授权；房间卡显示游戏内房间状态与地址，手动命令走两段式确认；`app_state::multiplayer_bridge` 负责自动状态机（房主一次、客人 3 次退避、`denied` / `invalid_params` 即停）。

客机用 `connected` 区别正在连接与已入房。成功启动连接后等游戏返回状态，游戏仍在连接时不会重复发加入命令。玩家手动加入或重试后，本次隧道由玩家接管加入操作。房主离开或更换地址后，如游戏仍保留旧会话，先在游戏内退出再重试。

游戏侧同时有可编译的 MVP：`CuprumBridge.Core`（协议常量、消息、帧、固定端点与共享 token、TCP 客户端）与 `CuprumBridge.Plugin`（探针、握手、心跳、`mp.*` 反射）。宿主按 C# MVP 的实际报文对齐：hello 是普通 `req`，失败用 `res.ok=false` 回 `bad_token` / `proto_mismatch` / `duplicate_pid` / `busy`，`cmd.invoke` 的 `nonce` 与 `id` 都按字符串收发。`dotnet build -c Release` 通过且无警告，尚未真机加载。

联机状态经 CUCoreLib 的 `MultiplayerApi` 读，不直连 Casualties: Together。插件对 CUCoreLib 是运行时软依赖：全反射调用 `MultiplayerApi` / `MultiplayerBridge`，缺库时 `mp.*` 回 `unavailable`，插件本身照常加载。注意 CUCoreLib 文档里的 "bridge" 指它自己的 KrokMP 集成，与本模块同名不同物。

## 模块

| 文件 | 职责 |
|---|---|
| `bridge/proto.rs` | 长度前缀帧、JSON `Message`、`ErrorBody`、`MAX_FRAME`、协议版本 `1.1` |
| `bridge/command.rs` | 16 条命令表（含 `logs.tail`）、`Policy`、`Permission`、按 guid 解析权限、hello 快照 |
| `bridge/logs.rs` | `BridgeLogLevel` / `BridgeLogEntry` / `BridgeLogSnapshot` / `BridgeLogBuffer`（容量 5000，按 `seq` 去重保序）、`logs.batch` 与 `logs.tail` 不可信输入解析与截断 |
| `bridge/session.rs` | 帧读取、`cmd.invoke` 发送与超时、pending 表、心跳、`logs.batch` 直写 `log_buffer` 与上行事件过滤 |
| `bridge/handshake.rs` | 首帧 hello、共享 token 常量、proto / `caps`（`CAP_LOGS_V1`）/ mods 校验、hello.ok（返回 `caps: ["logs.v1"]`）/ 拒绝 |
| `bridge/mp.rs` | `mp.state` 回包的 `MpState` 解析；`port` 宽容解析、`room_port()` 只在主机运行时给值 |
| `bridge/server.rs` | 监听回环端口（生产固定 `41297`，测试可用 `start_at` 注入）、单会话、最近握手失败、事件、审计、与 Hub 共享 `Arc<Mutex<BridgeLogBuffer>>` |
| `bridge/install.rs` | 固定目标 `Plugins/CuprumBridge`、`PLUGIN_FILE` / `CORE_FILE`、payload 校验 |
| `hub/bridge_host.rs` | 启停状态机、`poll_bridge`（含锁外 `logs.tail` 首次回填）、`invoke_bridge`、`take_events`、日志快照/清空接口、桥安装状态读取 |

## 职责

- 生产入口 `BridgeServer::start` 固定监听 `127.0.0.1:41297`；`start_at(port)` 只给测试注入端口（传 0 由系统分配，`endpoint` 取 `listener.local_addr()` 的实际端口），生产调用方与默认端口不受影响。token 是编译进两端的共享常量，不再生成、不落盘。
- 握手、心跳、帧编解码、命令表与权限判定。
- 由 app 的轮询按游戏进程状态启停。端口被占用时只报状态。
- 把游戏侧上行事件翻成 `HubEvent::Bridge`，其余一概经 `Hub`。
- 把宿主侧的 `cmd.invoke` 编码、发送、超时、审计；`mp.state` 走静默调用，不刷日志。

## 边界

- 不做 UI：状态只进快照与事件；app 轮询快照写 signal，渲染路径不取 Hub 锁。
- 不碰凭据：`secret_store` 的内容不进桥。
- 不做文件读写通道：命令 handler 在游戏侧，宿主不替它读写磁盘。
- 不做 prefix 推导：没有 ProgramData 参数，也不遍历文件系统；端口固定，找不到宿主就是连不上。
- 只做协议、白名单与权限判定；命令语义全在游戏侧。
- `mp.state` 的 `port` 语义双关：主机是监听端口，客人是目标端口。宿主只把主机的值当“游戏房间端口”，客人侧 `MpState::room_port()` 恒为 `None`；旧插件没有该字段时同样按 `None` 处理，不报错。解析宽容：非整数、越界（> 65535）、负数、字符串或 0 都当 `None`，避免把 OS 分配的临时端口当房间端口。

## 命令表

| policy | 命令 |
|---|---|
| read（默认允许） | `mp.state`、`save.list`、`save.current`、`skin.current`、`skin.list`、`logs.tail` |
| control（默认拒绝） | `mp.host`、`mp.join`、`mp.leave`、`skin.apply`、`skin.reload` |
| mutate（默认拒绝） | `mp.kick`、`save.save`、`save.load`、`save.backup`、`save.restore` |

命令表共 16 条，只增不删；宿主对未注册命令回 `unknown_command`，无权限回 `denied`，都发生在发出 `cmd.invoke` 之前。

## 实时日志缓冲（`"logs.v1"`）

- 握手时 `HelloParams.caps`（上限 64 项、每项 ≤ 128 字符）存入 `BridgeSessionInfo.caps`，通过 `supports_logs()` 判定是否支持 `CAP_LOGS_V1`（`"logs.v1"`）；宿主在 `hello.ok` 中声明 `caps: ["logs.v1"]`。
- `Hub` 与 `BridgeServer` 共享同一份 `Arc<Mutex<BridgeLogBuffer>>`（固定容量 `5000` 条）。游戏退出且 `BridgeServer` 停止后，缓冲内容仍保留在 `Hub` 中供开发者排查崩溃前日志，直到不同 PID 的新游戏会话连接（同 PID 重连保留已有日志）或用户主动清空。
- `session::read_loop` 收到 `evt: logs.batch` 时直接解析（单批 ≤ 64 条、`source` ≤ 128 字符、`message` ≤ 4096 字符、未知级别归一为 `Info`）并写入 `log_buffer`，不堆积 `events` mpsc 队列。
- `Hub::poll_bridge` 检测到已连接且 `supports_logs()` 的新会话后，在 Hub 锁外执行一次 `logs.tail { after_seq, limit: 2000 }` 回填早挂载与前置启动日志，并按 `seq` 去重保序合并进 `BridgeLogBuffer`。

## 权限

- 持久化在 `Settings.json` 的 `bridge.permissions`：mod guid → 命令 id → `granted` / `denied` / `ask`。
- 只考虑本次 hello 声明的 mod guid；同名命令在多个 guid 下解析时 `denied` 优先，其次 `ask`，再次 `granted`。
- 没有任何条目时按 policy 默认：read 允许，control / mutate 拒绝。
- `ask` 在 MVP 里等同拒绝（还没有确认 UI），但 hello.ok 的 `perms` 仍如实报 `ask`。
- 运行中改权限经 `BridgeServer::set_permissions` 立即生效：`ServerShared.permissions` 是 `RwLock`，每条命令发出前现取现判；hello.ok 的 `perms` 只在握手时取一次，之后不重发。
- 授权变更不在握手里做；协议要求的 `perms.changed` 尚未实现。

## Hub 接口与状态

- `start_bridge() -> Result<BridgeStatus, HubError>`：无参数，重复调用返回现有状态；端口被占为 `BridgeError::PortInUse`。
- `stop_bridge()`：清会话、停监听；`bridge_status()` 返回 `running`、`endpoint`、`session`、`last_error`。
- `game_room_port() -> Option<u16>`：游戏进程在跑、桥在监听且有会话时，取一次 `mp.state` 的 `port` 并只认 `server == true && running`；客人侧、未开房、旧插件（无 `port`）或无会话一律 `None`。只读，不启停桥、不写设置；一次 `mp.state` 往返，上限 2 秒，供后台轮询调用。
- `bridge_control_enabled() -> bool`：`bridge.permissions` 里 `dev.cuprum.bridge` 的 `mp.host` 与 `mp.join` 都为 `granted` 才算打开；只认这两条，其它 guid 与命令不参与判断。
- `set_bridge_control(bool) -> Result<(), HubError>`：只改上述两条并写回 `Settings.json`；桥在运行时立刻 `BridgeServer::set_permissions`，已连会话的下一条命令即按新权限判定；写一条 `Bridge` 活动日志；状态未变时为空操作。
- `invoke_bridge(command, params) -> Result<Value, HubError>`：2 秒超时，不重试；未连接为 `NotConnected`。
- `game_host(address) / game_join(address) -> Result<Value, HubError>`：包一层 `mp.host` / `mp.join`，参数是 app 拼好的 `address`，复用同一超时与权限判定。
- `take_events() -> Vec<HubEvent>`：std mpsc 排空；事件为 `SessionStarted`、`SessionEnded { pid, reason }`、`ClientEvent { pid, method, params }`（仅 `game.state` / `mods.loaded` / `mods.changed`；`logs.batch` 直写日志缓冲，不进此队列）。
- `bridge_logs_revision() -> u64`：返回 `BridgeLogBuffer` 当前单调递增版本号，供 UI 轻量轮询判断是否有新日志。
- `bridge_logs_snapshot() -> BridgeLogSnapshot`：返回当前缓冲快照（`pid`、`revision`、`entries`、`dropped`、`early_hook`、`pre_hook_seeded`）。
- `clear_bridge_logs()`：清空 `BridgeLogBuffer` 并推进 `revision`。

## 安装链路

桥通过 [CUR](../cur/overview.md) 安装，发布到档案 v2 的 `<Plugins>/CuprumBridge`。保留旧来源身份用于显式迁移和冲突检查。

- `bridge_install_status() -> Result<BridgeInstallStatus, HubError>`：由 `plugins_dir()` 算出目标目录；只有 `CuprumBridge.Plugin.dll` 与 `CuprumBridge.Core.dll` 同时存在且处于同一启用/禁用状态才算已安装（文件名大小写须精确），版本取 Plugin；不写盘，不要求游戏关闭。
- 安装和更新走 CUR 确认与部署流程，校验插件 GUID、双 DLL 载荷和宿主协议。

## 线程

- 监听线程：监听 socket 用非阻塞 `accept`（20ms 轮询）；接受连接后显式恢复阻塞模式，再在自身线程完成握手。握手最长 2 秒，期间不接新连接。显式恢复用于统一 Windows 与 Unix 的 accepted socket 继承行为。
- 每个会话一个读线程 + 一个心跳线程；写统一走会话写锁。
- 心跳每 10 秒发 `ping`，连续 3 次未回关闭会话；双方都可发 ping。
- `mp.state` 由 app 的后台轮询经 `invoke_silent` 发起（间隔至少 2 秒，只在会话存在时），连接线程不读写设置；权限按 `RwLock` 当前内容现取现判，运行中授权立即生效。
- 单会话：第二个连接在握手阶段被拒（同 pid 为 `duplicate_pid`，异 pid 为 `busy`）。

## 失败模式

| 现象 | 处理 |
|---|---|
| 游戏没运行 | 桥不启动，状态栏显示“游戏未运行” |
| 没装插件 / 客户端不连 | 桥在跑但没有会话，状态栏显示“未连接” |
| 端口被占用 | `PortInUse`，不 panic；状态栏显示端口被占用，app 其余功能不受影响 |
| token 不符 | 回 `bad_token` 后断开，记一行日志，状态里留最近失败 |
| 协议 major 不符 | 回 `proto_mismatch`，附双方 major；状态栏显示版本不符，成功握手后清空 |
| 两个游戏进程 | 后来的连接回 `duplicate_pid` / `busy` |
| 半截帧 / 超大帧 | 读错误或超限即断开会话并记日志，监听线程继续 |
| 心跳丢失 | 连续 3 次未回，关闭会话并记原因 |
| 游戏崩溃 | 读到 EOF，发 `SessionEnded`；游戏进程消失后 app 停止桥 |
| 请求超时 | `BridgeError::Timeout`，不重试 |
| 宿主崩溃 / 重启 | 客户端看到 EOF 后自行退避重连；握手回 `busy` / `duplicate_pid` 时延时重试，token / 协议不符则停止本次运行 |
| 两个宿主实例 | 第二个绑定失败为 `PortInUse`，不降级为只读 |

## 持久化

- 无发现文件、无锁文件；端口本身保证只有一个宿主。
- 权限在 `Settings.json` 的 `bridge.permissions`（appdata）。
- 审计进会话日志，不单独建文件；token 是源码常量，不进日志。

## 测试

`crates/core/tests/bridge_server.rs`：真实回环 TCP 假客户端，不需要游戏或 Wine；每个 fixture 用 `start_at(0)` 绑临时回环端口并从 `status().endpoint` 解析实际端口，测试可并行、不占用生产端口 41297，覆盖

- 正常握手、命令表与 hello.ok 字段、`cmd.invoke` 往返（nonce 为字符串）；
- 坏 token、proto.major 不符、第二连接 `duplicate_pid` / `busy`、第二宿主 `PortInUse`；
- 握手失败进 `last_error`、成功后清空；
- 半截帧、超大帧、超时、心跳丢失、断线重连；
- 未知命令、默认权限拒绝、显式授权允许；运行中改权限对已连会话当场生效；
- `"logs.v1"` 能力握手、`logs.tail` 拉取早挂载历史、`evt: logs.batch` 实时推送与 `seq` 去重保序，以及旧版 `1.0` 客户端无 `"logs.v1"` 时的兼容握手。

集成用例通过 `cargo test -p cuprum-core --test bridge_server` 运行，需要测试进程能绑定本机回环端口。

## 未做

- `perms.changed`、游戏侧上行 evt（C# 尚未发）、多会话并行、重试/取消。
- 权限确认对话框与 W8 的设置界面。
- C# 插件真机加载与命令语义验证；AF_UNIX 传输未采用，保持 TCP 回环。


游戏侧源码及发布独立维护于 [CuprumBridge](https://github.com/Cuprum-Unknown/CuprumBridge)。宿主继续维护协议契约，安装时读取 DLL 元数据检查协议；桌面构建不再依赖 C# 项目。旧手动安装 API 已移除。
