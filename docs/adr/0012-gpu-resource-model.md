# ADR-0012：GPU 是共享资源——一个设备、三层队列、显存配额与可恢复的设备丢失

- 状态：已接受
- 日期：2026-12-05
- 适用范围：`editor/crates/render`、`editor/crates/platform`、`editor/crates/agent-acp`、
  `editor/crates/agent-ui`；路线见 [`docs/GPU_AI_ROADMAP.md`](../GPU_AI_ROADMAP.md)

## 背景

在此之前，GPU 在编辑器里只有一个使用者：把一帧画到窗口上。因此渲染层可以按最省事的
方式组织——`Renderer::new` 自己建 `Instance`、`Adapter`、`Device`、`Queue`
（[render/src/lib.rs](../../crates/render/src/lib.rs)），窗口的 surface 用
`PresentMode::Fifo` 写死，渲染通道的 `timestamp_writes` 是 `None`，设备丢失没有重建
路径（只有 surface 的 `Lost` / `Outdated` 会重新 `configure`）。

把 GPU 与 AI 放到优先位置之后，使用者从 1 个变成了 5 个：

1. 帧渲染（已有）；
2. 交互层推理（行内补全、hover 解释）；
3. 背景层推理（索引、embedding、批量分析）；
4. 视频解码与合成（预览）；
5. 可选的 3D 视口（游戏开发场景，暂不支持）。

这五者要共用同一个显存池、同一个提交队列、同一份设备能力。**现有的按"一个窗口一套
设备"组织的代码撑不住**，而且缺三样东西：没有 GPU 计时（任何判断都只能猜）、没有显存
预算（超额就是 `OutOfMemory`）、没有设备丢失恢复（一次驱动重置带走整个进程）。

实测基线（`crates/render/examples/gpu_probe.rs`，RTX 500 Ada Laptop，4 GB 显存）：

| 用例 | GPU 耗时 |
|---|---|
| 10k 个矩形（1080p 与 4K 一样） | 0.07 ms |
| 100k 个矩形 | 0.66 ms |
| 1M 个矩形 | 6.9 ms |

结论很明确：**渲染不是瓶颈，余量在 500 倍量级；瓶颈在"谁来用、用多少、什么时候用"。**
所以这份 ADR 定的不是渲染优化，而是资源模型。

## 决策

### 1. 一个进程一个 `GpuContext`

`Instance`、`Adapter`、`Device`、`Queue` 由一个新的 `GpuContext` 拥有，`Renderer` 只持有
引用。窗口的 surface、离屏 target、未来的纹理注册表都从这个上下文领取资源。

一个进程只建一次设备，理由有三条：

- 显存是**同一块**：两套 device 各自以为自己独占，配额就没法算；
- 管线、着色器、图集可以在多个 surface 之间共享，第二次建窗口不必重新编译；
- 设备能力（是否支持时间戳、最大缓冲）只需要探测一次。

### 2. 三层队列，按截止时间调度

| 层 | 工作 | 预算 | 可丢弃 | 规则 |
|---|---|---|---|---|
| 实时 | 画帧、光标、滚动 | ≤ 4 ms GPU/帧 | 否 | 最高优先级，其余层让路 |
| 交互 | 补全、hover、语义高亮 | ≤ 300 ms 端到端 | **是** | 超时即取消 |
| 背景 | 索引、embedding、批量分析 | 分钟级 | 是 | 只在实时层空闲时跑 |

两条硬规则：

- **单次提交不超过 4 ms。** 一是让交互层在两次提交之间有机会插进来；二是远离 Windows
  的 TDR 看门狗（约 2 秒无响应就重置设备）。长任务必须自己切块。
- **交互层请求带取消令牌。** 用户继续打字时，正在算的补全应当被扔掉，而不是算完再丢。

### 3. 显存按用途配额，超额降级而不是崩溃

四类配额，由 `GpuContext` 记账，超额的请求按 LRU 淘汰并发出降级事件：

| 用途 | 上限 | 超额时 |
|---|---|---|
| 字形图集 | 256 MB | 淘汰最久未用的字号 |
| 图像/视频帧 | 1 GB | 降采样或丢弃远处的帧 |
| 模型权重与 KV cache | 2 GB | 拒绝加载，路由到远程后端 |
| 临时缓冲 | 512 MB | 复用池 |

配额是**策略**，不是常量：设备只有 4 GB 时按上表，24 GB 时按比例放大并在启动时写进日志。
关键是"超额有明确后果"，而不是某个 `create_texture` 突然失败。

### 4. 设备能力探测与 adapter 选择

启动时记录 adapter、后端、驱动版本、特性（尤其是 `TIMESTAMP_QUERY`）、显存；选择 adapter
时显式排除"用核显跑模型"这种组合。笔记本电脑的混合显卡会让 `HighPerformance` 落到哪张
卡上变得不可预期，必须由策略决定而不是听天由命。

### 5. 设备丢失必须可恢复

所有 GPU 资源通过句柄访问，`GpuContext` 可以整体重建：设备丢失 → 丢弃句柄 → 重新建
device → 重新创建管线与图集 → 请求一次全量重绘。

未保存的内容不在 GPU 里（`hot-exit` 已有落盘），所以重建不会丢用户的工作；要丢的只是
缓存，重建后重新算。

### 6. GPU 计时成为产品的一部分，而不是临时脚本

时间戳查询常驻渲染通道（`timestamp_writes`），环形读回，按窗口聚合 p50/p95，写进诊断
文件。CI 门禁读这份文件。

没有这个，所有"GPU 优先"的讨论都没有共同语言——上一轮的 `gpu_probe` 只能回答"硬件多快"，
回答不了"这一版比上一版慢了多少"。

## 后果

- `Renderer` 变薄：它不再拥有设备，只消费 `FrameScene` 和 `GpuContext`。
- `PresentMode` 变成配置项。`Fifo` 保证不撕裂但把帧时间下界锁在刷新间隔；诊断和
  低延迟模式需要 `Mailbox` / `Immediate`。
- 测量本身有成本：每次读回要等 GPU，所以计时只在诊断模式打开，默认关闭。
- CI 需要一条**没有显卡**也能跑的路径（软件适配器或跳过 GPU 断言），否则"GPU 优先"会
  把回归绑在特定硬件上。
- 新增 `GpuContext`、配额表、取消令牌、设备丢失重建四块代码，是这份 ADR 的主要成本。

## 落地（2026-12-05）

这份 ADR 的六条决策各自落在哪里：

| 决策 | 落点 |
|---|---|
| §1 一个进程一个 `GpuContext` | `crates/render/src/gpu.rs`：`GpuContext` 持有 `Instance`/`Adapter`/`Device`/`Queue`；`Renderer` 只借 |
| §2 三层队列 | `crates/render/src/schedule.rs`；提交方入口是 `crates/platform/src/services/ai/gpu_gate.rs` 的 `GpuGate`（行内补全走交互层，语义索引走背景层） |
| §3 显存四类配额 | `crates/render/src/budget.rs`：`Use::{Glyphs, Images, Model, Scratch}` + `Quotas` + `Ledger`；4 GB 设备的表就是 §3 那张，设备更大按比例放大 |
| §4 adapter 显式化 | `AdapterChoice::{HighPerformance, LowPower, Software}` + `CODEWEAVER_ADAPTER`，不再写死 `HighPerformance` |
| §5 设备丢失可恢复 | 设备丢失回调 → 丢弃整个 renderer → 重建 device/管线/图集 → 请求全量重绘；每 100 ms poll 一次设备（`Renderer::poll_the_device`），没接住的 GPU 错误写进日志而不是带走进程（`make_the_device` 里的 `on_uncaptured_error`） |
| §6 GPU 计时成为产品的一部分 | `crates/render/src/frame_stats.rs` 写报告，`crates/render/src/gate.rs` 判门禁，CI 读它 |

两处实现上的偏差，值得写下来：

- **字形配额不是靠「数图集占了多少字节」卡住的。** glyphon 的公开 `TextAtlas` 不暴露
  图集尺寸（`size` / `num_channels` / `max_texture_dimension_2d` 都在 `pub(crate)` 的
  `InnerAtlas` 上），所以编辑器无法记账。改用的办法是**降低设备的
  `max_texture_dimension_2d`**：wgpu-core 把 `required_limits` 直接当成设备的 limits，
  于是图集在物理上长不过配额。配额因此是「设备能给的」而不是「编辑器猜的」。
- **帧统计门禁有第三种答案：「未验证」。** §6 说的「CI 需要一条没有显卡也能跑的路径」
  落地后，软件适配器跑出来的数字判为**未验证**而不是通过或失败——它说明不了硬件。
  门禁因此有三种状态：通过、不通过、**未验证**（`Verdict::measured`）。把「没量到」
  判成「不通过」会让 CI 变成永远红的噪声；判成「通过」则是撒谎。
- **设备丢失要有人去问，而且问的时候不能 panic。** wgpu 的设备丢失回调**只在设备被
  poll 的时候**才被调用：编辑器每 100 ms 问一次「设备还在吗」
  （`Renderer::poll_the_device`），没有这个 poll，回调永远不会响，编辑器会一直往
  一台死设备上画，看起来还活着。而 wgpu **默认把没接住的错误当致命错误**
  （`default_error_handler` 直接 `panic!`）：设备丢了之后的第一帧会把整个编辑器
  带走，恢复路径根本没机会跑。现在设备一建好就装了自己的错误处理器
  （`on_uncaptured_error`），错误写进日志而不是带走进程。
  **光有重建路径不够**：没人问就永远不知道设备没了，知道了但先 panic 了也来不及重建。

## 故障注入（2026-12-06）

§2 的验收有三条红线，其中两条说的是「设备出事的时候编辑器怎么办」。它们此前
**一次都没有实测过**——只有代码，没有数字。现在有了两层：

| 层 | 在哪 | 量什么 | 能不能在 CI 里跑 |
|---|---|---|---|
| 演练（无窗口） | `crates/render/src/fault.rs` + `crates/render/src/bin/fault-drill.rs` | 显存打满 95% 不崩；后台层满载不吃实时层的份额；设备真被销毁后能再造一个 | 能（软件适配器） |
| 窗口检查（有窗口） | `tools/device-loss-check.ps1` | 设备真被销毁后，窗口在 2 秒内画回来，而且**没保存的内容还在** | 能（它不点也不按键） |

演练和编辑器**共用同一条设备创建的路**（`make_the_device` / `make_the_ledger`），
否则测的是另一台设备。设备的丢失是**真的**：`wgpu::Device::destroy()` 真销毁设备，
靠生产用的 `DeviceLoss` 回调听到，不是打标志模拟。

窗口检查靠环境变量布置故障（`CODEWEAVER_FAULT_DEVICE_LOSS` 命名「出现即触发」的
文件，`CODEWEAVER_FAULT_REPORT` 命名报告的落点），编辑器里的接线在
`crates/platform/src/fault.rs`。故障触发时编辑器会**先把一段没保存的文字写进屏幕上的
文档**（走的是编辑器自己写字的那条路），再销毁设备——否则「没保存的内容有没有丢」
这个问题没有对象。检查读三样东西：编辑器写的报告（丢了没有、多久回来）、
窗口的像素（画回来了没有、那段文字还在不在）、磁盘上的文件（那段文字确实没被保存）。

## 被否决的方案

- **每个功能各建一套 device**：显存无法统一记账，管线无法共享，第二次建窗口要重编所有
  着色器；而且两套 device 抢同一块显存时，谁先 OOM 是不确定的。
- **先做 `FrameScene.images[]`，调度以后再说**：图像通道会让视频与视口立刻可用，但它
  同时把显存压力引进来；没有配额与队列，第一批接入的功能就会互相踩。顺序应当是
  "先能量、再通道"。
- **把配额交给驱动**：驱动只会失败，不会告诉调用方"该淘汰谁"。配额必须是应用层策略。
- **用 `PresentMode::Fifo` 掩盖卡顿**：VSync 让掉帧看起来"稳定地慢"，反而掩盖了真正的
  延迟问题；延迟要单独测量，不能靠刷新率兜底。
- **用训练负载来验证设备韧性**：训练在当前硬件上不可行（4 GB 显存），验证设备丢失应该
  用可控的人为重置，而不是真的跑一个会超时的任务。
