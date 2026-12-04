# 依赖与冲突目录

`Catalogs` 按模块约定读取 `Data/Catalogs` 的依赖目录和不兼容目录。依赖含名称或 GUID、可选性和最低版本，冲突关系可双向查询。目录规则提供附加约束，DLL 内声明的依赖和远程包清单由各安装入口另行合并。

文件缺失时尝试旧的 `Services/` 路径。加载失败时相应目录为空，并保存错误供调用方报告。匹配复用模块的名称归一化和 GUID 比较。 [实现](../../../crates/core/src/catalogs.rs) · [模组扫描和依赖检查](../mods/overview.md)

独立身份目录 `PackageIdentities.json` 记录 Thunderstore 包 ID、来源 aliases、插件 GUID / DLL、显式发布版本到插件版本的 provides、conflicts 和 replaces。内置 CUCoreLib 规则；同一路径规则允许本地完整目录覆盖，启动时读取，错误记录后回退内置。aliases 不推导版本等价，replaces 只用于显式迁移。
