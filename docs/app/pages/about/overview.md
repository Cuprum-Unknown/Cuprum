# 关于页

[关于页](../../../../crates/app/src/pages/about.rs)沿用项目 README 的排版风格，居中展示品牌像素图标、产品标题与简介、双色元信息徽章（版本、状态、平台、许可证）及外链入口（源代码、项目文档、社区仓库、Nexus Mods、反馈问题、许可证），下方依次展示核心功能概览、回声洞互动区与致谢声明（含可折叠的开发者附记）。所有外链经 Hub 校验 HTTPS，由系统浏览器打开。

点击「回声洞」时按界面实际使用的语言随机选池，再从池里抽取一条。仍有其他条目可抽时会避开上一条。抽取结果由页面持有，离开页面后清除。按钮随界面语言显示对应名称，回声按文件内容显示，抽取和展示均在本地完成。

回声区域底部显示随界面语言切换的社区内容声明，说明论坛来源与立场，并链接到与关于页共用的项目 Issues 页面。点击链接通过现有 HTTPS 浏览器入口打开。

每个池使用独立的 UTF-8 JSON 字符串数组，修改后随应用重新构建。读取时忽略空白、重复和非字符串项。空池或当次没有可抽条目的池由其他池按比例分担权重。所有池均没有可用条目时，抽取按钮禁用。

| 语料池 | 英文界面 | 其他界面 | 文件 |
| --- | ---: | ---: | --- |
| 奥桑小故事 | 15% | 45% | [aosang.json](../../../../crates/app/src/pages/about/echoes/aosang.json) |
| 中文梗 | 5% | 25% | [zh-memes.json](../../../../crates/app/src/pages/about/echoes/zh-memes.json) |
| 英文梗 | 60% | 10% | [en-memes.json](../../../../crates/app/src/pages/about/echoes/en-memes.json) |
| Cuprum 自己的梗 | 20% | 20% | [cuprum.json](../../../../crates/app/src/pages/about/echoes/cuprum.json) |

英文池的洞穴生存梗引自游戏社区评论，间歇泉梗改写自玩家描述。 [r/casualtiesunknown 洞穴生存讨论](https://www.reddit.com/r/casualtiesunknown/comments/1trkxpg/i_thought_it_was_a_joke/) · [Steam 水流物理讨论](https://steamcommunity.com/app/4576490/discussions/0/659359514129127067/)
