# packages

## 职责

把一份已经暂存的单模组载荷入库；复用版本时验证 Store 文件与待导入内容。`Hub` 编排确认，部署层负责发布和激活。同版本复用必须同时验证传入载荷和库内文件，不同内容返回冲突。部署和恢复见[档案 v2](../profiles/overview.md)。

## 来源切换

手选文件的来源记录为 `local`。该入口只新增模组。准备时和确认执行时检查活动档案、目标路径与可识别的插件 GUID，避免普通安装的同 ID 替换规则覆盖已有条目。可部署载荷必须含 DLL。

目录更新复用已安装条目，包括活动档案里已禁用的版本，以保持原有 Store 模组 ID。目录入口可以用已知 BepInEx GUID 验证新载荷，验证失败会丢弃 staging。跨来源同版本仍遵循载荷冲突规则。

## 部署形状

- 单 DLL：目标为 `Plugins/<文件名>`，Store 里只有一个根文件。
- 目录默认部署到 `Plugins/<mod_id>`，也可按 [Thunderstore 部署目录映射](../thunderstore/overview.md)使用固定目录名。Store 保留整个载荷目录和原有模组 ID。
- 归档允许带 `BepInEx/plugins/...` 或 `plugins/...` 前缀：映射时只保留 Plugins 之后的路径，其余文件忽略；整包只有插件文件时按单 DLL 或目录形状处理。
- 档案条目记录模组 ID、版本、启停状态、来源和依赖。目标路径由 Store 清单推导。

## 边界与失败模式

- 由 Hub 在部署锁内检查游戏进程。
- 不联网、不读归档、不校验 PE 头；载荷内容由 `install` 的 staging 负责。
- Store 写入是不可变的：同版本且内容一致时复用，内容不同直接拒绝；不同版本永远新增目录。
- `InvalidRelative` 拒绝绝对路径、`..` 与空路径；`MissingPayload` 表示 staging 或 Store 载荷在 apply 前消失。

## 测试

`packages/tests.rs` 覆盖入库、同版本复用与内容冲突。

Thunderstore 显式迁移计划绑定原 ProfileEntry，只允许验证后的同路径替换；新包使用自己的来源限定 ID，旧 Store 内容不删除。
