# Zed 架构与技术参考

Möbius Editor 使用自研 UI，以 `winit` 处理窗口和输入，以 `wgpu` 与 `glyphon` 渲染。GPUI 提供状态更新、帧调度和组件组织的设计参考。编辑器功能通过现有 `platform`、`ui`、`editor-core`、`text`、`syntax` 和 `workspace` 分层落地。参见[编辑器架构约束](ARCHITECTURE.md)。

Zed 源码路径以本地 `zed/` checkout `2a1fed50ce` 为基准。下表可作为开发时的源码索引。

## 编辑器架构

| 方向 | 可借鉴的机制 | Möbius Editor 现状与后续 |
|---|---|---|
| GPUI 状态与帧调度 | 主线程拥有界面状态，后台任务回传结果。按焦点和上下文分发动作，在状态变化后请求重绘。[窗口](../zed/crates/gpui/src/window.rs) · [键位](../zed/crates/gpui/src/keymap.rs) | 继续沿用现有窗口和渲染栈。后续可测量输入、布局、绘制和任务回传各阶段的耗时。[窗口层](../crates/platform/src/app/handler.rs) |
| 显示坐标 | 将缓冲区坐标经过内联内容、折叠和软换行映射到视觉行，使光标、选区和鼠标命中使用同一结果。[Display Map](../zed/crates/editor/src/display_map.rs) · [折叠](../zed/crates/editor/src/display_map/fold_map.rs) · [换行](../zed/crates/editor/src/display_map/wrap_map.rs) · [内联内容](../zed/crates/editor/src/display_map/inlay_map.rs) | 现有布局统一了软换行和折叠后的定位，支持换行边界方向、垂直移动首选列和 LSP 内联提示。后续可验证密集提示、多光标与输入法组合输入。[布局](../crates/ui/src/layout.rs) · [编辑器视图](../crates/platform/src/editor_view.rs) |
| 大文本与稳定位置 | 用树节点摘要实现快速定位，使用快照和 Anchor 表示跨编辑的位置。[SumTree](../zed/crates/sum_tree/src/sum_tree.rs) · [Rope](../zed/crates/rope/src/rope.rs) · [文本模型](../zed/crates/text/src/text.rs) | 当前缓冲区使用 `ropey`，保有快照、事务和 Anchor。摘要树没有引入：现有索引量级还不需要，需要时再按基准决定。[文本模型](../crates/text/src/lib.rs) |
| 工作区索引 | 以工作树快照连接目录扫描、忽略规则和文件变更，让多个入口共享文件视图。[Worktree](../zed/crates/worktree/src/worktree.rs) | 项目树、Quick Open 和内容搜索共用目录缓存，目录在下次读取时按修改时间复查。Quick Open 已能在打开时刷新。内容搜索仍可继续补文件级增量刷新。[目录缓存](../crates/workspace/src/worktree.rs) · [内容搜索](../crates/workspace/src/search.rs) |
| 文件模糊匹配 | 文件候选按缩写、路径和命中位置排序，并将命中位置交给界面用于高亮。[Fuzzy Nucleo](../zed/crates/fuzzy_nucleo/src/fuzzy_nucleo.rs) | Quick Open 已做路径子串筛选和自动刷新。可以在候选列表之上增加模糊评分和命中高亮。[Quick Open](../crates/platform/src/quick_open.rs) |
| 语言包与语法 | 一门语言一个包：名字、扩展名、注释符、括号与查询（高亮、注入、大纲、缩进）放在一起；内置语言与扩展带来的语言共用一个注册表。[grammars/src/rust/config.toml](../zed/crates/grammars/src/rust/config.toml) · [language_extension](../zed/crates/language_extension/src/language_extension.rs) | 内置语言写在一张表里：[packages.rs](../crates/syntax/src/packages.rs) 的 `LANGUAGE_PACKAGES` 记着 id、名字、扩展名、别名、注释符与查询，grammar 按名字取；[registry.rs](../crates/syntax/src/registry.rs) 登记内置与扩展两种语言，共用 `LanguageId` 一个句柄。扩展的 grammar 也是 Wasm 模块，与 Zed 同一形状。**只借结构不搬文件**：Zed 源码主要是 GPL-3.0-or-later，本仓库是 Proprietary，扩展名与别名改从 VS Code 取。注入（HTML 里的 CSS/JS）还没有，只有 Markdown 围栏一种。 |
| 语法层与嵌入语言 | 外层语法树定位嵌入范围，内层解析器按语言解析，再把字节偏移映射回文档。[Syntax Map](../zed/crates/language/src/syntax_map.rs) | Markdown 围栏已接入嵌入高亮，按语言和内容缓存解析结果。后续可扩展到 HTML 等嵌入语言，并测量大文档的编辑和滚动成本。[Markdown 高亮](../crates/syntax/src/markdown.rs) · [语法工作线程](../crates/syntax/src/worker.rs) |
| Agent 差异和审批 | 将工具调用、编辑前快照、流式差异与最终待审变更关联起来。[ACP Thread](../zed/crates/acp_thread/src/acp_thread.rs) · [Buffer Diff](../zed/crates/buffer_diff/src/buffer_diff.rs) · [Streaming Diff](../zed/crates/streaming_diff/src/streaming_diff.rs) | ACP 端点生成支持范围内的前后快照，编辑器显示预览，在工具完成后逐块审批，应用时复查基线。[Agent 面板](../crates/agent-ui/src/panel.rs) · [差异审批](../crates/platform/src/ui/comparison_ui.rs) |
| 扩展边界 | 用版本化 WIT 描述扩展与宿主之间的能力接口，从最小调用验证加载和初始化。[扩展 SDK](../zed/crates/extension_api/Cargo.toml) · [扩展宿主](../zed/crates/extension_host/Cargo.toml) | Wasm 宿主走自己的 JSON-RPC 契约，不依赖 Zed 的 WIT SDK。实际运行 Zed 扩展仍需实现宿主能力和兼容性测试。[本地扩展宿主](../crates/extension-host/Cargo.toml) · [扩展契约](EXTENSION_API.md) |

## 沿用自 Zed 的模块

| 模块 | 当前用途 |
|---|---|
| `zed-path` | 已接到工作区索引的路径规范化。[索引](../crates/workspace/src/index.rs) |
| `http_client`、`http_client_tls` 与 `reqwest_client` | HTTP 接口、TLS 支持与 Reqwest 传输。已接入扩展 ZIP 的 URL 安装。[下载入口](../crates/extensions/src/download.rs) |

从 Zed 搬来但一直没有接进编辑器的模块（`sum_tree`、`refineable`、`streaming-diff`、`zed-scheduler`、`zed-extension-api`、`html-to-markdown`）已经删除：它们不进依赖图，只增加 `--workspace` 构建与维护成本。需要时再按当时的代码重新引入，而不是留一份没人验证的副本。

## 后续开发顺序

1. **内容搜索刷新已接入。** 已监听目录的已知文件发生内容变化时，全文索引按路径重读。新增、删除及无法确认索引成员资格的事件走后台全量校验，活跃查询每 10 秒补查未展开目录。无变化的补查跳过全文匹配，结果更新保留查询、筛选和仍存在的选中项。
2. **Agent 快照闭环。** CodeWeaver ACP 端点对精确匹配工作区基线的文本提案发送 `oldText` 和 `newText`，工具完成后进入逐块审批。Git 多文件补丁在所有文件均能生成快照时一次发送，否则整份提案继续使用原补丁格式。`agent_end_to_end` 覆盖实际端点与编辑器之间的链路，运行时事件由 Hermes mock 提供。真实模型会话是独立验收项。
3. **设置分层的收尾。** 默认、用户、工程与文件夹四层的合并已经在 `workspace_settings` 落地，后续补上键位与语言作用域，并验证冲突时的提示。
4. **最小 Wasm 扩展。** 选一个只需要少量宿主能力的扩展，按 [扩展契约](EXTENSION_API.md) 验证 Wasm 加载、初始化、调用和错误回传，然后逐项增加宿主方法。

搜索基准可用 `cargo run -p mobius-workspace --example search_report -- <工程> <相对文件路径> <关键词>` 重跑。在 Windows 调试构建中，10,000 个小型文本文件的冷索引耗时约 6.10 秒，无变化的全项目补查约 268 毫秒且正文读取为零，单文件定向刷新约 128 微秒。
