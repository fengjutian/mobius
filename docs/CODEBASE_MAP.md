# 代码地图

从任务对应的入口开始，再顺着调用查实现和测试。工作区成员和实际 Cargo 包名见 [Cargo.toml](../Cargo.toml)，设计理由见 [ADR 索引](adr/README.md)。

| 任务 | 从哪里看 |
| --- | --- |
| 启动、命令行与会话恢复 | [app/main.rs](../crates/app/src/main.rs) 中的 `main` 和 `build_application`，随后进入 `NativeApplication::run`。 |
| 窗口、键盘、IME 和快捷键 | [platform/lib.rs](../crates/platform/src/lib.rs)，从 `NativeApplication` 和事件处理查起。 |
| 打开、保存、自动保存 | 在 [platform](../crates/platform/src/lib.rs) 找 `open_file_with_preview`、`save_tab`，在 [workspace](../crates/workspace/src/lib.rs) 查磁盘读写和保存冲突。 |
| 收尾：另存为、冲突比较、回收站、编码 | 另存为与冲突提示在 [platform](../crates/platform/src/lib.rs) 的 `save_as_tab` / `compare_the_file_on_disk` / `Prompt::ChangedOnDisk`，双栏比较画在 [platform/ui/compare.rs](../crates/platform/src/ui/compare.rs)，删除进回收站在 [platform/services/trash.rs](../crates/platform/src/services/trash.rs)，编码（UTF-8 / UTF-16 / Latin-1）在 [workspace](../crates/workspace/src/lib.rs) 的 `Encoding`。 |
| 编辑、选区、查找与撤销 | [editor-core](../crates/editor-core/src/lib.rs) 管理编辑行为，[text](../crates/text/src/lib.rs) 管理缓冲区、快照、位置和事务。 |
| 排版、命中测试与画帧 | [ui](../crates/ui/src/lib.rs) 负责排版和命中测试，[platform](../crates/platform/src/lib.rs) 组装场景，[render](../crates/render/src/lib.rs) 消费 `FrameScene`。 |
| 标签、分栏与工作台 | 从 [workbench](../crates/workbench/src/lib.rs) 的状态模型和 [platform](../crates/platform/src/lib.rs) 的交互逻辑查起。 |
| 命令面板、快速打开与最近使用 | 面板在 [platform/ui/command_palette.rs](../crates/platform/src/ui/command_palette.rs) 与 [platform/ui/quick_open.rs](../crates/platform/src/ui/quick_open.rs)，三处面板共用的 fuzzy 评分器在 [platform/fuzzy.rs](../crates/platform/src/fuzzy.rs)（照 VS Code 的 `fuzzyScorer.ts` 逐字加分），最近使用的命令与文件存在 [platform/workbench/recent.rs](../crates/platform/src/workbench/recent.rs) 的 `recent.json`（跟会话文件同目录），接线在 `NativeApplication::run_named_command` / `open_file` / `open_palette` / `open_quick_open`。 |
| Agent 面板、权限与消息 | [agent-ui](../crates/agent-ui/src/lib.rs) 管理面板会话，[agent-acp](../crates/agent-acp/src/lib.rs) 处理协议与传输；界面接线在 [platform](../crates/platform/src/lib.rs)。 |
| 送给 AI 的上下文 | [context](../crates/context/src/lib.rs) 放快照、预算与前缀指纹，组装器在 [platform/services/context.rs](../crates/platform/src/services/context.rs)，接线路径是 `NativeApplication::refresh_agent_context`。 |
| 机密 | 存储在 [workspace/secrets.rs](../crates/workspace/src/secrets.rs)（DPAPI 密封、遮蔽、环境变量），接线在 [platform/services/secrets.rs](../crates/platform/src/services/secrets.rs)（`SecretStore`），设置页的「机密」分类在 [platform/ui/settings.rs](../crates/platform/src/ui/settings.rs)；决策见 [ADR-0015](adr/0015-secrets.md)。 |
| 语义索引与向量 | [inference](../crates/inference/src/lib.rs) 放推理后端的接口（HTTP 与词法两个实现），索引在 [workspace/semantic.rs](../crates/workspace/src/semantic.rs)，查找面板的「按意思找」是入口；索引的落盘在 `%APPDATA%/CodeWeaver/workspaces/<工程哈希>/` 里（同一个文件夹里还有符号索引 `symbol-index.txt`），文件夹的名字与位置在 [workspace/cache.rs](../crates/workspace/src/cache.rs)，接线在 `NativeApplication::the_roots_of_the_project` / `the_path_of_the_semantic_index` / `the_semantic_index_of` / `start_the_semantic_index`。 |
| 行内补全 | 后端在 [inference/completion.rs](../crates/inference/src/completion.rs)（FIM），交互层在 [platform/services/inline.rs](../crates/platform/src/services/inline.rs)，幽灵文本画在 [platform/editor/editor_view.rs](../crates/platform/src/editor/editor_view.rs)。 |
| 高亮、补全与诊断 | [syntax](../crates/syntax/src/lib.rs) 处理高亮，[lsp](../crates/lsp/src/lib.rs) 处理协议与位置转换，界面接线在 [platform](../crates/platform/src/lib.rs)。 |
| 片段与占位符 | 片段按 VS Code 的语法展开（`vendor/vscode-snippet/`，用 Node 跑），会话模型在 [platform/editor/completion.rs](../crates/platform/src/editor/completion.rs)：占位符**按编号分组**，同编号的是一步、一起被选中；位置跟着 `Editor::last_change()` 的编辑重算。接线在 `NativeApplication::handle_snippet_key` / `keep_the_snippet_in_place`。 |
| 调试与扩展 | [dap](../crates/dap/src/lib.rs) 处理调试协议，[extensions](../crates/extensions/src/lib.rs) 管理扩展，[extension-host](../crates/extension-host/src/lib.rs) 处理宿主通信。 |
| 扩展生态：贡献点、权限、进程与网络 | 清单与白名单在 [extensions](../crates/extensions/src/lib.rs)（`manifest.rs`、`compat.rs`），**一个扩展一个 host 进程**在 [extension-host/session.rs](../crates/extension-host/src/session.rs)；**Wasm 扩展**（编辑器里的 wasmtime 模块，说同一套 JSON-RPC）在 [extension-host/wasm.rs](../crates/extension-host/src/wasm.rs)，两种宿主的统一在 [extension-host/hosts.rs](../crates/extension-host/src/hosts.rs)（`Host` 枚举）；贡献点（主题、语言、片段、语法）在 [platform/services/extension_contrib.rs](../crates/platform/src/services/extension_contrib.rs)，权限门与进程在 [platform/services/extension_process.rs](../crates/platform/src/services/extension_process.rs)，网络在 [extensions/net.rs](../crates/extensions/src/net.rs)，图标在 [platform/services/extension_icons.rs](../crates/platform/src/services/extension_icons.rs)；冻结契约在 [docs/EXTENSION_API.md](EXTENSION_API.md)。 |
| 第三方依赖与许可证 | 清单在 [third_party/manifest.toml](../third_party/manifest.toml)，策略在 [third_party/license-policy.toml](../third_party/license-policy.toml)，检查脚本是 [tools/license-check.ps1](../tools/license-check.ps1)（通过 / 失败 / 本机无法验证），CI 在 [.github/workflows/license.yml](../.github/workflows/license.yml)。 |
| 日志与开发面板 | [platform/logging.rs](../crates/platform/src/services/logging.rs) 装 `tracing` 订阅器（级别、终端、`log` 桥），落点是 [devlog.rs](../crates/platform/src/services/devlog.rs)，面板在 [developer.rs](../crates/platform/src/ui/developer.rs)。 |
| 设备丢失与故障注入 | 演练在 [render/fault.rs](../crates/render/src/fault.rs)（显存打满 / 调度满载 / 设备丢失），可执行程序是 [render/bin/fault-drill.rs](../crates/render/src/bin/fault-drill.rs)；窗口里的接线在 [platform/fault.rs](../crates/platform/src/fault.rs)（环境变量 `CODEWEAVER_FAULT_DEVICE_LOSS` / `CODEWEAVER_FAULT_REPORT`），恢复路径是 `NativeApplication::rebuild_the_renderer`，窗口级检查是 [tools/device-loss-check.ps1](../tools/device-loss-check.ps1)。 |
| 官网 | [website/src/pages/index.astro](../website/src/pages/index.astro) 是首页入口。 |

优先在对应 crate 的 `src/` 就近找单元测试，在 `tests/` 找集成测试。例如，LSP 客户端的集成测试在 [lsp/tests/client.rs](../crates/lsp/tests/client.rs)。窗口级验收入口见 [CI 工作流](../.github/workflows/window-regression.yml)。
