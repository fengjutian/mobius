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

## 验证

从仓库根目录运行相关包的测试，例如 `cargo test --manifest-path Cargo.toml -p mobius-text`。跨 crate 修改可运行 `cargo test --manifest-path Cargo.toml --workspace` 与 `cargo clippy --manifest-path Cargo.toml --workspace --all-targets`。

保留现有 Rust 格式，避免全仓库格式化。窗口级验收脚本会操作桌面并关闭编辑器进程，在专门的回归轮次串行执行。
