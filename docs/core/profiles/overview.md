# profiles 模块

## 职责

一个 profile 是一份「哪些 Store 版本该出现在 Plugins 里」的清单。模块负责：读写 `Profiles/<name>.json`、记录当前激活的 profile、把清单与 `Links.json` 现状做差得到 `ApplyOp`，再执行并写回索引。

## 结构

- `profiles.rs` 管理档案存储和激活标记，定义部署操作与错误类型。`profiles/deployment.rs` 负责部署差异、目标预检、Store 载荷校验和普通部署的账本更新。
- `profiles/tests.rs`：临时目录上的真实文件测试，无 mock。
- `profiles/generations.rs`：构建、校验和切换独立插件部署快照的 core 接口，见[部署快照](generations.md)。

## 部署与提交

| 入口 | 确认后的复核 | 写入及失败处理 |
| --- | --- | --- |
| 普通单包、更新、迁移 | Hub 执行适用的来源检查，`packages` 核对部署差异是否落在已确认的包和旧目标范围内 | 先入 Store，有确认过的散装旧件时先备份。部署并保存 `Links.json` 后保存档案。失败报告已完成的操作和适用的备份恢复结果。 |
| 档案切换 | Hub 重算部署差异并与用户确认的操作列表比较 | `profiles` 应用并保存 `Links.json`，Hub 随后切换活动档案。部署阶段失败报告已完成的操作，档案提交阶段失败单独报告。 |
| Thunderstore 多包 | Thunderstore 重新核对依赖、版本、目标和本地复用证据 | 先入 Store，准备部署副本并保存续装记录，再发布副本。全部发布后保存 `Links.json` 和档案，最后清理续装记录。中断后核对记录、档案和磁盘状态，校验通过才继续。 |

普通部署和 Thunderstore 续装使用同一套 Store 清单、载荷校验和文件或目录部署规则。跨进程的档案切换恢复仍是待审核提案。 [单包安装](../packages/overview.md) · [Thunderstore](../thunderstore/overview.md) · [路线图](../../ROADMAP.md#待审提案)

## 关键决定

- `Profiles/active.txt` 决定哪个档案处于激活状态。切换时先提交激活标记，再尝试同步有变化的 JSON `active` 镜像。镜像失败会记诊断日志，切换结果以标记写入为准。向已经激活的档案提交部署结果时，只更新该档案的 JSON。读取时始终用激活标记计算 `Profile::active`。
- 部署单元看 Store 的 manifest：恰好一个单段 `.dll` → 文件单元（`Plugins/<文件名>`），否则目录单元（`Plugins/<mod_id>`）。source 在 apply 时从 Store 重算，`ApplyOp` 只带目标。
- `plan_apply` 只处理 `Links.json` 里位于 Plugins 下一层的条目；BepInEx/config 等部署不受 profile 切换影响。
- 托管模组单项启停只生成该条目的部署或移除操作。仍检查目标路径、归属、启用条目的目标冲突和同 ID 冲突。其余模组的部署内容由档案切换校验。界面只重读目标模组的 DLL，并从已加载的条目重算依赖和兼容提示。
- 写盘前校验即将部署的 Store 载荷，核对完整文件清单与哈希。
- 目标路径统一由 `deployment_target` 计算（单 DLL 用文件名，否则 `Plugins/<mod_id>`）；`plan_apply`、Hub 的托管判定与禁用条目补全共用它，避免规则漂移。
- `checkpoint` 供 Hub 迁移收尾调用：以当前激活档案为底，同 mod id 的条目被迁移结果替换，再补齐 `Links.json` 里尚未覆盖的条目，生成 active 档案；名称由 Hub 给（`adopt_%Y%m%d-%H%M%S`，重名加 `-序号`）。
- `rename` 先按新名保存再删旧文件：激活档案改名时 `active.txt` 已由 `save` 指向新名，删旧文件不会清空激活；目标重名返回 `AlreadyExists`，旧档案原样保留。
- `enabled=false` 的条目不部署，但留在档案里；Hub 把这类条目补进本地列表（`source_path` 为目标路径，`disabled=true`），因此禁用后行仍保留、可再启用。
- 部分失败用 `ProfileError::Apply { report, source }` 返回：已成功的链接先写回 `Links.json`，`report.applied` 与 `report.remaining` 加起来等于输入 op 数，界面展示已完成操作数、总数和失败原因。索引保存失败也保留操作报告。
- 预览和执行都核对账本与磁盘。目标缺失时可补建，遇到身份无法确认的目标时保留文件并报告路径。确认后计划变化需要重新预览。相同路径的替换记为一次操作，建新链接失败时尝试恢复旧目标。
- 账本落盘后才提交托管条目的档案变更或更新活动标记。索引保存失败时，进程内保留待写状态，即使重试时无需再动文件也会补写。档案提交失败单独报告。

## 边界

configOverrides 只持久化不执行；`ProfileEntry::link`/`source` 是元数据，链接种类仍由 `LinkIndex::deploy` 决定。`source` 用 `github:owner/repo` 或 `nexus:<id>` 记录来源，Hub 只按 `github:` 解析身份；`link` 记录部署时的链接种类，供展示与后续阶段使用。

Thunderstore 安装记录清单声明的精确依赖和安装原因。旧档案缺省视为显式安装。档案页从显式条目遍历已记录的依赖，包括禁用的显式条目；未被引用的自动条目显示为孤立提示，由玩家决定是否保留。
