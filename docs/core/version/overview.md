# 版本比较

`HubVersion::parse` 处理应用版本，`parse_external` 还接受只有两段数字的外部 tag，补齐补丁版本。比较按数字段及预发布段执行，正式版高于同号预发布。保留旧版本表示的兼容规则，变更比较前先核对现有测试。

本地 DLL 安装状态仍由 `mods/scan.rs` 根据版本证据和文件时间单独判断。 [实现](../../../crates/core/src/version.rs) · [本地模组](../mods/overview.md)
