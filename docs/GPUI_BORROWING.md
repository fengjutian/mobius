# 从 GPUI 借鉴 UI 架构

## 目的

Möbius Editor 继续使用 `winit + wgpu`，不把 GPUI 加入依赖，也不复制它的类型、
宏、组件或调度器实现。本轮工作的目标是吸收 GPUI 已验证过的架构原则，减少
`platform` 中分散的重绘、输入和组件生命周期逻辑，同时保持现有文本模型、
`FrameScene` 和渲染边界不变。

本文件描述实施顺序；已经接受的技术决策仍以
[ADR-0002](adr/0002-wgpu-rendering.md) 和 [ADR-0005](adr/0005-ui-layer.md) 为准。

## 借鉴边界

借鉴以下原则：

- 持久状态只有一个明确拥有者，UI 主线程串行修改它；
- 状态修改显式报告失效，事件处理器不随处直接要求窗口重绘；
- 后台任务只产生结果，结果回到主线程后才修改 UI 状态；
- 普通控件按布局、命中测试、绘制三个阶段工作；
- 每帧场景是可丢弃的纯数据，GPU 资源继续由渲染器持有；
- 原始输入尽早转换为逻辑 Action，快捷键、菜单和命令面板共用同一入口；
- 大列表只构建可见项，正文编辑器继续使用专用的视口布局。

不做以下事情：

- 不引入 `gpui` 或 `gpui_platform` crate；
- 不建立第二套渲染后端；
- 不在公共 API 中出现 GPUI 类型；
- 不用通用 Flex 布局替换正文的 `TextLayout`；
- 不让 UI 组件直接访问文件系统、进程、`wgpu::Device`、`Workspace` 或 Agent
  传输层；
- 不为了模仿 GPUI 而把所有业务对象包装成 Entity。

## 目标分层

```text
持久状态（Workbench / Panel / EditorViewState）
                    |
                    v
              View 构建函数
                    |
                    v
            临时 Element / LayoutNode
          layout + hit test + accessibility
                    |
                    v
                FrameScene
                    |
                    v
                 Renderer
```

`FrameScene` 继续只包含绘制数据。`Renderer` 不得持有 Buffer、Workspace、面板
模型或 Agent 会话。`editor-core` 继续独立于 winit 和 wgpu。

## 阶段 1：统一失效调度

### 状态

进行中。窗口事件已完成第一轮迁移：`window_events.rs` 不再直接调用
`Window::request_redraw`，统一通过窗口失效入口请求下一帧。后台任务主动唤醒和
按组件缓存布局仍属于后续切片。

### 设计

每个窗口保存一个可合并的失效级别：

```text
None < Paint < Layout
```

- `Paint`：几何不变，只需重新生成并提交场景；
- `Layout`：尺寸、字体、内容结构或可见范围变化，需要重新布局；
- 多个请求合并为最强的一个，winit 只需要收到一次 `request_redraw`；
- 一帧开始时取走 pending 状态。该帧中产生的新失效保留给下一帧。

第一切片接入全窗口重绘、新窗口首帧和重绘回调。窗口事件已经逐组迁移
`window_events.rs` 中的直接 `request_redraw()`，并按操作标注失效级别。语义树
开始独立缓存时再增加 `Accessibility` 级别；当前语义树随窗口状态即时生成，不应
提前引入一个没有不同执行行为的枚举值。
在所有调用迁完以前，直接调用仍然允许，以免一次机械修改掩盖行为变化。

### 验收

- 失效级别的合并有无窗口测试；
- 连续请求不会降低已经挂起的失效级别；
- 重绘开始时能取走并清空旧请求；
- 现有 platform 测试通过；
- 迁移完成后，业务事件处理代码不再直接调用 `Window::request_redraw`。

## 阶段 2：主线程任务与唤醒

为后台结果建立统一的主线程投递入口，通过 winit 用户事件唤醒事件循环。逐步替代
`about_to_wait` 中为了轮询 channel 而设置的周期性唤醒。任务完成后只投递结果，
结果应用和失效请求都发生在 UI 主线程。

状态：已完成，保留定时 pump 作为发送失败时的容错。事件循环使用本项目的
`AppEvent`，资源管理器的后台文件读取是
第一个接入者：工作线程仍通过原有 channel 传递文件结果，只用
`BackgroundReady` 唤醒 UI；UI 主线程收到事件后取结果并请求下一帧。定时轮询暂时
保留，作为尚未迁移服务的通路和事件发送失败时的容错。

语法高亮是第二个接入者。`mobius-syntax::SyntaxWorker` 接受一个不携带 UI 类型的
线程安全 wake 回调，结果成功进入 channel 后调用它；platform 在事件循环创建后把
该回调绑定到 `BackgroundReady`。结果和版本检查仍通过原有 `poll` / `pump_syntax`
路径完成，worker 不持有窗口、场景或 winit 类型。

LSP 是第三个接入者。`mobius-lsp::Client` 用共享 wake slot 允许进程启动后再安装
回调；reader 每次把一个协议帧分发到既有结果 channel 后唤醒 UI，服务器断开并
结束 pending 请求时也会唤醒。platform 在启动事件循环时给已有服务器安装回调，
也给运行中由扩展启动的新服务器安装回调。JSON-RPC 数据不进入 `AppEvent`，仍由
`pump_lsp` 在 UI 主线程统一应用。

Agent 是第四个接入者。`mobius-agent-acp::Client` 与 LSP 一样只保存通用 wake
回调；reader 分发流式消息、工具调用、权限请求、用量或断连事件后唤醒 UI。Agent
进程与会话的首次启动仍在后台线程完成，该线程交回答案时也发送
`BackgroundReady`；UI 接管会话后再给 ACP client 安装流式 wake。会话事件仍由
`AgentSession::pump` 在 UI 主线程应用到面板。

任务与终端是第五批接入者。进程 stdout/stderr reader、退出监视线程和 PTY reader
在共享状态更新后调用通用 wake 回调；platform 创建任务或终端时把回调绑定到
`BackgroundReady`。事件本身不携带输出，`pump_task` / `pump_terminal` 仍在 UI
主线程读取快照、运行 problem matcher、更新终端光标和决定是否失效窗口。

扩展安装、升级、降级和市场索引加载是第六批接入者。网络或磁盘线程先把结果写入
原有 channel，再发送 `BackgroundReady`；`pump_extension_install` 与
`pump_extension_market` 仍只在 UI 主线程更新扩展列表、面板状态和提示文字。

扩展 Grammar Loader 与扩展 Host 是第七批接入者。语法编译完成、独立进程 Host
读到协议行、Wasm Host 写出 stdout/stderr 或结束、扩展网络请求完成后都会主动唤醒
UI。进程 Host 与 Wasm Host 共用 `Host::set_wake`，platform 不需要知道运行方式；
语法注册、Host 消息处理和权限判断仍在对应的 UI 主线程 pump 中完成。

全文搜索、语义搜索与工程符号索引是第八批接入者。搜索面板保存通用 wake 回调，
每次后台搜索结果入队后通知 UI；符号面板在启动索引线程前取得回调，避免小工程的
索引在线程安装回调前完成。结果筛选、索引持久化和界面状态更新仍由
`pump_search` / `pump_symbol_panel` 在 UI 主线程完成。

Debug Adapter 是第九批接入者。DAP reader 每分发一个完整协议帧后唤醒 UI，适配器
断开并写入 `Disconnected` 事件后也会通知；platform 在创建调试会话时安装回调。
握手、断点、线程、栈帧、变量、求值和补全仍由 `Debugger::pump` 在 UI 主线程推进。

Git 面板查询、仓库克隆和远程仓库请求是第十批接入者。三个后台线程都先把结果写入
原有 channel，再发送 `BackgroundReady`；仓库上下文校验、面板切换、克隆后的工程
打开以及远程目录/文件状态更新仍由 UI 主线程的 pump 完成。

系统文件夹选择器和资源管理器 Git badges 是第十一批接入者。选择器线程在用户选定、
取消或失败的答案入队后唤醒 UI；Git 状态线程在 badges 结果入队后通知。打开工程、
更新资源树标记和错误提示仍在 UI 主线程完成。

流式 Inline Completion 与后台语义索引是第十二批接入者。模型返回的每个分片及最终
答案入队后都会唤醒 UI，让 ghost text 随流增长；语义索引完成持久化并记录工作结果
后通知 UI。Inline 的输入防抖仍由定时器驱动，但后台答案不再等待下一次轮询。

这一阶段不替换各服务自己的执行方式；文件、LSP、Agent、语法和扩展仍可使用各自
线程，只统一“结果如何回到窗口”。

阶段收尾后，仍由 `WaitUntil` 驱动的是时间语义本身：自动保存与 inline 请求防抖、
消息过期、光标闪烁、遥测和 hot-exit 批量落盘、文件树/快速打开刷新、机器与 GPU
健康检查。后台 channel 的结果到达已经不再依赖这些定时器；`about_to_wait` 中保留
对应 pump 仅用于事件代理关闭或发送失败时的容错。

## 阶段 3：Action 分发

定义本项目自己的 `Action` 与 `DispatchContext`：

- winit 键盘事件先匹配快捷键和 context key，再产生 Action；
- 菜单、命令面板和快捷键调用同一个 Action；
- 文本输入、IME preedit 和 IME commit 保留独立路径，不伪装成快捷键；
- 一次 Action 返回状态变化和失效级别，便于测试。

第一批垂直切片已经落地：命令型 `Action`、带来源的 `DispatchContext` 和包含
`handled`/`Invalidation` 的 `DispatchOutcome` 构成统一契约。快捷键、命令面板、
菜单与侧边栏按钮已通过同一个 dispatch 入口执行命令；原有 `run_named_command`
仅保留为测试兼容入口，不进入生产构建。命令遥测同时记录触发来源。文本输入与
IME 路径未改动。

第二批补齐应用菜单的鼠标/键盘入口和 Quick Open 的命令模式，并为 Quick Open
保留独立来源。通知按钮仍保持“接受已展示提议”的直接执行语义，不重新判断命令的
`when` 条件；这类有意旁路不会伪装成普通菜单 Action。

第三批让顶层快捷键路由直接取得 `DispatchOutcome`，并用其中的 `invalidation`
请求下一帧，不再由窗口事件硬编码 `Layout`。测试继续通过布尔兼容方法断言是否执行，
该方法不进入生产构建；winit `Window` 仍只停留在 platform 顶层。

## 阶段 4：轻量 Element 协议

先从菜单、设置页或状态栏试点一个内部 Element 协议，至少覆盖：

```rust,ignore
trait Element {
    fn layout(&mut self, cx: &mut LayoutContext, bounds: Rect) -> LayoutNode;
    fn hit_test(&self, point: Point, path: &mut HitPath);
    fn paint(&self, cx: &mut PaintContext, scene: &mut FrameScene);
    fn accessibility(&self, tree: &mut AccessibilityTree);
}
```

协议不进入 `editor-core`，也不要求所有现有 UI 立即迁移。正文编辑器作为专用
Element 使用现有 `TextLayout`，不把每行或每个字形变成通用组件。

第一批试点采用“一帧保留”的内部协议：`LayoutContext`、`PaintContext` 与 `Element`
只保存当前帧派生布局，持久业务状态仍由 `NativeApplication` 拥有。状态栏通过
`StatusBarElement` 接入 layout、hit-test、paint 和 accessibility，绘制继续向现有
`FrameScene` 追加纯数据，没有引入第二套渲染后端或 GPU 资源所有权。

## 阶段 5：测试上下文与性能门槛

增加无窗口 `TestUiContext`，统一模拟 Action、焦点、指针和后台结果；保留当前
无 GPU 的布局测试。对 Element 树构建、可见列表和 `FrameScene` 生成增加基准，
防止声明式构建引入逐帧整文档物化或不可控分配。

## 实施原则

- 每个阶段先迁移一个垂直切片，再扩展到全仓库；
- 新抽象必须能用现有场景、输入或测试证明价值；
- 不提前建立 GPUI 中本项目尚不需要的能力；
- 每个切片都保持工作区可编译、测试可运行；
- 跨层边界变化需要新增或修订 ADR，本路线图本身不覆盖既有 ADR。
