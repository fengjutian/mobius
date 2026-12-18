# GPU 与 AI 路线图

把 GPU 当作一等资源、把 AI 铺进编辑器全部流程，是这个项目未来一年的主线。本文是
这条主线的执行计划：每个阶段要交付什么、用什么数字验收、什么不许做。

配套决策：

- [ADR-0012](adr/0012-gpu-resource-model.md)：GPU 资源模型（单设备、三层队列、显存配额、
  设备丢失恢复）；
- [ADR-0013](adr/0013-inference-backend.md)：推理后端边界（本地/远程同一接口、路由、
  进程隔离）；
- [ADR-0014](adr/0014-context-builder.md)：上下文构建器（快照、前缀缓存、隐私标记）。

## 一、判据：什么算"做对了"

只有一句话：**AI 铺满全流程，但输入延迟一分不许增。**

由此推出三个不可协商的红线，进 CI 门禁：

| 指标 | 红线 | 违反后果 |
|---|---|---|
| 实时层 GPU 时间 | p95 ≤ 2 ms/帧 | 阻止合并 |
| 输入到光子延迟 | ≤ 2 帧（相对无 AI 时增量 ≤ 2 ms） | 阻止合并 |
| 掉帧率（滚动、打字） | ≤ 0.1% | 阻止合并 |

任何"让 AI 更聪明但让打字变钝"的改动都不合并。这不是保守，是因为补全、解释、语义
高亮全都是**可选**的——它们不该有能力让编辑器本身变慢。

## 二、起点：已经量到的事实

| 事实 | 数字 | 来源 |
|---|---|---|
| 渲染一帧的 GPU 时间（10k 矩形） | 0.07 ms | `crates/render/examples/gpu_probe.rs` |
| 渲染一帧的 GPU 时间（100k 矩形） | 0.66 ms | 同上 |
| 填充率 | ≈ 21 G 像素/秒 | 同上，线性拟合 |
| 打字一帧的文字工作（缓存热） | 0.106 ms | [ADR-0006](adr/0006-shape-cache-and-perf-baseline.md) |
| 冷滚动一帧的文字工作 | 19 ms | 同上，**已超预算，待增量布局** |
| 测试机显存 | 4094 MiB | `nvidia-smi` |

两点结论直接决定了路线图的顺序：

1. **渲染不是瓶颈**（余量约 500 倍），所以"GPU 优先"的投入不该放在画得更快；
2. **文字整形和调度才是瓶颈**，而 AI 要用的正是同一块 GPU 和同一段帧预算。

## 三、四个阶段

### 阶段 0 · 能量（第 1–2 周）

**目标**：任何"变快了"或"变慢了"都能被证明。

交付：

- `GpuTimer`：时间戳查询常驻渲染通道，环形读回，聚合 p50/p95；
- 帧统计写入诊断文件（`CODEWEAVER_FRAME_STATS` 指定的路径）；
- 启动时记录 adapter、后端、驱动、特性、显存；
- `gpu_probe` 保留为例程，用于回答"这台机器多快"。

验收：连续跑 10 分钟窗口回归，帧统计文件完整、无空洞；p95 与 `gpu_probe` 的单帧
数字同一量级。

### 阶段 1 · 通道（第 3–6 周）

**目标**：外部产生的像素能进窗口。

交付：

- `FrameScene.images[]`（纹理 id + 目标矩形 + 裁剪 + 采样方式）；
- 纹理注册表：谁创建、多大、何时释放，接显存配额；
- `Renderer` 从单 surface 抽象成多 render target；
- `PresentMode` 可配置（`Fifo` 默认，`Mailbox` 供低延迟诊断）。

验收：4K 静态图以 < 0.5 ms 画进窗口；连续 60 帧不丢帧；显存记账与实际使用误差 < 5%。

### 阶段 2 · 调度与韧性（第 7–10 周）

**目标**：AI 和渲染共用一个设备而不互相踩。

交付：

- `GpuContext`（单 device）、三层队列、取消令牌、单次提交 ≤ 4 ms；
- 显存配额四类 + LRU + 降级事件；
- 设备丢失重建路径；
- 软件适配器下的 CI 路径。

验收：显存打满 95% 不崩；人为触发设备丢失后 2 秒内恢复且不丢未保存内容；后台层满载时
实时层 p95 仍 ≤ 2 ms。

这三条的实测数字见第七块「阶段 2 的验收：故障注入」——演练量前三条里的编辑器纪律，
窗口级检查量「没保存的内容还在不在」。

### 阶段 3 · AI 铺开（第 11–20 周，与 2 并行）

**目标**：AI 成为每个动作旁边的一个候选，而不是一个面板。

交付顺序（按收益/成本排序）：

1. `ContextSnapshot` + 组装器（ADR-0014）——所有功能的共同底座；
2. 语义索引 / embedding（进程内，背景层）；
3. 行内补全（进程内小模型，交互层，300 ms）；
4. 选区解释、变更审查、提交信息（远程大模型，可丢弃）；
5. 调试归因、终端建议（远程，低优先级）。

每接入一个功能，只允许新增"一个 piece 类型 + 一个动作"，不允许新增一套 prompt 拼接。

验收：补全端到端 p95 ≤ 300 ms；索引在 10 万行仓库上首轮 ≤ 60 s、增量 ≤ 2 s；任一 AI
功能开启时输入延迟增量 ≤ 2 ms。

## 四、明确不做

| 不做 | 原因 |
|---|---|
| 本地训练 | 4 GB 显存不可行；持续满载与 TDR 冲突 |
| 进程内 3D 游戏视口（第一年） | 需共享 device、深度缓冲、跨进程纹理共享，回报最不确定 |
| 把文本模型换成 CRDT | 现有 rope + anchor + 版本化事务已经够 AI 补丁用 |
| 用 GPU 做文本搜索 / 语法高亮 | CPU 更擅长；错误地 GPU 化是最常见的翻车方式 |
| 追求 120 fps 渲染 | 目标是"输入到光子 ≤ 2 帧"，不是跑分 |
| 为 AI 改动 `text` 的坐标语义 | 字节偏移是全局契约，改了全仓库跟着改 |

## 五、风险与对策

| 风险 | 表现 | 对策 |
|---|---|---|
| 显存竞争 | 与浏览器、其他 AI 应用抢 4 GB | 配额 + 降级事件；不静默失败 |
| 驱动差异 | Vulkan/DX12 行为不同，时间戳缺失 | 能力探测；无时间戳时降级为只记 CPU 侧 |
| 功耗与热 | 连续推理降频，帧时间抖动 | 电池模式关背景层；按插电状态切换策略 |
| 混合显卡 | 模型被调度到核显 | adapter 选择显式化，不依赖 `HighPerformance` |
| 设备丢失 | 一次重置丢全部 GPU 资源 | 句柄化 + 重建路径（阶段 2） |
| 上下文泄漏 | 私密代码被发到远程 | `local_only` 标记 + 审计面板 |
| 功能膨胀 | 每个功能自拼 prompt | 只允许加 piece 类型，评审卡这一条 |

## 六、度量怎么落地

一份诊断文件，三个消费方：

```text
CODEWEAVER_FRAME_STATS=<path>
```

- 人：出问题时看 p95、看掉帧分布；
- 回归脚本：`tools/` 下的窗口级检查读它，断言阶段验收数字；
- CI：超过红线即失败，与 `perf/budgets.toml` 的 100 MB / 16 ms 门禁同一机制。

没有这份文件，路线图里的每个数字都只是口号。

## 七、进展

**2026-12-05**

- 阶段 0：`GpuTimer` / `FrameStats` 已落地，时间戳挂在渲染通道上，按
  `CODEWEAVER_FRAME_STATS` 写报告，默认关闭；
- 阶段 1：`FrameScene.images[]`、`TextureRegistry`、图像图层已落地，
  离屏验证（`cargo run -p mobius-render --example image_probe --release`）
  证明上传的像素确实到达目标纹理；
- 阶段 2 的第一块：纹理配额与冷淘汰已落地（默认 512 MB，`CODEWEAVER_TEXTURE_BUDGET_MB`
  可改；画面正在用的图不会被回收，放不下就拒绝上传并交给调用方决定）；
- 呈现模式可配置（`CODEWEAVER_PRESENT_MODE=fifo|mailbox|immediate`，默认 `fifo`；
  surface 不支持的档位不会被采用），`Renderer::set_present_mode` 可在运行时切换；
- `GpuContext` 已落地：`Instance`/`Adapter`/`Device`/`Queue` 归进程所有，`Renderer` 只借；
  多 surface 与 AI 共用设备的接口位置已经就位（尚无第二个使用者）；
- 三层调度策略已落地（`render::schedule`）：实时层永不拒绝、超出 4 ms 记为违规；
  交互层超额返回 `Deferred`；超过单次上限的非实时提交返回 `TooLarge`。
  帧内记账已接进 `Renderer`（有 GPU 计时时按真实 GPU 毫秒计），交互/背景的提交方尚未接入；
- **设备丢失恢复已落地**：设备被驱动丢掉时（`set_device_lost_callback`），
  编辑器在事件循环里每 100 ms 问一次「设备还在吗」；设备没了就**丢掉整个 renderer**
  （句柄、缓冲、纹理、管线、图集全在上面）、**重新建一个**（新的 device、新的管线、
  新的图集），然后请求一次全量重绘。**没有保存的东西不在 GPU 里**（hot-exit 已经落盘），
  所以重建只丢缓存，不丢人的工作。窗口在后面的时候丢了设备，切到前面时也会重建；
- 未完成：字形与模型的配额、多 surface、AI 提交方接入调度。

**2026-12-05（阶段 3 的第一块）**

- **ContextSnapshot + 组装器已落地**（ADR-0014）：新增 crate `crates/context`
  （`mobius-context`），里面是快照的类型、预算、前缀指纹和序列化，不认识
  缓冲区、窗口和 agent——所以规则可以脱离编辑器被测；
- 快照的样子：`version`（每次生成加一）、`prefix_id`（稳定前缀的指纹）、
  `pieces`（有类型、有行范围、有来源、有理由）、`local_only`（是否不许离开本机）；
- 预算按 ADR-0014 的比例分配（光标附近 40%、选区与文件结构 20%、诊断与终端 15%、
  邻近文件 15%、历史与 git 10%），超预算时**离光标越远越先丢**，单块太大就截断而不是丢掉，
  截断时保住光标附近那段；
- 稳定前缀 = 文件开头（导入与约定），它排在最前面，`prefix_id` 随它变；光标在文件头时
  没有稳定前缀（那里本来就是会被改的地方）；
- **编辑器这一侧**：Ctrl+M 送出去的不再是整个文件，而是快照里的片段——文件开头、
  光标附近的窗口、选区、邻近打开文件的头、诊断；每块都带行范围、理由和 token 数，
  面板里能看见（`[x] 光标附近 · src/app.rs（第 260–320 行 · 光标附近）· 约 120 token`）；
- **隐私**：`.env`、`id_rsa`、`*.pem` 这类文件从来不给；被项目 `.gitignore` 排除的文件
  照给，但整份快照标成 `local_only`，面板上写「仅本机」；
- 未完成：`local_only` 目前只是**标记 + 告知**，真正拦路由的是 ADR-0013 的
  `InferenceRouter`，还没落地；token 预算用的是估算（宽字符 1 字 1 token，其余 4 字节
  1 token），没有接真正的 tokenizer；ADR-0014 §4 说的增量失效（文件没改的部分不重新
  物化）还没做，现在每次都是重新切窗口。

**2026-12-05（阶段 3 的第二块）**

- **语义索引 / embedding 已落地**：新增 crate `crates/inference`
  （`mobius-inference`）放推理后端的接口，索引本身在
  `editor/crates/workspace/src/semantic.rs`；
- **后端是可插拔的**（ADR-0013 §1）：`EmbeddingBackend` 一个接口两个实现——
  **HTTP 后端**（OpenAI 形状的 `/v1/embeddings`，Ollama / LM Studio / llama.cpp 的
  server 都答这个形状，模型跑在那儿）和**词法后端**（进程内算出来的向量，不带模型）。
  配了 `CODEWEAVER_EMBEDDING_URL` 就走前者（可选 `CODEWEAVER_EMBEDDING_MODEL`，
  默认 `nomic-embed-text`），没配就走后者；**走的是哪一个，界面上写着**——
  词法后端不是语言模型，不能让人以为有模型在干活；
- **索引的样子**：文件按 40 行一块切开，块之间重叠 10 行（不让关键的那行被切成两半），
  每块一个向量；**没改的文件不重算**（认大小和修改时间），改动只在增量那一次；
- **索引能落盘**（二进制格式，带版本号；坏了就说坏了，不当成空索引）；
- **界面**：查找面板多了一个模式——**Alt+S「按意思找」**。写一句话，回车，结果是
  离那句话最近的代码块，每条写着行范围和相似度（`第 10–50 行 · 像 82%`）；
  状态栏写着后端是谁（`按意思找到 3 处（后端：词法向量（没有模型））`）；
  「按意思找」出来的结果**不能直接替换**（替换的是写下来的字，不是意思）；
- **在后台建索引**：打开查找面板时就在后台线程上建，窗口不等它；
- 开源对标（先看了别人怎么做）：pgvector+pgvector 源码块、Claude Context（Ollama +
  Milvus）、code-rag-mcp（LM Studio + Qdrant）、mscodebase（LanceDB + llama.cpp）——
  **embedding 模型都在本机另一个进程里跑**（Ollama / LM Studio / llama.cpp server），
  没有人把模型塞进编辑器进程；所以这里的做法也一样：编辑器只管索引、预算和检索，
  模型在别处，接口是可插拔的；
- 未完成：路由（ADR-0013 的 `InferenceRouter`）还没有，所以「本地/远程」的策略暂时
  是「有没有配 `CODEWEAVER_EMBEDDING_URL`」；索引还没有落盘的**自动**位置（能存能读，
  但没人替它决定存哪儿）；10 万行仓库的首轮 ≤ 60 s、增量 ≤ 2 s 这两个验收数字
  **还没有实测**（本机没有 embedding 模型，只有词法后端）。

**2026-12-05（阶段 3 的第三块）**

- **行内补全已落地**：后端在 `editor/crates/inference/src/completion.rs`，交互层在
  `editor/crates/platform/src/services/ai/inline.rs`；
- **问法是 FIM（fill-in-the-middle）**：把光标前的代码和光标后的代码一起发给模型，
  模型写中间。这是开源实现里通行的做法——llama.cpp 的 server、vLLM、LM Studio、
  janas-server 都答这个形状（`POST /v1/completions`，前缀放 `prompt`、后缀放 `suffix`；
  llama.cpp 还有原生的 `POST /infill`）。选了 `/v1/completions` + `suffix`，因为它兼容面最广；
- **模型在别处，不在编辑器进程里**（和这一条原来写的「进程内小模型」不一样，理由在下面）：
  配 `CODEWEAVER_COMPLETION_URL`（可选 `CODEWEAVER_COMPLETION_MODEL`，默认 `local-model`）
  才生效。**没配就什么都不发生**——和 embedding 不一样，这里**没有词法兜底**：代码不是没有
  模型也能算出来的东西，编辑器不自己写代码，也不假装有模型；
- **为什么模型不在编辑器进程里**：路线图这一条原来写的是「进程内小模型」，落地时没有这么做。
  理由是 ADR-0013 §3 自己写的约束（重负载出进程、Windows 的 TDR 看门狗）+ 开源对标的结果
  （llama.cpp / Ollama / LM Studio 没有一个把模型塞进宿主程序，都是独立进程 + HTTP）+
  渲染进程里跑一个推理运行时的代价（显存、驱动崩溃带走整个编辑器进程）。**接口留的是接口**：
  `CompletionBackend` 是 trait，交互层不知道模型在哪跑，所以以后真要做一个进程内的
  wgpu compute 后端，接在同一个 trait 后面就行，交互层一行都不用改。
- **预算**：`CODEWEAVER_COMPLETION_BUDGET_MS`，默认 300 ms。超时的请求直接作废，
  HTTP 请求本身也带这个超时；
- **什么时候问**：打字停下来（去抖 60 ms，窗口每 100 ms 醒一次，所以最迟下一次醒来就问）；
  **一次只问一个**，上一次还在路上就不重复问。答案回来要同时满足三条才显示：
  文本版本没变、光标没动、没超预算；**文本变了就丢掉并重新问一次**（问的是现在这份文本）；
  **迟到了就丢掉、不重问**（一直重试会把模型打满）；
- **什么时候不问**：光标右边同一行超过 8 个字符（那是在改已有的代码，不是在续写）、
  有选区、文本没变过；
- **窗口**：前缀 40 行、后缀 20 行。**不放别的文件的代码**——janas-server 的经验是
  别的文件放在最前面、经常变，会让整段 prompt 重新读一遍；
- **截断规则**：缩进比光标那行浅的地方就是结尾（llama.cpp 的 `n_indent` 是同一条规则），
  最多 20 行，末尾的空行丢掉；
- **按键**：Tab 全收、Shift+Tab 只收第一行、Ctrl+Right 收下一个词、Esc 丢掉。
  语言服务器的弹窗和片段的占位符优先于幽灵文本——那两样是打字的人要的，幽灵文本只是猜测；
- **画法**：幽灵文本（ghost text），用主题里的 `text_ghost` 颜色画在光标处，盖在原文字上，
  和 VS Code 的画法一样；
- 开源对标（先看了别人怎么做）：llama.cpp server 的 `/v1/completions`（带 `suffix`）与
  原生 `/infill`（`input_prefix` / `input_suffix` / `n_indent` / `t_max_predict_ms`）、
  janas-server（`/v1/completions` + `suffix`）、Copilot 式的交互（ghost text、Tab 全收、
  Shift+Tab 收首行、Ctrl+Right 收下一个词、光标右侧 ≤ 8 字符才自动触发）；
- 未完成：**流式没做**，现在是一次拿整段，所以「首 token 早到」这条没有兑现——
  实测 llama.cpp 冷启动后的第一个窗口要 17 s、热窗口 1.5–2.2 s，所以**用本机模型时
  预算要调大**（`CODEWEAVER_COMPLETION_BUDGET_MS=3000` 之类），300 ms 的默认值只对
  足够快的服务有效；**「补全端到端 p95 ≤ 300 ms」这个验收数字还没有实测**
  （本机没有模型服务，也没有接帧统计）；**路由表（`InferenceRouter`）没有**，
  现在只有「有没有配 URL」这一个分支；**没有模型时的界面没有专门入口**，
  只有环境变量这一条路。

**2026-12-05（阶段 2 的第二块 · 阶段 3 的第四、五块）**

这一轮把「GPU 韧性 4 项」和「AI 铺开 ④⑤」一起做完了。两组都遵守同一条纪律：
**不新增一套机制，只把已经有的那套接上**。

### 阶段 2 的第二块：韧性

- **显存配额四类已落地**（`crates/render/src/budget.rs`）：`Use::{Glyphs, Images, Model, Scratch}`、
  `Quotas`、`Ledger`（`charge` / `release` / `reserve` / `degrade` / `take_degradations`）、
  `Degradation`。4 GB 设备的基准表就是 ADR-0012 §3 写的那张（字形 256 MB、
  图像 1 GB、模型 2 GB、临时 512 MB），设备显存更大时按比例放大
  （`CODEWEAVER_GPU_MEMORY_MB` 覆盖总显存，四类各自还有
  `CODEWEAVER_GLYPH_BUDGET_MB` / `CODEWEAVER_TEXTURE_BUDGET_MB` /
  `CODEWEAVER_MODEL_VRAM_MB` / `CODEWEAVER_SCRATCH_BUDGET_MB`）；
  **纹理预算的默认值从 512 MB 改成 1 GB**，为了和这张表对齐；
- **字形配额靠设备的纹理维度上限卡住**：glyphon 的公开 API 不暴露图集尺寸，所以不猜——
  降低设备的 `max_texture_dimension_2d`（wgpu 把 `required_limits` 当成设备 limits），
  图集就长不过配额。字形与模型两类在账本里是**预留**（模型在别的进程里跑，
  编辑器只保证不占它的显存）；
- **多 surface 有了第二个使用者**：`GpuContext::another_surface(window)`（同一个 instance、
  先验 `adapter.is_surface_supported`）与 `Renderer::render_to_texture()`（离屏 target）。
  渲染管线拆成 `prepare_the_frame()` / `draw_into()` / `after_the_frame()`，所以同一帧
  既能画进窗口，也能画进离屏纹理。第二个使用者选的是**「把窗口存成图片」**
  （`window.exportPicture`，Ctrl+Alt+Shift+S）：离屏渲染 → 读回 → 去掉 256 字节行填充 →
  上下翻转 → PNG，落在 `%APPDATA%/CodeWeaver/shots/`；
- **AI 提交方接进了三层调度**（`crates/platform/src/services/ai/gpu_gate.rs`）：
  调度器从 `Renderer` 私有变成 `Arc<Mutex<GpuScheduler>>` 共享，后台线程也能问同一台设备；
  行内补全走交互层（`GHOST_TEXT_COST_MS = 0.2`），语义索引走背景层
  （每个文件 1 ms，`build_with_gate` / `refresh_with_gate`）；
  答案回来了但这一帧交互层没位置时，**不丢答案**，留到下一帧再显示（`offer()`）；
- **帧统计有了门禁**（`crates/render/src/gate.rs`）：报告行多了 `late=`（错过时隙的帧数，
  时隙由 `CODEWEAVER_FRAME_INTERVAL_MS` 定，默认 16.667 ms）和 `adapter=`；
  门禁的判据是路线图 §1 那三条红线里的两条——p95 ≤ 2 ms、掉帧率 ≤ 0.001
  （`CODEWEAVER_GATE_P95_MS` / `CODEWEAVER_GATE_LATE_RATE` 可覆盖）；
- **门禁有三种答案，不是一种**：通过 / 不通过 / **未验证**。软件适配器跑出来的数字判为
  「未验证」——它说明不了硬件，但**不能让它说明不了的东西变成「不通过」**。
  `crates/render/src/bin/frame-stats-gate.rs` 是门禁的可执行程序，`tools/frame-stats-check.ps1`
  是它的薄封装（文件不在 → 未验证 → 退出码 0）；
- **CI 有了软件适配器的路径**：`.github/workflows/window-regression.yml` 里加
  `CODEWEAVER_ADAPTER: software` 与 `CODEWEAVER_FRAME_STATS`，并多一步「帧统计的门禁」。
  adapter 的选择是显式的（`AdapterChoice::{HighPerformance, LowPower, Software}` +
  `CODEWEAVER_ADAPTER`），不再写死 `HighPerformance`。

### 阶段 3 的第四、五块：AI 铺开 ④⑤

- **五个功能都落地了**：选区解释、变更审查、生成提交信息、调试归因、终端建议。
  它们**共用一个动作**（问 agent 一次，答案落在 agent 面板）和**一种材料**
  （`PieceKind::Material`，走 `pending_material` 进上下文，发送成功后清空）；
- **形状是照着 VS Code 的 inline chat 做的**：那是「一个表面 + 多种材料」——
  `/explain`、审查改动、终端命令失败怎么办，都是同一个表面换材料；
  上下文 = 当前文件 + 选区 + 语言。终端建议专门针对「命令失败了怎么办」，
  这一点也照抄了；
- 命令与键位：`editor.explainSelection`（Ctrl+Alt+D）、`git.reviewChanges`（Ctrl+Alt+W）、
  `git.generateCommitMessage`（Ctrl+Alt+Shift+M）、`debug.explainStop`（Ctrl+Alt+I）、
  `terminal.suggestFix`（Ctrl+Alt+Shift+T）；菜单条上多了一个「AI」菜单。
  键位是全仓没被占用的那些——Ctrl+Alt 的字母几乎都被占了（K/J 是冲突里取哪一方，
  A/N/Q/0 是对 agent 提出的改动拍板，C 是上下走上下文，Shift+X 是资源管理器里剪切），
  所以要独占一个字母的那几条再加 Shift；
- **材料是真的**：选区解释带的是选中的代码（没选区就带光标那一行），变更审查带的是
  工作区的 diff，提交信息**优先带暂存区的 diff**（没有暂存才退回工作区），
  调试归因带停住的位置 + 20 条调用栈 + 20 行输出，终端建议带跑过的命令 + 40 行输出；
- **问不出来的时候要说出来**：没有选区、没有改动、没有调试会话、终端里没东西——
  这四种情况在状态栏上说明白（`refuse()`），不是只在 dev log 里留一句。

- 未完成（这一轮没做的）：**显存打满 95% 不崩**这条验收没有实测（没有做故障注入）；
  **「后台层满载时实时层 p95 仍 ≤ 2 ms」没有实测**（门禁现在只判 p95 与掉帧率，
  没有后台层压测脚本）；**帧统计门禁在 CI 里目前判的是「未验证」**——
  软件适配器跑不出硬件的数字，这是设计如此，但意味着红线还没有被真正卡住；
  ADR-0012 §5 说的「设备丢失重建」已有（上一轮），重建走的是**整个丢掉 renderer 再造一个**
  （`rebuild_the_renderer`），所以显存账本**是**复位的——新设备新账本，字形与模型的预留
  重新预留一次；
  阶段 3 剩下的 `InferenceRouter`、补全流式、真 tokenizer、ADR-0014 的增量失效、
  语义索引落盘的自动位置、没有模型时的界面入口，仍然没做
  （`InferenceRouter` 与语义索引落盘分别在下面两块里补上）。

**2026-12-06（阶段 3 的第六块：路由）**

- **`InferenceRouter` 已落地**（ADR-0013 §2）：`editor/crates/inference/src/router.rs`。
  路由表是**配置**——任务类别、端点、模型、在哪台机器上，四个字段，改策略只改一处；
- **三类工作**：`Task::Completion`（行内补全）、`Task::Embedding`（语义索引）、
  `Task::Question`（关于这个地方的问句：选区解释、变更审查、提交信息、调试归因、
  终端建议都走这一类）。这跟开源实现的形状是一样的：Continue 的
  `tabAutocompleteModel` 与 `roles: [chat, edit]` 就是按任务类别分模型；
- **端点的位置由地址决定，不由服务的名字决定**：这是从开源实现里学到的教训——
  Ollama 的同一个服务，权重在本机时叫 `qwen2.5-coder:7b`，在它的云上时叫
  `qwen2.5-coder:7b-cloud`；按名字判断「是不是本地」会把代码送出去而自以为没有。
  所以 `placement_of()` 看地址：`127.0.0.0/8`、`localhost`、`::1` 是本机，
  其余是远程，`localhost.evil.com` 这种只是长得像的不是本机；
- **agent 端点默认算「会出去」**：它是这台机器上的程序，但背后的模型在哪，编辑器
  看不见；用户说它在本机时（`CODEWEAVER_AGENT_LOCAL=1`）才算本机。猜反方向，
  这条承诺就一钱不值；
- **embedding 永远有一条本机的路**：词法向量（进程内算的）。配置了远程的 embedding
  服务就用远程的，没配置就用词法的；**要求数据不许出去时落到词法向量上**——
  索引还能建，只是没模型那么准。界面写着用的是哪一个
  （`nomic-embed-text（远程）` / `词法向量（没有模型，本机）`）；
- **`local_only` 从「标记 + 告知」变成「拦截」**（ADR-0014 §5）：快照标了「仅本机」的
  上下文，遇到不在本机的出口就**不发**，状态栏说清楚为什么并告诉用户怎么改；
  五个 AI 功能的材料走同一条门——材料来自被项目排除在外（`.gitignore`）的文件时，
  材料本身也标成「仅本机」；**行内补全走同一道门**（这一处不说话：交互层不打断
  正在打字的人）；
- 两个后端现在都从路由表拿端点，不再是「配了 URL 就有，没配就没有」；
- 未完成：ADR-0013 §2 的四个输入里，**模型规模**（tiny / large）和**设备状态**
  （显存余量、是否电池供电）还没有进表；`complete` 仍然不是流式的；
  **「重负载出进程」没有做**；ADR-0013 §6 的「遥测不含内容」里的路由维度
  （本地/远程、token 数、耗时）**没有接进遥测**。

**2026-12-06（阶段 3 的第七块：语义索引落盘）**

- **索引落在哪儿定了**：跟着设置文件走，但**每个工程一个文件夹**——
  `%APPDATA%/CodeWeaver/workspaces/<工程哈希>/semantic.index`（见下面第八块）。
  它是**编辑器的缓存**，不是工程的一部分：放进工程里，工程可能是只读的，
  也可能被 git 跟踪；
- **启动时读回来**：文件不在**不是错**（第一次运行本来就没有）；**在但是坏的要说出来**
  （`语义索引 … 读不出来：…` 进启动时的状态栏）——坏缓存会被丢掉重建，而重建整个工程
  是要时间的；
- **写盘在后台线程上**：`SemanticIndex::save_to` 是原子写（先写临时文件再改名，读者
  不会读到半个索引）；窗口不等一个几兆的文件，写不下来的原因经共享槽
  `SharedSemanticIndex::say_the_problem` 回传，`pump_search` 写进状态栏；
- **建好之后写，刷新之后也写**（缓存要新）：刷新读到一半也不要紧——写下去的那份只记了
  读过的文件，没读的下次启动的刷新会补上，所以它不会被当成完整的用；
- **磁盘上的副本是缓存不是真相**：启动读回来之后**照样做增量刷新**（认大小和修改时间），
  工程改了不用手动删这个文件；判断「这份缓存还有没有用」看两样——根目录一样、
  后端的向量维度一样，否则整份重建；
- 落点：`crates/platform/src/app/language/mod.rs` 的 `the_path_of_the_semantic_index()` /
  `the_semantic_index_of()` / `start_the_semantic_index()`；
  `crates/platform/src/ui/search.rs` 的 `SharedSemanticIndex`（从 type alias 变成 struct，
  多带一个「写不下来的理由」的槽）；
- 未完成：ADR-0014 的**增量失效**（上下文快照不会因为文件变了而重算）；
  **没有模型时的界面入口**、补全流式、真 tokenizer 仍然没做。

**2026-12-06（阶段 3 的第八块：每个工程一份缓存）**

- **缓存按工程分目录了**：`%APPDATA%/CodeWeaver/workspaces/<工程哈希>/semantic.index`。
  这不是整理癖，这是缓存值得留下的前提：只有一份缓存时，打开另一个工程就把原来那份
  扔了，下次开回第一个工程还是从零开始；
- **形状是照着 VS Code 抄的**：它的工作区索引放在 `workspaceStorage/<工作区哈希>/`，
  每个工作区一份（`vscode-docs` 的 workspace-context 文档）；Context AI 那个 VS Code
  扩展也是「每个 workspace 一条索引管线、一份缓存、一个 Qdrant collection」。
  位置在**编辑器自己的存储区**，不在工程里——这条两边一致；
- **工程的名字是根目录的哈希**（FNV-1a，`crates/workspace/src/cache.rs`）：每台机器、
  每次运行都一样，昨天写下的今天还找得到。哈希用的是**真实路径**
  （`canonicalize`），所以同一个文件夹从两个写法进来只有一份缓存；
- **两个工程不会撞**：哈希一样也不要紧——索引自己记着它是哪些根目录做的
  （`index.roots()`），对不上就丢掉重建。撞名的概率是 2⁻⁶⁴，
  但**万一撞了也不会读错**；
- **工程的身份要在启动时就算对**：启动时读缓存用的根目录，和后来写缓存用的根目录，
  必须是同一个答案——所以有 `the_roots_of_the_project()` 这一个函数两处用：
  普通文件是「往上找到有清单的文件夹」，工作区文件是**它自己点的那些文件夹**
  （文件夹所在目录不是工程）。有测试盯着这条：`the_project_of_the_file_is_the_project_the_editor_searches`；
- **`save_to` 会先把文件夹建出来**：缓存的文件夹是第一次写的时候才有的，
  没有它原子写会直接失败；
- 落点：`crates/workspace/src/cache.rs`（新增：文件夹的名字与位置）、
  `crates/workspace/src/semantic.rs`（`THE_FILE`、`save_to` 建文件夹）、
  `crates/platform/src/lib.rs`（自由函数 `the_roots_of_the_project()` / `the_semantic_index_of()`）、
  `crates/platform/src/app/language/mod.rs`（`the_path_of_the_semantic_index()` /
  `start_the_semantic_index()`）；
- **符号索引也搬进来了**：同一个文件夹里现在有两个缓存——
  `semantic.index`（向量）和 `symbol-index.txt`（符号）。符号索引的形状和语义索引
  一样，之前它还是全局的一份（`symbol-index.txt` 在设置文件旁边），打开另一个工程
  就被覆盖；现在各工程各有一份。`SymbolIndex::save_to` 同样会先建文件夹；
- 未完成：**工程改名或移动会丢缓存**（哈希跟着路径走，和 VS Code 一样）；
  上一版放在设置文件旁边的那个 `semantic.index` 和 `symbol-index.txt`
  成了没人读的旧文件（缓存，删了也没事）；ADR-0014 的增量失效、
  没有模型时的界面入口、补全流式、真 tokenizer 仍然没做。

**2026-12-06（阶段 2 的验收：故障注入）**

阶段 2 的验收有三条红线，此前**一次都没有实测过**——只有代码，没有数字。现在有了：

| 验收 | 数字 | 在哪量 |
|---|---|---|
| 显存打满 95% 不崩 | `taken=70 refused=120 degraded=120 alive=true` | 演练（无窗口） |
| 后台层满载时实时层 p95 ≤ 2 ms | `frames=1200 realtime_p95_ms=1.500 violations=0 deferred=1200 overcharged=0` | 演练（无窗口） |
| 人为触发设备丢失后 2 秒内恢复 | `lost=true recovered=true recovery_ms=51.2`（硬件）/ `26.0`（软件适配器） | 演练（无窗口） |
| 恢复时**不丢未保存的内容** | 窗口级检查：`tools/device-loss-check.ps1` | 窗口（有窗口，CI 跑） |

- **演练是无头的**：`crates/render/src/fault.rs` 三个演练（显存 / 调度 / 设备）+
  `crates/render/src/bin/fault-drill.rs`（退出码 0/1/2，`--report` 写文件），
  CI 里跑（`tools/fault-drill-check.ps1`，软件适配器）。**演练测的是编辑器该负责的那一半**：
  不合脚的显存请求被拒绝并降级（不崩）、设备真被销毁后能再造一个、后台层满载不吃实时层的份额；
- **设备丢失是真故障**：`wgpu::Device::destroy()` 真销毁设备，靠生产用的 `DeviceLoss` 回调听到，
  不是打标志模拟。演练和编辑器**共用同一条设备创建的路**（`make_the_device` / `make_the_ledger`），
  否则测的是另一台设备；
- **窗口级检查补上「没保存的内容」那一半**：演练量不到窗口，所以另有一个检查在**真窗口**里
  做这件事——`CODEWEAVER_FAULT_DEVICE_LOSS` 命名「出现即触发」的文件，
  `CODEWEAVER_FAULT_REPORT` 命名报告的落点；编辑器触发时**先把一段没保存的文字写进屏幕上的
  文档**（走编辑器自己写字的那条路），再销毁设备。检查读三样：编辑器写的报告、
  窗口的像素（画回来了没有、那段文字还在不在）、磁盘上的文件（那段文字确实没被保存）；
  **它不点也不按键**，所以在 CI 的 runner 上也判得了；
- **顺带补上恢复路径真正缺的两块**（ADR-0012 §5）：
  ① wgpu 的设备丢失回调**只在 poll 的时候才响**，编辑器现在每 100 ms 问一次设备还在不在
  （`Renderer::poll_the_device`）——没有这个 poll，编辑器会一直往死设备上画；
  ② wgpu **默认把没接住的错误当致命错误**（直接 panic），设备一丢第一帧就带走整个编辑器，
  恢复路径根本没机会跑；现在设备一建好就装了自己的错误处理器（`on_uncaptured_error`），
  错误写进日志；
- **没变的**：帧统计门禁在 CI 里仍判「未验证」（软件适配器跑不出硬件的 GPU 时间），
  这是设计如此——**演练量的是编辑器的纪律，不是硬件的 GPU 时间**，两件事不要混；
- 未完成：演练的显存用例是**账本**打满，不是驱动真的 OOM（那要一张真的快满的卡）；
  窗口级检查目前只覆盖设备丢失这一种故障，显存打满与后台层满载还没有窗口级版本。

**2026-12-06（阶段 3 的第九块：模型有了入口，补全成了流）**

这一轮补上的是路线图里明写没做的两件：**没有模型时的界面入口**和**补全流式**。

- **模型有了界面入口**（ADR-0013 §2）：设置页多了一个「AI」分类，四项设置——
  `ai.completionUrl`、`ai.completionModel`、`ai.embeddingUrl`、`ai.embeddingModel`；
  设置页第一次有了**可以写字的框**（`Control::Text`）：回车开始写，回车留下，
  Esc 丢掉，写坏了回车能改回来；
- **人写的比环境变量靠前**：路由表里，**人写的**端点排在环境变量前面
  （`Router::from_env_and`），环境变量还在后面兜着，脚本照旧能用；
- **改完就生效**：改了端点，行内补全的模型立刻换过去（`Inline::set_backend`），
  状态栏写出**是哪个模型、数据落在哪里**（`qwen（本机）` / `qwen（远程）`）——
  判据是**地址**，不是服务的名字；
- **语义索引也听设置的**：索引和「按意思找」走同一个端点；没配模型时仍然是
  词法向量（本机，没有模型），界面照旧说清楚是谁答的；
- **补全是流式的**（`complete_in_pieces`）：请求带 `stream: true`，按 SSE 的
  `data:` 行读，**一块一块**交给界面，幽灵文本**边来边长**；服务器不懂
  `stream` 字段就退回整块（一次读完），别的后端不受影响（默认实现就是整块）；
- **窗口醒得勤一点**：答案在路上时，事件循环 16 ms 醒一次（平时 100 ms），
  幽灵文本才显得上是「在写」而不是「在等」；
- 未完成：补全的**首 token 延迟**还没有实测（本机没有模型服务）；路由表还缺
  **模型规模**与**设备状态**两个输入；推理的**重负载出进程**仍然没做；
  遥测里仍然没有**路由维度**（本地/远程、token、耗时）；ADR-0014 的**增量失效**
  与**真 tokenizer**也仍然没做。

**2026-12-06（阶段 3 的第十块：路由表补齐、真 token、增量失效、重负载出进程、遥测接路由维度）**

这一轮补的是上一条里点名的五件没做的：真 tokenizer、上下文快照增量失效、路由表的
模型规模与设备状态、推理重负载出进程、遥测接路由维度。

- **真 token 边界索引**（`editor/crates/text/src/tokens.rs`）：预算以前是**估**的
  （宽字符 1 个 + 其余每 4 字节 1 个），估的数会飘。现在有的是**边界索引**：
  每个 token 从哪个字节开始、token 有几个。规则和各家代码 tokenizer 一致——单词每
  4 个字符 1 个、宽字符 1 个 1 个、一串空白算 1 个、标点 1 个 1 个。**这不是模型
  数出来的数**（模型词表不是编辑器的东西），是**差不多准而且每次一样**的数——
  预算要的是后者。`context` crate 的预算、裁剪、截断标记全改用它；
- **上下文快照增量失效**（ADR-0014 §4）：`Buffer` 记着**改过哪里**（有界的变更日志），
  能回答「上次记下的那一段，现在在哪」「那一段的文字是不是还是那一段」——
  写在前面就整体挪动、写在后面就原地不动、**写进里面就是没有诚实的答案**（返回
  「没有」，不猜）。组装器因此有缓存：**没变的片段不重新读，也不重新数 token**
  （数 token 是这里最贵的一步）；
- **路由表补两个输入**（ADR-0013 §2）：`Route` 有了**模型规模**（从模型名字读：
  `qwen2.5-coder:7b` 是 large；名字里没尺寸的按 tiny，**不知道大的不拒掉**），
  路由器多了**设备状态**这个输入——**显存余量**（Windows 走 DXGI 问驱动，
  「预算 − 已用」）、**是否电池供电**（`GetSystemPowerStatus`）、**有没有设备**。
  装不下就**不用这条路并说清楚为什么**（`DoesNotFit` / `OnBattery` / `NoBackend`），
  机器在用电池时不派重活（补全轻、索引和问句重）；
- **重负载出进程**（ADR-0013 §3）：语义索引的构建（整工程批量 embedding，会占住
  显卡几秒）现在**在编辑器自己的程序里做**——父进程起自己、带一个隐藏词
  `--build-semantic-index`，子进程建好索引原子写盘就结束，父进程读回来。
  **起不来就退回进程内建**，并在状态栏说明原因。短活（补全、问句）留在进程内；
- **遥测接路由维度**（ADR-0013 §6）：记的是**事实不是内容**——任务类别
  （completion/embedding/question）、**本地还是远程**（按地址判）、token 数、
  耗时、是否作废。**不记 prompt、不记代码、不记文件路径**。三个来源：行内补全、
  问句、语义索引；
- 落点：`editor/crates/text/src/tokens.rs`、`editor/crates/context/src/lib.rs`、
  `editor/crates/inference/src/router.rs`、`editor/crates/platform/src/services/ai/device.rs`、
  `editor/crates/platform/src/services/language/index_process.rs`、
  `editor/crates/platform/src/services/diagnostics/telemetry.rs`；
- 未完成：**补全的首 token 延迟**、**10 万行索引的 60 s / 2 s** 这两个验收数字
  **仍然没有实测**（本机没有模型服务，只有词法后端）；**增量的语义索引还在进程内的
  后台线程**（只读变了的文件，通常不到一秒，没有出进程的必要）；**遥测的等级
  默认是 off**，上面这些维度只有把 `telemetry.telemetryLevel` 调成 `all` 才会落盘。

**2026-12-06（机密服务、Wasm 扩展、许可证 CI）**

这一轮补的是**计划 §5.1 / §6 / §13 与 §8.3 里点名但没有做的三件事**。

### 机密服务

- **机密是本机的**（新 ADR-0015）：值用 **Windows 的账号加密**（DPAPI）存进
  `%APPDATA%\CodeWeaver\secrets.json`，文件里没有明文，换账号或换机器都打不开；
- **出本机之前换成名字**：`token is ghp_abc…` → `token is {github.token}`。
  替换发生在**两处**：上下文快照的每一块（`context::build_snapshot` 的 `mask`）
  与五条 AI 功能的材料。**面板里显示的就是模型会收到的**；
- **只换编辑器知道的值**：不在机密库里的值不动，编辑器不知道那是什么，猜比不动更糟；
  短于四个字符的值也不换（一个字母的 token 会把整篇文章变成 `{name}`）；
- **进程拿得到**：编辑器起的终端与任务拿到环境变量，`github.token` 是 `GITHUB_TOKEN`；
  两个名字变成同一个变量时**是错误，要说出来**；
- **设置页有「机密」分类**：每条机密一行，**值永远不显示**（圆点），名字显示；
  空值表示把这个机密拿掉；
- 落点：`editor/crates/workspace/src/secrets.rs`、
  `editor/crates/platform/src/services/filesystem/secrets.rs`、
  `editor/crates/platform/src/ui/settings_ui.rs`（`Control::Secret`）。

### Wasm 扩展

- **清单多了一个 `runtime` 字段**（可选，默认 `process`）：写 `"wasm"` 的扩展跑成
  编辑器里的 wasmtime 模块，**说同一套 JSON-RPC、过同一道权限门**；
- **隔离更紧**：只看得到**自己的文件夹**（唯一的 WASI preopen）、**没有网络**
  （WASI preview1 没有 socket）、**不能起进程**、**拿不到编辑器进程的环境**
  （那里面有人的密钥）；
- **API 版本 0.2.0 → 0.3.0**：加字段是向后兼容的，老清单不用改；
- 落点：`editor/crates/extension-host/src/wasm.rs`、`editor/crates/extension-host/src/hosts.rs`
  （`Host` 枚举，平台按 runtime 分派）、`editor/crates/extensions/src/manifest.rs`。

### 第三方依赖清单与许可证 CI

- `third_party/manifest.toml` 列出 76 条直接依赖与 11 条仓库内的第三方代码；
  `third_party/license-policy.toml` 是策略（放行 / 要人看一眼 / 禁用）；
- `tools/license-check.ps1` 检查三件事：清单与 `Cargo.lock` 是否对得上、许可证是否合规、
  来源是否可信；三种结论 **通过 / 失败 / 本机无法验证**（0 / 1 / 2）；
- CI：`.github/workflows/license.yml`，失败即失败；
- **未完成**：`streaming_diff` 的 **GPL-3.0-or-later** 现在只是「要看一眼」——
  产品是 Proprietary，混用 GPL 是实质性问题，发布前要定；4 个 git 来源只被标记，
  没有硬失败。
