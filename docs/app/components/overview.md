# 共享显示组件

`components/widgets.rs` 提供共享按钮、选项、菜单、确认弹窗、离散方块进度条、低帧率步进加载符、像素图标与输入控件。

- 所有控件全局 0px 圆角、0ms 瞬切硬反色与高对比悬停态，按压向右下硬偏移 `1px`（仅通过 `translate`，不引发重排），并保留独立的高对比键盘外焦点框。
- 主操作使用 `primary_button`（`Console` 下为 `#2AD171` 终端绿底 + `#000000` 纯黑字，悬停高亮 `#32E67F`），危险操作使用 `danger_button`（`#FF5555` 框，悬停反色为 `#FF5555` 底 + `#000000` 字）。
- `meter` 为 12 格离散实心方块步进样式；`spinner` 为 6 FPS 步进块；弹窗遮罩支持 NSH 原生 WGSL 2×2 棋盘格 Dithering（不支持 Shader 时自动回落深色半透明底）。
- `components/markdown.rs` 使用 NSH 原生 TextView 显示不可信 Markdown，关闭 HTML、数学公式及扩展提示，链接经现有 UI HTTPS 打开接口。图片自定义渲染，首次点击后通过 core 的 CUR 图片缓存加载。
- 列表与页面保留 NSH 原生平滑滚动，滚动条为无圆角硬白块。
