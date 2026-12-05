# ADR-0014：上下文由快照构建，前缀保持稳定以便复用 KV cache

- 状态：已接受
- 日期：2026-12-05
- 适用范围：`editor/crates/text`、`editor/crates/editor-core`、`editor/crates/workbench`、
  `editor/crates/workspace`、`editor/crates/agent-ui`

## 背景

把 AI 铺进编辑器的每个环节之后，会有一组看起来毫不相干的功能：行内补全、选区解释、
语义搜索、变更审查、提交信息、调试归因、终端建议。它们的模型可以是同一个，差异几乎
全在**喂进去什么**。

而现在没有任何一处统一回答"喂什么"：`agent-ui` 每次发问时把当前缓冲区内容拼成一段
文本（`Ctrl+M` 的行为），没有选区、没有诊断、没有邻近文件、没有 git 状态。每加一个
功能，就多一套"临时拼 prompt"的代码，必然长成七种风格。

还有两个更硬的问题：

- **延迟**：补全的预算是 300 ms，其中组装上下文不能超过几毫秒；
- **缓存**：连续输入时，prompt 的前缀几乎不变。如果每次都从头算，KV cache 永远命中
  不了，300 ms 就是空谈。

所以这份 ADR 定的是：**上下文是一份带版本、可缓存、可审计的快照，而不是一次字符串拼接。**

## 决策

### 1. `ContextSnapshot` 是不可变的、带版本的

```text
ContextSnapshot {
    version,            // 生成时的仓库版本号，用于判断是否过期
    prefix_id,          // 前缀指纹：前缀不变时复用，见第 3 条
    pieces: Vec<Piece>, // 有类型、有预算、有来源
    local_only: bool,   // 是否允许离开本机
}

Piece {
    kind,   // FileBody / VisibleRange / Selection / Diagnostics / NearbyFile / GitState / TerminalTail
    span,   // 有界的范围，不是整份文件
    text,   // 已物化的片段
    reason, // 为什么进来（给人和审计看）
}
```

三条约束：

- **有界**：每个 piece 都带 span，不能出现"把整个仓库塞进去"；
- **有来源**：每个 piece 说得出自己来自哪个文件、哪个范围、为什么被选；
- **不可变**：快照生成后不再变；文件改了就是一份新快照，旧快照仍可安全地送给还在
  路上的请求。

### 2. token 预算按重要性分配，不是按顺序填满

| 类别 | 预算占比 | 说明 |
|---|---|---|
| 光标附近（前 N 行 + 后 M 行） | 40% | 补全最需要 |
| 选区与当前文件结构 | 20% | 解释、重构 |
| 诊断与终端尾部 | 15% | 归因类任务 |
| 邻近文件（引用、导入） | 15% | 跨文件理解 |
| 历史与 git 状态 | 10% | 审查、提交 |

比例是可配置的策略，不写死在调用点。超预算时按"离光标越远越先丢"的顺序裁剪。

### 3. 前缀稳定 + `prefix_id`

补全的 prompt 形状是「稳定前缀 + 变化的尾部」。`prefix_id` 是稳定前缀的指纹：连续
输入时它不变，后端就能复用 KV cache，只算新增的尾部。

这要求组装器**把易变的东西放在后面**（光标后的文本、最新的诊断），把稳定的东西放在
前面（文件头、导入、项目约定）。顺序即性能。

### 4. 增量失效，而不是每次重建

快照依赖 `text` 的版本号：文件没改的部分不重新物化。为此需要：

- `Buffer::slice` 已有的廉价局部读取（不要碰 `Buffer::text()`，它会物化全文）；
- `Anchor` 把"上次快照覆盖的范围"映射到新版本，跨编辑仍有效；
- 工作区索引只在文件保存或外部修改时失效，而不是每次按键。

### 5. 隐私边界写在快照上，不在路由层猜

`local_only` 由**生成快照的人**决定：包含私密文件、凭据、或用户标记为不出去的路径时，
整份快照标为 `local_only`。`InferenceRouter`（[ADR-0013](0013-inference-backend.md)）
只看这个标记决定能否路由到远程，不做二次推断。

审计面板可以直接显示"这次发出去的是哪些 piece、为什么"——这既是合规需要，也是调试
prompt 的唯一可靠方式。

### 6. 快照可序列化，因此可测试

给定一组编辑状态（文件内容、选区、诊断），可以断言"快照里有什么、没有什么、顺序如何、
`local_only` 为什么是 true"。这让上下文组装从"靠感觉调 prompt"变成有回归测试的代码。

## 后果

- 新增 `context` 模块：快照类型、组装器、预算裁剪、前缀指纹、序列化；
- `agent-ui` 从"拼字符串"改成"请求快照"，`Ctrl+M` 的现有行为变成"取一份快照并发送"；
- `text` 需要补一个 token 边界索引（字节偏移 ↔ token 偏移），否则预算按 token 算不准；
- 每加一个 AI 功能，工作量从"写一套 prompt"变成"在快照里加一个 piece 类型"，边际成本
  显著下降；
- 快照的字段一旦公开就成为契约，改动需要版本化。

落地位置：快照的类型、预算、前缀指纹和序列化在 `editor/crates/context`（包名
`codeweaver-context`），组装器在 `editor/crates/platform/src/services/context.rs`，
接线路径是 `NativeApplication::refresh_agent_context`。

这条"只加一个 piece 类型"的规矩第一次被用上，是在阶段 3 的第四、五块：选区解释、
变更审查、提交信息、调试归因、终端建议这五个功能，共用了一个新的 piece 类型
`PieceKind::Material`（`editor/crates/context/src/lib.rs`）和**一个动作**
（`NativeApplication::ask_the_agent_about`，`editor/crates/platform/src/lib.rs`）。
材料本身由 `editor/crates/platform/src/services/ai_ask.rs` 造（`Material` / `Question`），
随问题经 `pending_material` 进上下文（`refresh_agent_context` 里追加），发送成功后清空。
五个功能因此没有各自拼 prompt，也没有各自开一条通道——这正是这份 ADR 要的结果。

## 被否决的方案

- **每个功能各自拼 prompt**：七种风格、七处隐私漏洞、无法统一测试；这是当前状态，
  也是这份 ADR 要终止的状态。
- **把整个文件塞进去**：token 预算瞬间爆掉，KV cache 也复用不了；而且大部分内容与
  当前任务无关。
- **每次按键重建整份快照**：物化成本落在输入延迟上，与"输入延迟不许增加"的红线冲突。
- **让后端自己决定读哪些文件**：等于把文件系统访问权和隐私判断交给模型侧；编辑器
  应当先决定"给什么"，再让模型"用这些"。
- **前缀里放光标后的文本**：前缀一变，KV cache 全失效，补全的延迟预算立刻被击穿。
- **用整份 `Buffer` 当上下文**：`Buffer::text()` 会物化全文，100 MB 文档上直接卡死；
  必须走有界 `slice`。
