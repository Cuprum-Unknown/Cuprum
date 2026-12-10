# 共享显示组件

`components/markdown.rs` 使用 NSH 原生 TextView 显示不可信 Markdown，关闭 HTML、数学公式及扩展提示，链接经现有 UI HTTPS 打开接口。图片自定义渲染，只有用户点击才调用 core 的 CUR 图片缓存；加载失败显示替代文字，不影响其他内容。可供其他来源复用。
