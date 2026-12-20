# Nexus 社区元数据

`metadata` 解析社区模组目录并保存 `UniversalMetadataCache.json` 和 HTTP 条件请求状态。缓存有效期 6 小时，无效响应保留已有缓存。模组元数据按字段名大小写容错，保留扩展属性供版本、统计和 GUID 解析。

`metadata/cover.rs` 只缓存通过白名单的 HTTPS 封面。响应最多 2 MiB，禁止重定向，成功后写入 `IconCache`。`CoverCache::cached` 只读本地普通文件，复用下载路径的白名单、大小和图片签名检查。无效文件视作未命中，后续按需重新下载。Nexus 页面链接在打开前另行检查固定主机、游戏域和模组路径。 [目录解析](../../../crates/core/src/metadata.rs) · [封面缓存](../../../crates/core/src/metadata/cover.rs)

补充现有目录中的 `bepinexPlugins`、`dllSHA256s` 和 `SHA256` 字段。摘要只接受合法的 64 位十六进制文本；插件 GUID/版本保持原文本。区分自身插件与常见共享库的查询仅提供候选证据，不认定包等价、不用于实际替换。没有新数据源或缓存。
