# Möbius Editor（麦比乌斯编辑器）

<img src="assets/logo.png" width="96" height="96" alt="Möbius Editor（麦比乌斯编辑器）标志" />

Möbius Editor 是一款自研原生代码编辑器，支持通过 ACP 接入 CodeWeaver 的 Agent 运行时。渲染基于 `wgpu`，窗口事件基于 `winit`；项目会借鉴
GPUI 的单向状态更新、帧调度和组件化思想，但不依赖 GPUI，也不复制其实现。

## 开发与协作

- [协作指南](AGENTS.md) 说明搜索范围、修改边界和验证方式。
- [代码地图](docs/CODEBASE_MAP.md) 按功能定位源码入口。
- [架构约束](docs/ARCHITECTURE.md) 和 [ADR 索引](docs/adr/README.md) 记录分层约束与设计理由。
- [下一代桌面开发平台](docs/NEXT_GEN_DESKTOP_PLATFORM.md) 说明产品定位、平台边界与分阶段验收标准。

## 当前状态

阶段 0 的原型已经包含：  

- 原生窗口生命周期；
- wgpu adapter/device/surface 初始化；
- resize、重绘和 surface 异常恢复；
- 不可变 `FrameScene`，矩形实例批渲染与逐图元裁剪；
- cosmic-text shaping 与 glyphon GPU 字形图集；
- Windows IME `preedit` / `commit` 输入状态；
- 基于 `ropey` 的大文件文本模型：不可变 Snapshot、版本化 Transaction、逆事务；
- `Anchor` 稳定位置引用（带 bias 语义），跨编辑不失效；
- Selection、Unicode 光标移动、撤销和重做；
- 复制、剪切、粘贴：`Ctrl+C` / `Ctrl+X` / `Ctrl+V` 走的是 Windows 的系统剪贴板，
  复制出来的字能粘到别的程序里；多光标粘贴按行分发，一次撤销整体回退；
- ACP 客户端：JSON-RPC 2.0 over stdio，接入 CodeWeaver 的 agent endpoint；
- Agent 面板：流式回复、工具调用、权限审批、取消；
- 文件打开与保存：`workspace` 服务层，保存时拒绝覆盖外部改动；
- 保存时格式化：设置里的 `editor.formatOnSave` 打开后，文件写进磁盘之后
  语言服务器会把它排好版，排好的样子再写回去；文件先落盘，格式化后到，不会卡住保存；
- 自动保存：`files.autoSave` 可以选 `afterDelay`（停手一会儿）、`onFocusChange`
  （键盘离开编辑器）或 `onWindowChange`（窗口失去焦点）；
- 崩溃恢复：没保存的文件每 5 秒留一份备份，编辑器再次启动时放回编辑器；
- 崩溃报告：编辑器自己崩了会把报告写在 `%APPDATA%\CodeWeaver\crash\` 里
  （崩的原因、在哪里崩的、崩的时候在看哪个文件），下次启动时状态栏会把
  报告的位置说出来；
- **高亮的语言**：Rust、Python、JavaScript、TypeScript、TSX、JSON、YAML、HTML、
  C、C++、Go、Markdown，外加 CSS、Shell、TOML、XML。语言定义写在一张表里
  （`crates/syntax/src/packages.rs`），扩展名和别名照 VS Code 的写法，所以
  `settings.json` 换过去也能用；加一门语言是往表里加一条数据，不是改十几处
  `match`。
- 语言服务器的语义 token（`textDocument/semanticTokens/full`）、签名提示
  （`textDocument/signatureHelp`）和代码透镜（`textDocument/codeLens`）；
- 语言服务器说的「地方」：转到定义、转到类型定义、转到实现、查找所有引用，
  四条共用一条通道，答案自己带着「回答的是哪一问」；
- 光标下的词在文档里的其他位置（`textDocument/documentHighlight`）会被点亮；
- 文档大纲（`textDocument/documentSymbol`）和工作区符号搜索（`workspace/symbol`）；
  服务器能说的时候用服务器说的，不能说的时候编辑器自己建索引；
- 找一个东西只用一个评分器：快速打开的文件列表、快速打开的符号列表（`@`）、
  命令面板（`>`）、语言服务器补全的过滤、底部面板（任务 / 性能剖析）的选择器，
  用的都是 VS Code 那套打分规则（`vendor/vscode-fuzzy/`，MIT）——名字开头就是
  那个词的排在前面，分数是照 VS Code 的源码实跑校准的；
- 扩展市场：设置里写 `extensions.marketplaces`，安装框里写扩展的 id 就能装；
- 全局搜索住在侧边栏里：查找框和替换框都在侧边栏顶上，结果按文件分组，
  替换框在 `Ctrl+Shift+H` 打开——之前它在侧边栏里是看不见的；
  面板标题上的三个按钮（刷新结果、清除结果、折叠全部）**也是命令**：
  命令面板里搜得到，键也能绑；
- 问题面板可以筛选：面板顶上有一行筛选框，打字就把问题筛到只剩匹配的，
  `Ctrl+Delete` 把筛选清掉，`Esc` 把键盘还给编辑器；
- 行号旁边有 Git 的内联变更标记：改过的行在行号左边有一条色带，
  绿的是新增、黄的是修改、红的是删除；源代码管理面板顶上还写着
  这个文件加了几行、改了几行、删了几行；
- Agent 面板有执行轨迹和审计：轨迹按发生的顺序列出这一轮做了什么
  （开始、工具调用、变更、审批、应用、检查），审计单列出**改变了什么**
  的那些事（审批了什么、写进了缓冲区什么、检查了什么）；
- Agent 的每一轮都记在 `%APPDATA%\CodeWeaver\agent-history.json` 里：
  运行时断了、编辑器重启了，问过什么、答了什么、用了多少 token、走过哪些步骤
  都还在；`Ctrl+Alt+J` 把这些执行记录调出来看；
- 窗口级回归：`tools/run-window-regression.ps1` 串行跑 `tools/` 下的检查，
  GitHub Actions 里手动触发（`.github/workflows/window-regression.yml`）；
- `app -> platform -> render` 的单向依赖边界。

### 最后一公里（与 VS Code 对齐清单里的 P2-16 ～ P2-23）

- **面包屑有符号了**：路径后面接文件 › 类型 › 方法，点一段跳到它那一行；
- **可访问性**：窗口有一棵语义树，命令「可访问性视图」把它写成文字开成一页（只读），
  布局 JSON 里也写着同一棵树。Windows 通过 UI Automation 提供只读语义树；
- **语言服务器多四样**：折叠（服务器的区域也画箭头）、链接（Ctrl+单击打开，网页交给
  系统浏览器，别的地址不运行）、按层选区（扩展/收缩先问服务器）、颜色（光标在颜色上时
  状态栏写 `#rrggbb`）；
- **行尾能定了**：`files.eol`、`files.insertFinalNewline`、`files.trimFinalNewlines`
  三个设置，混合行尾的文件打开就说、保存时原样写回；
- **目录级监听**：别的程序新建或删掉的文件，最多 2 秒后出现在树里（状态栏说一声），
  面板没开着也照样看；
- **热退出按工程分开**：备份在 `hot-exit/<工程哈希>/`，打开一个工程不会把别的工程
  没保存的东西倒进来；
- **格式化在写盘前**：`editor.formatOnSave` 的格式化先排好再写（最多等 300 ms），
  写一次；服务器跟不上时先存，答案到了再写那一个标签；
- **扩展的保存钩子**：写盘前后给声明了 `workspace.read` / `workspace.write` 的进程扩展
  发 `save/willSave` 与 `save/didSave`（见 [扩展 API](docs/EXTENSION_API.md)）。

当前窗口是完整的工作台：文件树、标签页与分栏、查找替换、全局搜索、命令面板、
设置、Tree-sitter 高亮、LSP（补全、诊断、跳转、重命名、格式化）、Git、DAP 调试，
右侧是 Agent 面板。

## 打开文件

```powershell
cargo run -- path/to/file.rs
```

无参数时启动在空文档上。`Ctrl+S` 保存；保存前会检查文件是否在磁盘上被改过，
被改过就**拒绝写入**并提示，而不是覆盖别人的改动。

## 与 Agent 运行时联调

编辑器通过 ACP（JSON-RPC 2.0 over stdio）接入 CodeWeaver 的 agent endpoint。
打开「设置 → 用户 → AI」，填写 ACP 启动命令（例如 `node`）、启动参数（JSON 字符串数组，例如 `["D:/github/DocuFlowAI/codeweaver-hermes-lab/dist/runners/acp-server.js"]`）和可选的工作目录。保存后，下次启动 AI 对话会话时读取设置。

使用本仓库的 ACP 运行时时，也可在同一页配置 AI 对话供应商：

| 供应商 | API 基础地址（可留空） | 模型 | API Key 字段 |
| --- | --- | --- | --- |
| `deepseek` | `https://api.deepseek.com` | `deepseek-flash` | DeepSeek API Key |
| `minimax-cn` | `https://api.minimaxi.com/anthropic` | `MiniMax-M3` | MiniMax API Key |

先在 `codeweaver-hermes-lab` 运行 `npm run build` 更新 ACP 运行时。API Key 由本机机密库保存。修改后重启编辑器，下一次发问会使用新配置启动 ACP 会话。

从终端启动时也可以通过环境变量提供默认配置：

```powershell
$env:CODEWEAVER_ACP_COMMAND = "node"
$env:CODEWEAVER_ACP_ARGS = "D:\github\DocuFlowAI\codeweaver-hermes-lab\dist\runners\acp-server.js"
$env:CODEWEAVER_ACP_CWD = "D:\github\DocuFlowAI"
cargo run
```

会话在第一次发问时创建。未配置端点时，面板会明确说明原因。

| 按键 | 作用 |
|---|---|
| `Ctrl+M` | 把当前缓冲区内容作为提示发给 Agent |
| `Ctrl+S` | 保存当前文件 |
| `Ctrl+.` | 取消当前轮次 |
| `Ctrl+Alt+A` | 允许待审批的工具调用 |
| `Ctrl+Alt+N` | 拒绝待审批的工具调用 |
| `Ctrl+Shift+Space` | 显示光标所在调用的签名提示 |

会话的工作目录是**当前文件所在目录**，所以 Agent 拿到的是用户正在看的那个文件。

## 自动保存

设置页（`Ctrl+,`）的“文件”分类里可以选什么时候自动保存，也可以直接写进
`settings.json`：

```json
{
    "files.autoSave": "afterDelay",
    "files.autoSaveDelay": 1000
}
```

| `files.autoSave` | 什么时候写回磁盘 |
|---|---|
| `off` | 不自动保存（默认） |
| `afterDelay` | 改了以后停手 `files.autoSaveDelay` 毫秒（默认 1000） |
| `onFocusChange` | 键盘离开编辑器时 |
| `onWindowChange` | 窗口失去焦点时 |

自动保存走的是和 `Ctrl+S` 同一条路：文件在磁盘上被人改过，自动保存**不会**覆盖它，
而是像手动保存一样把这件事交给人决定。

## 模型在哪里（行内补全与语义索引）

编辑器自己不跑模型：模型跑在别处，编辑器去问它。问谁，在设置里写：

| 设置 | 是什么 |
|---|---|
| `ai.completionUrl` | 写代码的模型在哪里（`http://127.0.0.1:11434` 这样的地址） |
| `ai.completionModel` | 端点上用哪个模型 |
| `ai.embeddingUrl` | 算向量的模型在哪里 |
| `ai.embeddingModel` | 端点上用哪个模型 |

在设置页（`Ctrl+,`）的「AI」分类里直接写：**回车开始写，回车留下，Esc 丢掉**。
写完立刻生效，不用重启。状态栏会写出现在是哪个模型、数据落在哪里
（`qwen（本机）` / `qwen（远程）`）——**判据是地址，不是服务的名字**：
同一个模型跑在本机和跑在远处，对写代码的人不是一回事。

没配补全模型就没有行内补全：编辑器不自己写代码，也不假装有模型。
没配向量模型时语义索引用**词法向量**兜底——它在本机，不是语言模型，
界面会照实说「词法向量（没有模型，本机）」。

环境变量 `CODEWEAVER_COMPLETION_URL` / `CODEWEAVER_EMBEDDING_URL` 仍然认，
排在设置后面：脚本里设变量照旧能用，设置里写了就以设置为准。

## 机密

有些东西不能写进仓库，也不能发给模型。编辑器把它们放在**机密库**里：

- 设置页（`Ctrl+,`）的「机密」分类，每条机密一行。**值永远不显示**——框里是圆点，
  写的时候也是圆点；名字显示，因为人需要知道自己在看哪一条。
- 值用 **Windows 的账号加密**（DPAPI）存进 `%APPDATA%\CodeWeaver\secrets.json`，
  文件里没有明文。换一个账号或换一台机器都打不开。
- **出本机之前换成名字**：值不出本机，出本机的是名字。
  `token is ghp_abc…` → `token is {github.token}`。面板里显示的就是模型会收到的。
- **终端和任务拿得到**：编辑器起的进程会拿到环境变量，`github.token` 是
  `GITHUB_TOKEN`。构建脚本读环境，不用把密钥写进一个 git 能看见的文件。

只换编辑器知道的值——不在机密库里的值不动，编辑器不知道那是什么，猜比不动更糟。

## 崩溃恢复

改了却没保存的文件，每 5 秒会在 `%APPDATA%\CodeWeaver\hot-exit\` 里留一份备份。
编辑器下次启动时把备份放回编辑器——**磁盘上的文件不动**，放回来的是缓冲区里的内容，
状态栏会说明恢复了几个文件；某个文件如果在备份之后被别人改过，也会一并说出来。

文件保存之后，它的备份就被删掉。设置页（`Ctrl+,`）的“文件”分类里 `files.hotExit`
可以关掉这个行为（`off`），默认是 `onExit`。

## Agent 的执行轨迹、用量与审计

Agent 面板里除了对话和差异，还有三样东西：

- **轨迹**：这一轮按发生的顺序发生了什么——开始、Agent 调了哪个工具、
  提出了什么变更、哪一块被批准或拒绝、什么写进了缓冲区、跑了什么检查。
  每一条都带着它发生在这一轮的第几毫秒。
- **审计**：轨迹里**改变了什么**的那部分——审批了什么、写进了缓冲区什么、
  检查了什么。审计是读回来给人看的，所以它单列一份，不和别的混在一起。
- **用量**：这一轮用了多少 token。**端点没报就写「未上报」**，不写 0——
  0 说的是"这一轮什么都没用"，那是假的；「未上报」说的是"没人告诉我们"，
  那是真的。

协议层面，端点可以用 `session/update` 发 `usage`（也可以用 `token_usage`、
`usage_update`），字段名认 `inputTokens`/`input_tokens`/`promptTokens`
和 `outputTokens`/`output_tokens`/`completionTokens`，外加 `totalTokens`。
没发这个通知的端点，编辑器就显示「未上报」。

## 运行时断了之后

每一轮结束，编辑器都把这一轮记在 `%APPDATA%\CodeWeaver\agent-history.json` 里：
问过什么、答了什么、为什么结束的、用了多少 token、走过哪些步骤。
运行时断了、编辑器重启了，这些都还在——`Ctrl+Alt+J` 调出来看。

这个文件是**单独**的一个文件，不和窗口的会话文件混在一起：一份坏掉的历史
不该让窗口开不起来。文件里最多留 50 轮，旧的先走。

## 代码片段的占位符

语言服务器给的补全里带占位符时（`insertTextFormat` 是 2，语法和 VS Code 的片段一样），
编辑器把片段展开，把光标停在第一个要填的地方，**Tab 键走到下一个占位符**，
`Shift+Tab` 走回上一个。走到哪个占位符，哪个就被选中——敲的字替掉它，而不是插在它前面。

占位符的位置跟着文本走：在第一个占位符里敲的字，会把后面那几个一起往后挪。

补全列表里的项只有一行短说明。**选中其中一项时**，编辑器会向服务器要这一项的完整说明
（`completionItem/resolve`），服务器说了它能做这件事（`resolveProvider`）才会问——
问来的说明就显示在列表的下面。

## 内置的代码片段

编辑器**自带**一批代码片段，是 VS Code 自己那几份（MIT，放在
`vendor/vscode-snippets/`）：JavaScript、TypeScript、C、C++、Markdown 各一份，
HTML 那份是整篇文档的**文件模板**。前缀和 VS Code 一模一样，在那边背过的
在这儿也能用。

有三种用法：

- **补全列表**（`Ctrl+Space`）：片段和语言服务器给的补全在同一个列表里，
  谁都能被挑中。
- **Tab 直接展开**：光标前面那个词正好是某个片段的前缀时，按 `Tab`，片段就
  进文档了——`for` + `Tab` 就是那个 `for` 循环。前缀有几个词也行
  （`async function` + `Tab`）。这是 VS Code 的做法。
- **命令「插入片段…」**（命令面板里）：列出这门语言的全部片段，连没有前缀的
  文件模板也在里面；方向键挑，`Enter` 收。

Rust 和 Python 的片段在 VS Code 的**市场**里（`rust-lang.rust`、
`ms-python.python`），不在源码里，所以这里也没有。

## 语言配置

编辑器**自带** VS Code 那几份语言配置（MIT，放在
`vendor/vscode-language-configuration/`）：C++（C 也用它）、CSS、Go、HTML、
JavaScript、JSON、Markdown、Python、Rust、Shell、TypeScript（TSX 也用它）、YAML。

它们说的是这门语言**怎么打字**：

- **回车键**（`onEnterRules` + `indentationRules` + `brackets`）：行尾是 `{` 就
  多缩进一级，行尾是 `}` 就少一级，Python 的 `def f():` 后面多一级，
  块注释中间回车补上 ` * `，行注释**中间**回车补上 `// `（行尾不补——VS Code 的
  规则要求光标后面还有东西，这是照它的源码来的）。
- **自动闭合**（`autoClosingPairs` + `autoCloseBefore`）：哪些括号和引号会自己
  带上另一半，哪门语言在字符串里不闭合引号（Python 的 `'` 在字符串里不再闭合），
  哪些字符挡在前面就不再闭合（TypeScript 的 `autoCloseBefore` 和 Rust 不一样）。
- **包围选区**（`surroundingPairs`）：选中文本再敲引号，配对就包在外面。

TOML 和 XML 在 VS Code **没有**语言配置，所以这两门语言按编辑器原来的做法来。

配置里的规则是**正则**，有些带前瞻（`(?!\s*$)`），Rust 自带的正则做不到，用的是
`fancy-regex`；读不出来的规则整条作废并在日志里说一声。文件是 JSONC（带注释、
带尾逗号），读它的是 [platform/src/config/jsonc.rs](crates/platform/src/config/jsonc.rs)。

端到端自检（真实端点 + mock 运行时）：

```powershell
cargo run -p mobius-platform --example agent_end_to_end
cargo run -p mobius-platform --example file_agent_check
```

## 模糊匹配：一个评分器，四处用它

凡是要「写几个字母去找东西」的地方，用的都是**同一个评分器**：VS Code 的那一个
（MIT，放在 `vendor/vscode-fuzzy/`，照它的源码移植到
[ui-kit/fuzzy.rs](crates/ui-kit/src/fuzzy.rs)）。

它有两层：

- **文本分**：这个词在文本里的每一种摆法都算一遍（VS Code 的矩阵算法），取最好的
  那一种。挨着的字比隔开的字值钱，字在词头比在词中间值钱，大小写也算一点；
  路径分隔符 `/` 和 `\` 算同一个符号。
- **东西分**：给「名字 + 描述」的东西再加一层——**名字开头就是那个词**的，底分高得多
  （VS Code 用 `1<<17` 对 `1<<16`），所以写名字的开头总能先找到它；名字里根本没有
  那个词时，才去看描述。

四处都用它：

| 地方 | 谁在排 |
|---|---|
| 快速打开的文件列表（`Ctrl+P`） | 文件名与所在目录 |
| 快速打开的符号列表（`@`） | 符号名，按分数排序（不再按文件顺序） |
| 命令面板（`>`） | 命令名、命令分组、命令的关键字 |
| 语言服务器补全的过滤、底部面板（任务 / 性能剖析）的选择器 | 补全的过滤文本、条目的名字与详情 |

分数不是估的：单测里逐条对着 VS Code 源码跑出来的真分数（`HelLo-World` 配 `HW`
是 16 分，`src/main.rs` 配 `smr` 是 23 分，`中文/文件.rs` 配 `文件` 是 15 分）。

## 语言服务器说的「地方」

编辑器问语言服务器「这个东西在哪里」，问法有四种，答案都是**一串地方**：

| 按键 | 问的是 | 协议里的方法 |
|---|---|---|
| `F12` | 这东西是在哪儿做的 | `textDocument/definition` |
| `Ctrl+F12` | 这东西的**类型**是在哪儿做的 | `textDocument/typeDefinition` |
| `Ctrl+Shift+F12` | 这东西是在哪儿**被做出来**的 | `textDocument/implementation` |
| `Shift+F12` | 这东西在哪儿**被用过** | `textDocument/references` |

「转到」的三种会打开那个文件并把光标停在那儿；「查找所有引用」把每一处列到
侧边栏的搜索结果里，点一下就跳过去。

**服务器没说它能做，就不问。** 能力表里没有这一项时按 `F12` 只会得到一句
「语言服务器请求失败」，不会白等一个永远不会回来的回答。

四条问答共用一条通道，**答案自己带着「回答的是哪一问」**：问答是分开问的，
晚回来的答案不会串到别的问题上去。

## 光标下的词

光标停在一个词上时，编辑器会问服务器这个文档里还有哪些地方写着同一个词
（`textDocument/documentHighlight`），那些地方会被点亮。换了词就再问一次；
服务器说它不做这件事，就一个也不问。

## 括号

光标旁边那个括号，编辑器会照顾它：

- **配上了**：那一对括号都画上框，而且**按种类上不同的颜色**——圆括号一种、方括号
  一种、花括号一种（VS Code 的 `editorBracketHighlight.foreground1..3`，暗色主题和
  亮色主题各有一套颜色）。一眼能看出哪一对是配的。
- **没配上**：那个括号**画成红的**（VS Code 的
  `editorBracketHighlight.unexpectedBracket.foreground`），底下垫一层淡红。少写一个
  括号，编辑器当场说一声。

配没配上是**语法树**说的，不是数括号：字符串里的括号、注释里的括号不算，
`fn main() {` 这种少了一个 `}` 的，`{` 就是红的。

主题里写的颜色算数：VS Code 的主题文件里的 `editorBracketHighlight.*` 直接被读进来，
写别的颜色也认。

跟 VS Code 有一处不同：VS Code 1.93 以后给**全文**的括号按嵌套层级上色（越往里
颜色越不一样），我们只给**光标旁那一对**上色——全文着色要改排版管线，是另一片。

## 文档大纲

`Ctrl+Shift+O` 打开当前文档的大纲：服务器说的符号树（`textDocument/documentSymbol`）
按层缩进列出来，回车跳到那儿。服务器没有这一项能力时，编辑器会说明白，
不会拿自己猜的东西冒充大纲。

## 工作区符号

`Ctrl+T` 在工作区里找符号。**服务器能找的时候找的是服务器**
（`workspace/symbol`）：在框里写的名字会送到服务器，服务器把找到的符号列出来。
服务器不会找的时候，编辑器用自己的索引来列——那条路一直都在，没有被拿掉。

## 扩展市场

扩展的清单与能用的能力冻结在 [`docs/EXTENSION_API.md`](docs/EXTENSION_API.md)，
清单的形状在 [`schemas/extension.schema.json`](schemas/extension.schema.json)。

市场是**一个索引文件**：本地路径或 HTTP(S) 地址都行，里面写着有哪些扩展
可以装。在 `settings.json` 里写下来：

```json
{
    "extensions.marketplaces": [
        "https://example.org/mobius-extensions.json"
    ]
}
```

之后 `Ctrl+Alt+E` 打开安装框：写扩展的 **id**（比如 `publisher.name`）就从市场里装，
写**文件夹或 zip 包的路径**就是本地安装。装好的扩展会记住自己是从哪个市场来的。

`Ctrl+Alt+M`（或者扩展面板里的“浏览扩展市场…”一行）会**把市场里的扩展列出来**：
名字、版本、它来自哪个市场、还没装还是装好了。挑一个回车就装——
读索引和下载都在自己的线程上跑，窗口不会等。
在那个框里**打几个字可以筛**（按 id、名字和说明找），Backspace 退一个字符，Esc 关掉。
**Tab 换分类**：市场给扩展写了 `categories` 时，Tab 在“所有分类”和每一个分类之间轮着换，
列表只留那个分类里的扩展；框上面写着现在是哪个分类。

**市场里有更新的版本时，那一条写着「可升级」**，并且把两个版本都写出来
（`1.0.0 → 2.0.0`），回车就升。升级**不是**「删了再装」：新版本先下载、
先解到旧版本旁边，**新的到位了**旧的才让开；下载失败或者包坏了，
**装着的那个扩展原封不动**。市场里的版本不比装着的新的，就不升（这个编辑器不降级）。

扩展可以带**自己的图标**：清单里写一个图标字体里的字形名（`"icon": "beaker"`），
它就画在扩展的视图旁边（活动栏上）。字体里没有这个名字不是错——编辑器会明说，
然后画扩展的图标。

扩展装好了可以**停用**（`停用`/`启用`在扩展面板里点扩展名）。协议里有 `deactivate` 了，
所以停用的做法是**先请宿主把加载过的扩展停掉**，**等它回答**之后才重启宿主——
扩展要放下的东西（自己起的后台进程、自己开的文件）由它自己放。
扩展没写 `deactivate` 也行，宿主会说它没有可停的东西；停不下来的会写进日志。

## 扩展的两种跑法

扩展可以是**一个进程**（默认），也可以是**编辑器里的一个 Wasm 模块**。清单里写
`"runtime": "wasm"` 就是后者，`main` 指向 `.wasm` 文件；不写就是进程，老扩展不用改。

两种跑法说**同一套** JSON-RPC、过**同一道**权限门，所以扩展作者不用重新学协议。
但隔离不一样，而且 Wasm 更紧：

| | 进程扩展 | Wasm 扩展 |
|---|---|---|
| 能看见的文件 | 一个也没有，读文件要问编辑器 | **只有它自己的文件夹** |
| 环境变量 | 继承编辑器进程的（包括人的密钥） | **只有一个** `CODEWEAVER_EXTENSION_ID` |
| 网络 | 走 `network/http`，编辑器代发 | **没有** |
| 起进程 | 走 `process/spawn`，编辑器代起 | **不能** |

细节见 [扩展 API](docs/EXTENSION_API.md)。

## 第三方依赖与许可证

`third_party/manifest.toml` 列出仓库用到的每一个第三方依赖（名字、版本、许可证、
来源），`third_party/license-policy.toml` 是许可证的策略（哪些放行、哪些要人看一眼、
哪些禁用）。

检查脚本：

```powershell
powershell -File tools\license-check.ps1             # 检查
powershell -File tools\license-check.ps1 -Update     # 依赖变了，刷新清单
```

三种结论：**通过 / 失败 / 本机无法验证**（退出码 0 / 1 / 2）。CI 里
`.github/workflows/license.yml` 跑同一份脚本，失败即失败。

**依赖一变清单就过期**，所以改了依赖要跑一次 `-Update`。

## 窗口级回归

`tools/` 下有 36 个检查，每个都在真窗口里做一件事。串行跑它们的是：

```powershell
powershell -File tools\run-window-regression.ps1                 # 29 个要桌面的检查
powershell -File tools\run-window-regression.ps1 -Group external # 不抢桌面的那 7 个
```

**要桌面的检查会抢前台、注入按键、杀进程**，所以本地跑之前先想清楚；
GitHub Actions 里有一个手动触发的工作流（`.github/workflows/window-regression.yml`）
来跑这一组，报告落在 `.dev-logs/regression/`。
报告里除了谁过谁不过，还列出**每一条断言**的结果和它看到的数字，
并把这台机器的会话是不是交互式的写下来——读报告的人一眼就知道
失败有没有可能只是因为那台机器上没有人在的桌面。

检查脚本的坐标**不再写死**：编辑器把自己的布局写成 JSON
（环境变量 `CODEWEAVER_LAYOUT_FILE` 指到哪就写哪），
脚本用 `tools/window-layout.ps1` 读它。
写两遍的数字早晚会对不上——菜单栏是 30px 高，脚本里曾经一个都不知道。

## 一致性台账

与 VS Code 的行为差距和窗口验收进度记在 [一致性台账](docs/parity/ledger.md)：
每个区域一行，写着状态、开放缺口和最窄的检查命令。台账由
`tools/parity-ledger-check.ps1` 校验，本节的数字由
`tools/parity-readme-coverage.ps1` 从台账生成。

<!-- parity:start -->
一致性工作来自 [一致性台账](docs/parity/ledger.md)：**30 行，其中 3 行已验证**。

| 状态 | 数量 |
|---|---:|
| verified | 3 |
| partial | 0 |
| open | 26 |
| deferred | 1 |
| n/a | 0 |
| removed | 0 |

> 这一段由 `tools/parity-readme-coverage.ps1` 从台账生成，不要手改。
<!-- parity:end -->

## 打包

编辑器是一个程序：着色器、字体、主题和翻译都编进了二进制里，
所以一个包就是那个程序、检查用的假语言服务器和假调试适配器，
外加一份说明。打包的脚本是：

```powershell
powershell -File tools\package.ps1                   # 编译并打包
powershell -File tools\package.ps1 -SkipBuild       # 只打包已经编好的
powershell -File tools\package.ps1 -Version 0.13.0  # 给包起名
```

包写在 `dist\` 里，文件名带着版本号和平台：
`mobius-editor-<版本>-windows-x64.zip`。

GitHub Actions 里有一个工作流（`.github/workflows/release.yml`）：
推一个 `v0.13.0` 这样的标签，它就在 Windows 上编出包，
把它作为 release 发出去；也可以手动触发，先看看包长什么样再打标签。

## 运行

使用 Rust 1.96 或更新版本。通过 rustup 安装 Rust 时，`rust-toolchain.toml` 会为本项目选用 stable 工具链。

视频解码由 `ffmpeg-next` 在进程内完成，编译前需要 FFmpeg 9.1 的开发包（头文件、导入库与 DLL），并设置 `FFMPEG_DIR` 指向它；运行时要让它的 `bin` 在 `PATH` 中（打包时 DLL 会放在可执行文件旁）。仓库带一个下载 LGPL 共享包的脚本：

```powershell
$dir = powershell -ExecutionPolicy Bypass -File tools\fetch-ffmpeg.ps1
$env:FFMPEG_DIR = $dir
$env:PATH = "$dir\bin;$env:PATH"
```

`ffmpeg-sys-next` 用 bindgen 从 FFmpeg 的 C 头文件生成 Rust 绑定，这一步需要一个 `libclang.dll`；完整的 LLVM 不需要。机器上没有 LLVM 时，仓库的脚本会从 PyPI 的 `libclang` 包取出这一个 DLL：

```powershell
$libclang = powershell -ExecutionPolicy Bypass -File tools\fetch-libclang.ps1
$env:LIBCLANG_PATH = $libclang
```

已经装了 LLVM 或 Python 的 `libclang` 包时，直接把 `LIBCLANG_PATH` 指向含有 `libclang.dll` 的目录即可。

在 `editor` 项目根目录启动编辑器：

```powershell
cargo run --manifest-path .\Cargo.toml
```

首次运行需要编译依赖。默认打开空白文档，也可以在启动时指定文件：

```powershell
cargo run --manifest-path .\Cargo.toml -- .\path\to\file.rs
```

验证：

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

性能基准：预算、噪声余量和门禁命令都在 [`perf/budgets.toml`](perf/budgets.toml)，
benchmark 和 example 只打印数字，判定由 `tools/perf-gate.ps1` 做。
`cargo run -p mobius-text --example text_report --release` 仍给出阶段 0 的测量值
（100 MB 打开 < 3 s、单次编辑 < 16 ms 是它们的预算），门禁是：

```powershell
pwsh -File tools/perf-gate.ps1        # 全部门禁（计时门禁需要安静机器）
pwsh -File tools/perf-gate.ps1 -Ci    # 只跑 deterministic 门禁，CI 里跑这一组
```

## 分层约束

- `app`：组合应用和功能服务，不直接使用 wgpu。
- `platform`：窗口、输入、IME 和事件循环，不暴露 winit 类型给未来业务模块。
- `render`：GPU surface、device、queue、帧与图元渲染，不处理业务状态。
- `text`：Rope 文本模型、Snapshot、UTF-8 offset、Transaction 与逆事务、Anchor。
- `editor-core`：Selection、输入命令与 undo/redo 历史。
- `ui`、`text`、`editor-core` 通过稳定接口使用下层能力。

详细路线见 [`../doc/EDITOR_DEVELOPMENT_PLAN.md`](../doc/EDITOR_DEVELOPMENT_PLAN.md)，
文本模型的设计决策见 [`docs/adr/0001-rope-and-anchor.md`](docs/adr/0001-rope-and-anchor.md)。

