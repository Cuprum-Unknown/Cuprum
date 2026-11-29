# 独立插件部署快照

`GenerationStore` 在已选游戏安装的 `BepInEx/.cuprum-deployments` 下构建部署。每代包含独立的 `plugins` 副本和 `generation.json`，清单记录稳定档案 ID、档案内容、目标名和 Store 文件摘要。已有档案首次用于构建时补写 ID，改名沿用。构建前验证 Store 载荷，发布前验证副本、文件名冲突及可识别的 BepInEx GUID。切回旧代前重新校验实际文件。

激活从 `BepInEx/plugins` 的链接目标读取。目录切换由游戏安装内的文件锁串行化，并在切换前复核预览、快照及游戏进程。Unix 替换目录符号链接，Windows 验证用的适配器就地更新应用管理的本地卷 junction。候选适配器需要通过经 Steam 启动及中断恢复的实机验证，才能接入正式切档。

首代迁移先保留旧 Plugins，后切换入口。中断时可将原件恢复到 Plugins，留存的原件和旧代由后续经确认的流程处理。散装插件与 Bridge 的选取及其他部署写入口随正式迁移接线。目前快照原型独立于现行安装入口，Hub 拒绝旧写入口改动原型部署。共享的 loader、patchers、可写配置和存档继续位于现有目录。
