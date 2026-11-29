# Terracotta 第三方来源

Cuprum 的 EasyTier 联机代码参考并移植了部分 [burningtnt/Terracotta](https://github.com/burningtnt/Terracotta) 源码，参考提交为 `694980b02c9ef3c4511f830e6554e3f12b42aef1`，许可为 AGPL-3.0-or-later。

| Cuprum 文件 | 上游来源与改动 |
| --- | --- |
| `easytier/ports.rs` | 来自 `src/ports.rs`，沿用端口枚举和分配规则。 |
| `easytier/argument.rs` | 参考 `src/easytier/argument.rs` 和 `executable_impl.rs`，将参数拼装独立用于测试与进程调用。 |
| `easytier/process.rs` | 取自 `executable_impl.rs` 的进程部分，适配本地内核路径、Cuprum 日志和进程清理。 |
| `easytier/status.rs` | 参考 `src/easytier/mod.rs` 的对端模型与 JSON 解析，适配独立状态查询。 |

更多改动细节见[归档台账](../archive/third-party/terracotta.md)。本文件随 Windows 包保留第三方来源说明。
