# Möbius Editor 协作指南

这是独立的 Rust 编辑器仓库。应用使用 winit 处理窗口和输入，使用 wgpu 渲染，并通过 ACP 接入 Agent 运行时。

## 从哪里开始

- 用 [代码地图](docs/CODEBASE_MAP.md) 找功能入口，从 [README](README.md) 查运行方式。
- 修改跨层行为前，查阅 [架构约束](docs/ARCHITECTURE.md) 和 [相关 ADR](docs/adr/README.md)。文档中的计划项要与当前实现区分，实际入口及依赖以源码和 Cargo 清单为准。
- 默认搜索 `crates/`、`docs/`、`tools/`。官网任务从 `website/` 开始。按需查阅 `vendor/`、`zed/`、`vscode-main/`，跳过构建产物和本地日志。

## 修改边界

- `editor-core` 保持独立于 winit 和 wgpu。UI 通过服务访问磁盘，编辑器文档打开与保存走 `workspace`，保留外部修改冲突检查。
- 渲染器接收 `FrameScene`，业务状态由调用方管理。避免每帧调用会物化完整文本的 `Buffer::text()`。
- 外部文本修改走版本化事务。一次语义编辑作为一个撤销单元。IME 预编辑留在视图，确认输入才写入缓冲区。

## UI 组件规则

- 实现或修改任何界面时，默认先使用 `mobius_ui` 已有的组件、状态模型和布局能力；在确认 `mobius_ui` 没有合适实现后，才允许扩展组件库。禁止在 `platform`、功能 crate 或页面代码中直接手写一套按钮、标签页、输入框等通用控件的布局、状态或命中测试。
- `crates/ui-kit` 是项目唯一的通用 UI 组件库。以后新增按钮、输入框、菜单、列表、树、标签页、弹窗、工具栏、提示、滚动容器、选择器等可复用组件时，必须在 `crates/ui-kit` 中实现或扩展，禁止在 `platform`、功能 crate 或页面代码中另建重复组件。
- 修改已有界面时，优先把重复的组件状态、布局、测量、命中测试、焦点、键盘导航和无障碍语义迁移到 `crates/ui-kit`，再由使用方组合；不要继续扩展旧的局部组件实现。
- `crates/ui-kit` 保持渲染器和平台无关，不依赖 winit、wgpu、文件系统、进程、网络或具体业务服务。组件通过输入数据计算状态、语义与几何，应用层负责绘制、系统事件转换和业务动作执行。
- 编辑器正文专用排版继续放在 `crates/ui`；`crates/ui` 统一重导出 `crates/ui-kit` 的公共组件，`platform` 通过 `mobius_ui` 使用它们。只有无法通用化的业务组合与绘制适配可以保留在 `platform`。
- 替换现有组件时保持交互兼容，并为迁入 `crates/ui-kit` 的状态转换、布局边界和命中测试补充单元测试。

## 验证

从仓库根目录运行相关包的测试，例如 `cargo test --manifest-path Cargo.toml -p mobius-text`。跨 crate 修改可运行 `cargo test --manifest-path Cargo.toml --workspace` 与 `cargo clippy --manifest-path Cargo.toml --workspace --all-targets`。

保留现有 Rust 格式，避免全仓库格式化。窗口级验收脚本会操作桌面并关闭编辑器进程，在专门的回归轮次串行执行。

## 验收证据

- **修复带失败测试**：先让测试在修复前失败一次，再看它通过；测试名和注释写清它防的是哪一种回归。没有可失败的测试，就不算修好。
- **对齐状态只写在台账里**：关闭 VS Code 差距时，改 [一致性台账](docs/parity/ledger.md) 的那一行——状态改 `verified`，缺口列写 `—`，最窄检查列填能失败的检查命令；不要只在正文写「已补」。改完运行 `pwsh -File tools/parity-ledger-check.ps1` 和 `pwsh -File tools/parity-readme-coverage.ps1`，README 的覆盖率数字由后一个脚本生成，不要手改。
- **检查自己要被检查**：新增或修改验证脚本时，在 `tools/check-selftest.ps1` 补一个种入缺陷的用例（必要时为检查加 `-SelfTest` 或可注入的测量文件），证明缺陷存在时它以非零码退出、不存在时通过；运行 `pwsh -File tools/check-selftest.ps1`。
- **性能数字只有一个来源**：预算写在 `perf/budgets.toml`，不要在 benchmark 里再写一份常量。改热路径要给出同一台机器、同一时段的改前/改后数字。只有 `deterministic = true` 的门禁进 CI；计时门禁在安静机器上运行 `pwsh -File tools/perf-gate.ps1`。
