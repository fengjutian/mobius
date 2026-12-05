# ADR-0013：推理后端是一个接口，本地与远程按任务路由，重负载出进程

- 状态：已接受
- 日期：2026-12-05
- 适用范围：`editor/crates/agent-acp`、`editor/crates/agent-ui`、`editor/crates/platform`；
  资源约束见 [ADR-0012](0012-gpu-resource-model.md)，上下文见
  [ADR-0014](0014-context-builder.md)

## 背景

编辑器现在只有一条 AI 通路：ACP（JSON-RPC 2.0 over stdio）连到 CodeWeaver 的 agent
endpoint（[ADR-0003](0003-acp-integration.md)）。这条通路是为"一轮对话、多次工具调用"
设计的，端点由环境变量给出，未配置时面板明说原因。

把 AI 放进编辑器的全部流程之后，这个结构不够用，原因不在协议，而在**位置**：

- 行内补全的预算是 300 ms 端到端。跨进程、跨网络的往返本身就吃掉小半，还要排队；
- 语义索引要给成百上千个代码块算 embedding，这是稳定的 GPU 批处理，不是"对话"；
- 未配置端点时，所有 AI 功能一起消失——这不是"降级"，这是全有或全无。

同时有一个硬约束：当前测试机是 4 GB 显存的移动卡，一个 3B 模型 Q4 量化加 KV cache 就
接近 2 GB，7B 放不下。未来 16–24 GB 会普及，但**代码不能假设用户有哪一档**。

所以真正要回答的是：**模型在哪里跑、谁决定、失败时怎么办。**

## 决策

### 1. 一个接口，两种实现

```text
trait InferenceBackend {
    fn complete(&self, request: CompletionRequest, cancel: CancelToken)
        -> Stream<CompletionEvent>;   // 流式：首 token 要早
    fn embed(&self, request: EmbedRequest, cancel: CancelToken)
        -> EmbeddingBatch;
}
```

本地实现（进程内的 wgpu compute 或绑定的推理运行时）与远程实现（ACP 端点、HTTP 端点）
实现同一个 trait。**调用点不知道模型在哪跑**，只知道"给我一个 token 流"。

### 2. 路由集中在一个地方，不在调用点

`InferenceRouter` 按四件事决定：

| 输入 | 取值 | 影响 |
|---|---|---|
| 任务类别 | 补全 / 解释 / 索引 / 审查 / 对话 | 延迟预算与模型档位 |
| 模型规模 | tiny（≤3B）/ large | 本地能否装下 |
| 隐私标记 | `local_only` / 可外发 | 见 ADR-0014 |
| 设备状态 | 显存余量、是否电池供电、后端可用性 | 降级与否 |

路由表是**配置**，不是散落在各功能里的 `if`。换模型、换后端、改策略只改一处。

### 3. 重负载出进程

进程内只留**小模型 + 短任务**（≤ 300 ms GPU 时间）。其余放子进程：

- 长会话、大批量 embedding、任何可能连续占用 GPU 超过约 1 秒的任务；
- 理由有三条：Windows 的 TDR 看门狗会重置设备，驱动崩溃会带走整个进程，子进程退出
  能干净地归还显存；
- 代价是 IPC 延迟与数据拷贝，所以只对"本来就要几百毫秒以上"的任务出进程，交互层留在
  进程内。

### 4. 后端只吃 token，不吃 `Buffer`

推理接口的输入是 token 序列（外加结构化的元信息），不是编辑器内部的 `Buffer`、
`Workspace`、`AgentSession`。这带来三件事：

- 隐私边界可审计：出去的到底是什么，在接口上看得见；
- 可测试：后端可以用固定 token 序列做快照测试，不需要造一个编辑器；
- 可替换：换模型不改调用方。

上下文的组装是 ADR-0014 的事，不属于这里。

### 5. 交互层请求可丢弃，失败不弹窗

- 每个请求带取消令牌；用户继续输入时旧请求作废；
- 超时即取消，不重试；
- 后端不可用时**静默降级为"没有这个建议"**，不打断输入；只有用户主动发起的对话才
  报错。

这条是"AI 侵入全部流程"的前提：如果每次补全失败都要弹一个提示，用户会关掉这个功能。

### 6. 遥测不含内容

只记录：任务类别、后端（本地/远程）、token 数、耗时、是否被取消。**不记录 prompt、
不记录代码、不记录文件路径**。默认不上报，开发模式写本地日志。

## 后果

- 需要新增 `inference` 模块（trait、路由、本地后端桩、远程后端适配 ACP）与一个子进程
  宿主；短期内本地后端可以先只有 embedding，补全仍走远程。
- 路由表成为可调参数，可以用配置和实验逐步调整，不必每次改代码。
- 子进程带来一份新的进程生命周期管理：启动、握手、超时、崩溃重启、退出清理。
- 现有的 ACP 通路变成"远程后端的一种"，`agent-ui` 的会话模型保留，但它下面是路由层
  而不是直连端点。
- 未配置端点时不再"全无 AI"：如果本地后端可用，补全与索引仍然工作。

落地位置：接口与两个后端在 `editor/crates/inference`（包名 `codeweaver-inference`），
索引在 `editor/crates/workspace/src/semantic.rs`，接线路径是查找面板的「按意思找」
模式（`SearchPanel::start_the_search_by_meaning`）。

`complete` 这一半已经落地，但形状和本文写的不一样，得记下来：接口是
`CompletionBackend::complete(&CompletionRequest) -> Result<Completion, CompletionError>`，
**不是流式**（`CompletionRequest` 里没有 `CancelToken`）。取消是靠"答案回来时对不上就丢掉"
实现的——版本、光标、预算三项都对不上就丢。理由是流式要改 HTTP 读取路径（SSE 分帧），
而本机没有模型可验证流式的收益，先把交互层做完整。什么时候补流式，取决于本机跑起来
之后的实测延迟。

落地的位置：`editor/crates/inference/src/completion.rs` 放接口与 HTTP 后端，
`editor/crates/platform/src/services/inline.rs` 放交互层（什么时候问、答案什么时候作废、
按键怎么用）。路由表（`InferenceRouter`）仍然没有做：现在的"路由"只是
「有没有配 `CODEWEAVER_COMPLETION_URL`」。

## 被否决的方案

- **只做远程**：300 ms 的补全预算撑不住，而且离线或端点未配置时功能整体消失。
- **只做本地**：4 GB 显存装不下大模型，用户的选择会被硬件锁死。
- **每个功能各自发 HTTP**：重试、取消、超时、隐私策略各写一遍，必然不一致；路由集中
  才能统一策略。
- **把大模型放进渲染进程**：一次长任务就可能触发 TDR 带走未保存的工作；进程隔离的
  成本远低于这个风险。
- **在调用点用 `if 本地可用` 分支**：把策略散进业务代码，改一次策略要翻十个文件。
- **让后端直接读 `Buffer`**：把编辑器的内部结构暴露给模型侧，既难审计也难测试。
