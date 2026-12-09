# Text 协作指南

- [src/lib.rs](src/lib.rs) 定义缓冲区、快照和事务，[src/anchor.rs](src/anchor.rs) 实现 Anchor 更新。设计依据见 [ADR-0001](../../docs/adr/0001-rope-and-anchor.md)。
- 文本位置使用 UTF-8 字节偏移。改范围或坐标时检查字符边界，跨到 LSP 时在协议边界转换位置。
- 外部编辑用 `Buffer::apply` 保留版本校验。`Buffer::replay` 专用于撤销和重做。改事务行为时检查过期版本被拒绝、快照继续反映原版本，以及逆事务能恢复文本。
- 改 Anchor 行为时检查同一位置插入时的左右 bias，以及删除覆盖锚点的情形。读取局部内容优先用 `Buffer::slice`。
- 从仓库根目录用 `cargo test --manifest-path Cargo.toml -p mobius-text` 验证。
