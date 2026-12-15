# 编辑器 ADR

记录 Möbius Editor（麦比乌斯编辑器，`editor/`）的关键架构决策。

每条 ADR 说明：背景、决策、后果，以及**被否决的方案**——后者与决策本身同等
重要，因为未来的人会重新考虑同一个问题，那时他们需要知道当初为什么没选。

编辑器侧决策记录在此，与 Agent 运行时的
[`codeweaver-hermes-lab/docs/DECISION_LOG.md`](../../../codeweaver-hermes-lab/docs/DECISION_LOG.md)
分开：后者是 Phase 0 运行时决策日志，编号为 D-0xx；本目录使用独立编号。

## 索引

| 编号 | 主题 | 状态 |
|---|---|---|
| [ADR-0001](0001-rope-and-anchor.md) | 文本模型使用 Rope，并引入 Anchor | 已接受 |
| [ADR-0002](0002-wgpu-rendering.md) | 渲染层自建 wgpu，不依赖 GPUI；扩展宿主选型 | 已接受 |
| [ADR-0003](0003-acp-integration.md) | 编辑器通过 ACP 接入 CodeWeaver 运行时 | 已接受 |
| [ADR-0004](0004-file-open-and-save.md) | 文件读写放在 workspace 服务层，打开文件即一次新的编辑会话 | 已接受 |
| [ADR-0005](0005-ui-layer.md) | UI 层独立成 crate，字体测量由渲染层注入 | 已接受 |
| [ADR-0006](0006-shape-cache-and-perf-baseline.md) | 整形结果按文本缓存，性能基线进 CI | 已接受 |
| [ADR-0007](0007-multiple-selections.md) | 选区是列表，编辑一次应用全部光标 | 已接受 |
| [ADR-0008](0008-find-and-replace.md) | 查找替换建在多光标地基上，搜索是分块的 | 已接受 |
| [ADR-0009](0009-syntax-highlighting.md) | 语法高亮用 tree-sitter，查询自带，解析增量 | 已接受 |
| [ADR-0010](0010-language-server.md) | 语言服务器走 LSP，自建轻客户端，诊断与补全先落地 | 已接受 |
| [ADR-0011](0011-logging.md) | 日志用 `tracing`，落点仍是自建的开发日志，`log` 记录经桥接汇入 | 已接受 |
| [ADR-0012](0012-gpu-resource-model.md) | GPU 是共享资源：单设备、三层队列、显存配额、设备丢失恢复 | 已接受 |
| [ADR-0013](0013-inference-backend.md) | 推理后端是一个接口，本地/远程按任务路由，重负载出进程 | 已接受 |
| [ADR-0014](0014-context-builder.md) | 上下文由快照构建，前缀稳定以便复用 KV cache | 已接受 |
| [ADR-0015](0015-secrets.md) | 机密是本机的，用账号加密存，出本机前换成名字 | 已接受 |
| [ADR-0016](0016-agent-conversation-workflow.md) | Agent 对话是可恢复、可分支的开发工作流 | 已接受 |

GPU 与 AI 的执行顺序、验收数字与红线见 [路线图](../GPU_AI_ROADMAP.md)。

## 待补

计划 `doc/EDITOR_DEVELOPMENT_PLAN.md` §13 列出的以下项目尚无 ADR：

- 第三方依赖清单与许可证 CI（`third_party/manifest.toml`）——见 `tools/license-check.ps1`
  与 `.github/workflows/license.yml`；这一项还没有单独的 ADR。

已经做过、但当时没有单独写 ADR 的：

- Agent 补丁与编辑器事务的冲突检测——已在 `platform/src/ui/comparison_ui.rs` 里实现
  （三方合并 + 按 `base_version` 判定），当时被记成「阶段 2」，不需要再补 ADR。
