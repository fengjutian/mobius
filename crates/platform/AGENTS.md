# Platform 协作指南

- [src/lib.rs](src/lib.rs) 的 `NativeApplication` 是窗口和事件接线入口。功能实现按任务查 `src/editor/`、`src/ui/`、`src/services/` 或 `src/config/`。
- 通用组件必须使用或扩展 `../ui-kit`，并通过 `mobius_ui` 接入。`platform` 只保留绘制适配、系统事件转换和业务编排；修改旧界面时优先迁移其通用状态、布局与命中测试，不在 `src/ui/` 新建重复组件。
- 改键盘交互时检查焦点归属、模态面板优先级，以及关闭面板后的焦点恢复。改 IME 时确认只有 commit 产生编辑事务。
- 悬浮于正文上的菜单和补全列表用 `push_overlay_quad` / `push_overlay_text`，保证背景和文字都在浮层绘制。
- 测试需要持久化状态时，用 [测试辅助函数](src/support/testing.rs) 建独立路径，将设置和会话输出指向测试目录。
- 从仓库根目录用 `cargo test --manifest-path Cargo.toml -p mobius-platform` 验证，可在包名后加测试名过滤。窗口级脚本留到统一回归时串行执行。
