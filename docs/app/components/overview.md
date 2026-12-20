# 共享显示组件

`components/widgets.rs` 提供共享按钮、选项和输入控件。模组详情用 `primary_button` 展示首要操作，沿用普通按钮的启用条件、焦点和按压反馈。Patina 下仅在可用时使用赤铜底，禁用时恢复普通禁用样式。选项保留选中底线和独立的键盘焦点框。`ChoiceStyle` 区分普通选项、设置值和设置分类。Patina 用浅灰底分隔设置值，用细边框标出设置分类。

`components/markdown.rs` 使用 NSH 原生 TextView 显示不可信 Markdown，关闭 HTML、数学公式及扩展提示，链接经现有 UI HTTPS 打开接口。图片自定义渲染，首次点击后通过 core 的 CUR 图片缓存加载，同一会话再打开时复用已加载的本地路径，不主动请求外部图片；加载失败显示替代文字，不影响其他内容。可供其他来源复用。
