# ADR-0011：日志用 `tracing`，落点仍是自建的开发日志，`log` 记录经桥接汇入

- 状态：已接受
- 日期：2026-12-05
- 适用范围：`editor/crates/platform`（`services/diagnostics/logging_services.rs`、`services/diagnostics/logging_services.rs`）、`editor/crates/app`

## 背景

在引入日志库之前，编辑器"说自己"只有两条路：

1. `DevLog`：开发模式（`--dev`）下把行写进 `.dev-logs/editor.log`，内存里留最近 400 行
   给开发者面板。它没有级别、没有过滤、没有模块名，只有一行文字。
2. `eprintln!`：散在 `platform` 里的约 40 处错误输出，直接打到启动它的终端。窗口一关，
   这些行就没了；开发模式的日志里**没有**它们。

另有一条更隐蔽的：从 Zed 移植来的 HTTP 客户端（`http-client`、`reqwest-client`、
`http-client-tls`）用 `log::warn!` / `log::error!` 说话，而程序里从来没有装过 `log`
的 logger——这些行按设计被**静默丢弃**。出问题时最需要的那句"为什么连不上"恰好不在
任何地方。

所以要回答的是：**引入哪个库，落到哪里，和现有的 `DevLog` 与开发者面板怎么共存。**

## 决策

### 1. 库是 `tracing` + `tracing-subscriber`，不是 `log` + `env_logger`

- `tracing` 提供级别、目标（模块路径）、结构化字段和 span。编辑器的诊断迟早要带上下文
  （哪个文件、哪个请求、哪一轮 Agent），`log` 的纯字符串没有地方放这些。
- `tracing-subscriber` 的 `EnvFilter` 直接读 `RUST_LOG`，一行不用写就有时髦的过滤语法
  （`mobius_platform=debug,wgpu=warn`）。
- 移植来的库说的是 `log`，`tracing-log` 的 `LogTracer` 把两边接上，见第 4 条。

### 2. 落点：终端 + 开发日志，两层共用一个过滤器

`logging::install(Some(Arc<DevLog>))` 在 `NativeApplication::build` 打开日志之后调用，
订阅器只装一次（`Once`）；再次调用只是把落点换成这一次运行的日志（同一个进程里建多个
编辑器时，测试就是这么做的）。

- **终端层**写 `stderr`，ANSI 只在 `stderr` 真的是终端时开启（重定向到文件不该出现转义
  序列），不打 target；
- **文件层**写 `DevLog`，不打时间——`DevLog::write` 已经给每行加了"启动后几秒"，一行里
  两个时间比一个更难读；它打级别和 target。

级别：`RUST_LOG` 有值时听它的，写坏了就在终端说一声并退回默认；否则开发模式 `info`、
普通运行 `warn`。开发日志是给找原因的人读的，普通运行只该说哪里出了错。

### 3. `DevLog` 变成共享的落点

`DevLog` 的状态（文件、`problem`、内存尾部）放进 `Mutex`，方法都取 `&self`，编辑器用
`Arc<DevLog>` 持有它。这样订阅器写文件和开发者面板读内存尾巴用的是同一个对象，不需要
第二条通道，也不需要把日志搬来搬去。锁中毒时照常读：崩掉的那次运行的日志正是最想看的
那份。

### 4. `log` 的记录经 `LogTracer` 汇入

`tracing_log::LogTracer::init()` 把 `log` 的 logger 指向订阅器，`log` 自己的最大级别放
开，真正写不写仍由 `EnvFilter` 决定。HTTP 客户端的 `log::error!` 因此出现在同一个文件
里，而不是消失。

### 5. `note()` 不走全局订阅器

`NativeApplication::note` 仍直接写 `self.dev_log`。原因是它写的是**编辑器的产品行为**
（状态行、启动了什么、键位改了几条），不是诊断；更重要的是单元测试会把一个 `DevLog`
直接塞进 `app.dev_log` 再断言文件内容——如果它改走全局订阅器，测试进程里哪个编辑器先
启动就决定了日志写到哪里，测试会互相抢。诊断性的输出（约 40 处 `eprintln!`）改成了
`tracing::warn!` / `tracing::error!`，它们既到终端，也到这一次运行的日志。

## 后果

- `--dev` 的运行日志第一次包含**错误**，而不只是状态行；面板照旧显示同一份尾部。
- 移植库的 `log` 记录不再丢失，按 `EnvFilter` 的级别出现。
- `RUST_LOG=...` 立刻可用，不用重编；`cargo test` 里也能用。
- 依赖多了 `tracing`、`tracing-subscriber`（含 `env-filter`：`matchers`、
  `regex-automata` 等）、`tracing-log`，构建时间多几秒。
- 同一个进程只有一个订阅器：这是 `tracing` 的模型，测试里"每个编辑器一份日志"只能靠
  换落点，不能靠装第二个订阅器。
- 普通运行（不带 `--dev`）不写文件，仍是原来的约定：编辑器不在用户背后写日志。

## 被否决的方案

- **只用 `log` + `env_logger`**：`env_logger` 是给终端写的，要落到 `DevLog` 还得自己写
  `Log` 实现；`log` 没有字段和 span，等于把"再多一点上下文"留到下一次重做。
- **`tracing-appender` 按日滚动**：日志属于**一次**运行，滚动会把"这次"散进多个文件；
  启动时清空一个文件更符合"这一次运行发生了什么"这个问题。
- **让 `DevLog` 保持 `&mut self`**：订阅器在世界另一头，拿不到独占借用。
- **把 `note()` 也改成 `tracing::info!`**：说到的测试会互相抢落点；而且状态行是界面
  行为，测试断言它比断言"日志里有这行"更直接。
- **继续手搓日志结构体，只加个级别字段**：过滤、模块名、字段、与 `log` 生态的桥接都要
  自己写，写出来就是半个 `tracing`。
- **把订阅器装在 `app/main.rs` 里**：`NativeApplication::in_development_mode` 是公开
  入口，示例和测试也走它；装在 `build` 里才能保证"带日志启动"和"日志真的在写"是同一
  件事。
