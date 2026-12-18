# 与 VS Code 的实现差距清单

> 状态只在 [一致性台账](parity/ledger.md) 里维护；这份文档保留证据、补法和取舍，不再单独改状态。

工作台视觉、焦点与端到端交互的后续验收见 [工作台体验路线图](WORKBENCH_UX_ROADMAP.md)。

这份清单记的是 **CodeWeaver 相对 VS Code 的实现差距**。
参照物是仓库里 vendored 的 VS Code 源码（`vscode-main/`，MIT 许可），
抄的是它的**行为定义与边界条件**，不是它的 DOM 渲染层。

- 核查方式：ripgrep 静态检索 + 源码阅读，每条都带我们仓库的 `file:line` 证据。
- 判定原则：**只报能证实的**。没有在源码里找到实现，就写「零命中 + 搜过什么」。
- 时间：2026-12-06，对应仓库 HEAD `e3fa15f`。
- **状态**：P0 与 P1 里的大部分条目已经补上；补法、边界与已知取舍见文末
  「这次是怎么做的」。P2 里补了六条：P2-3（fuzzy 与最近使用）、P2-1（改键落盘）、
  P2-2（context key 与 when 表达式）、P2-8（设置作用域）、P2-5（文件树）、
  P2-4（快速打开的前缀）。

## 怎么读这份清单

**结论先行**：差距不在大功能上。Agent 面板、ACP、LSP、语义索引、扩展宿主、
多根工作区、Git、DAP、Tree-sitter 高亮这些「工作台级」的东西都已经有了，
而且 Agent 那一侧（审计、轨迹、策略快照、隔离 worktree）比 VS Code 更贴自己的架构。

差距集中在**打字时那半秒**和**收尾时那一下**：

1. 日常输入的肌肉记忆缺了一截：Tab 不缩进、注释不能切换、行操作没有、
   补全不会自动弹出、Ctrl+F 没有正则和全字。
2. 收尾时没有护栏：关窗口不拦未保存、删除是硬删、Ctrl+Shift+Z 变成撤销、
   「保存时删除行尾空格」是个空开关。
3. 工作台的「可配置」名不副实：改键不落盘、context key 只有 6 个、
   `editor.tabSize` 被当成未知设置丢掉。

> 这三段话写的是**当初**的样子。下面每张表都带「现在」一列，
> 说的是补完之后的样子；表里的「原来的差距」一列留着，是为了让后来的人
> 知道当初凭什么这么判断，也方便回看。

## 核查方法上的一个坑（先看这条）

> 2026-12-07 拆了 `platform` 之后，这条坑已经**不再适用于本仓库**：
> `crates/platform/src/lib.rs` 从 1.35 MB 降到 99 KB，窗口应用的行为拆到
> `crates/platform/src/app/`（最大的 `app/tests.rs` 是 510 KB），都低于本机
> ripgrep 目录级检索会静默跳过的 1 MB 门槛。下面这段是当时的记录，留着是因为
> 教训本身没变。

`crates/platform/src/lib.rs` 曾经有 **1.35 MB**。本机 ripgrep 的**目录级**检索会
**静默跳过**超过约 1 MB 的文件，glob 过滤也会连带把它滤掉。

也就是说：用 `grep crates/` 得到「零命中」就下「这个功能没有」的结论，
对当时的 `lib.rs` 是**假阴性**。本清单里所有涉及 `lib.rs` 的结论都用
**单文件路径**重查过；后来的人继续补这份清单时也必须这么做。

---

## 完成状态总览

| 批次 | 条目 | 状态 |
|---|---|---|
| 第 0 批 | P0-1 关窗拦未保存 · P0-3 Ctrl+Shift+Z 重做 · P0-4 行尾空格 · P1-1 Tab 缩进 · P1-2 切换注释 | ✅ 已补 |
| 第 1 批 | P1-4/P1-5/P1-6 补全 · P1-7 Ctrl+F 正则全字 · P1-3 行操作 · P1-8 智能选区 · P1-9 缩进单位 | ✅ 已补 |
| 第 1 批 | P1-12 撤销/重做命令化 | ✅ 已补 |
| 第 2 批 | P0-5 Save As · P0-6 冲突比较/另存 | ✅ 已补 |
| 第 2 批 | P0-2 回收站 · P0-7 非 UTF-8 编码 | ✅ 已补 |
| 第 3 批 | P1-14 诊断 · P1-15 语义 token · P1-16 代码操作 | ✅ 已补 |
| 第 3 批 | P1-10 auto surround（选中后打引号包住） | ✅ 已补 |
| 第 3 批 | P1-13 cursorUndo（Ctrl+U 回到上次的光标位置） | ✅ 已补 |
| 第 4 批 | P2-3 fuzzy 搜索 + 最近使用（命令面板 / 快速打开） | ✅ 已补 |
| 第 5 批 | P1-11 片段同编号占位符联动 | ✅ 已补 |
| 第 6 批 | P2-1 改键落盘（改键写进用户的 keybindings.json） | ✅ 已补 |
| 第 7 批 | P2-2 context key 补齐（42 个键 + `when` 的 `=~` 正则比较） | ✅ 已补 |
| 第 8 批 | P2-8 设置作用域（Folder 层 + settings.json 原文入口） | ✅ 已补 |
| 第 9 批 | P2-5 文件树：展开态持久化（session.json）+ Git 角标 | ✅ 已补 |
| 第 10 批 | P2-5 文件树：筛选框 + 拖拽的复制与落点高亮 | ✅ 已补 |
| 第 11 批 | P2-4 快速打开的 `>`/`:` 前缀 | ✅ 已补 |
| 第 12 批 | P2-9 Git：hunk 级 stage/unstage | ✅ 已补 |
| 第 13 批 | P2-9 Git：三方 diff · amend · merge · rebase · stash | ✅ 已补 |
| 第 14 批 | P2-10 提交信息框：生成 + 历史复用 | ✅ 已补 |
| 第 15 批 | P2-11 任务系统：tasks.json + dependsOn + problemMatcher | ✅ 已补 |
| 第 16 批 | P2-12 终端：profile · 多实例 · shell integration | ✅ 已补 |
| 第 17 批 | P2-13 DAP：异常断点 · 日志点 · restart · watch 面板 | ✅ 已补 |
| 第 18 批 | P2-14 扩展贡献点：keybindings · configuration · debuggers · taskDefinitions | ✅ 已补 |
| 第 19 批 | P2-15 Toast：角上的消息 · 自动过期 · 通知中心 | ✅ 已补 |
| 第 20 批 | P2-16 面包屑符号 · P2-17 可访问性层 · P2-18 四个语言能力 | ✅ 已补 |
| 第 21 批 | P2-19 行尾策略 · P2-20 目录级监听 · P2-21 热退出隔离 | ✅ 已补 |
| 第 22 批 | P2-22 格式化时机 · P2-23 save participant | ✅ 已补 |
| 第 23 批 | I-1 调试继续与单步 · I-2 编辑区右键菜单 · I-3 插行 · I-4 键位对齐 · I-5 鼠标手势 · I-6 悬停自动弹 · I-7 打开最近 · I-8 以其他编码重新打开 | ✅ 已补 |
| 第 24 批 | K-1 F8/F10 键位纠正 · K-2 跳到下一个问题 · K-3 快速修复的键 · K-4 重构与快速修复分开 · K-5 删掉一个词 · K-6 一次改掉所有同名的地方 · K-7 Ctrl+Shift+R 让位 | ✅ 已补 |
| 第 25 批 | L-1 下一个/上一个标签页 · L-2 切到上一个用过的文件 · L-3 Ctrl+0 让给侧栏 | ✅ 已补 |
| 第 26 批 | N-1 Ctrl+A 全选 · N-2 Ctrl+Shift+A 块注释 · N-3 Ctrl+N 新建文件 · N-4 Ctrl+L 选中整行 · N-5 Shift+Alt+I 每行末尾加光标 | ✅ 已补 |
| 第 27 批 | O-1 Ctrl+R 打开最近 · O-2 Ctrl+T 工作区符号 · O-3 Ctrl+Shift+O 文档大纲 · O-4 Ctrl+1 跳到第一栏 | ✅ 已补 |
| 第 28 批 | P-1 搜索面板标题上的三个按钮命令进了命令表（命令面板里能搜到、键能绑） | ✅ 已补 |

## P0：有数据风险，或者会让人以为自己做了其实没做

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| P0-1 | **关窗口不检查未保存** | `lib.rs:16652` `CloseRequested` → 只 `save_session()` 然后直接关，全程没有 dirty 检查与 veto | ✅ 关窗前逐个未保存的文档问一遍，可保存 / 丢弃 / 取消 | `vs/workbench/services/workingCopy/common/storedFileWorkingCopyManager.ts:220` |
| P0-2 | **删除是硬删除，没有回收站** | `lib.rs:12330-12334` 直接 `remove_dir_all` / `remove_file`；全仓 `trash`/`回收站` 零命中 | ✅ 走系统回收站；该盘没有回收站时如实说「文件找不回来了」 | `vs/workbench/contrib/files/browser/fileActions.ts` |
| P0-3 | **Ctrl+Shift+Z 是撤销，不是重做** | `lib.rs:17300-17304` 只判 `control_key() && "z"`，不判 shift | ✅ Ctrl+Shift+Z 重做，Ctrl+Z 撤销 | `vs/editor/browser/editorExtensions.ts:673` |
| P0-4 | **「保存时删除行尾空格」是空开关** | 设置读进来了（`lib.rs:1636`）、设置页也显示了（`lib.rs:5419`），但保存路径 `lib.rs:3126` 直接写 `editor.text()` | ✅ 保存时真的裁；开关关着就不裁 | `vs/workbench/contrib/codeEditor/browser/saveParticipants.ts:58` |
| P0-5 | **没有 Save As** | `Workspace::save_as` 定义在 `crates/workspace/src/lib.rs:305`，**零调用者** | ✅ `Ctrl+Shift+S` 另存为；另存后标签页改指新文件 | `vs/workbench/services/workingCopy/common/workingCopyFileService.ts` |
| P0-6 | **冲突解决没有「比较/另存」** | `lib.rs:285` 文案只有「R 重新加载 · S 保留我的修改 · I 先不管」 | ✅ 冲突提示多两个键：**C 比较**（浮层双栏 diff）、**A 另存为** | `vs/workbench/contrib/files/browser/fileActions.ts:496` |
| P0-7 | **非 UTF-8 文件直接打不开** | `crates/workspace/src/lib.rs:349` `decode_utf8` 只剥 UTF-8 BOM，其余报 `NotUtf8` | ✅ 认 UTF-8 / UTF-8 BOM / UTF-16 LE / UTF-16 BE / Latin-1 / Windows-1252 / **GBK** / **Shift_JIS** / Big5 / EUC-JP / EUC-KR（`encoding_rs` + `chardetng`，本机代码页打破平局）；`files.encoding` 设置的名字与 VS Code 一样；保存时用同一个编码，装不下就拒绝写盘 | `vs/workbench/services/textfile/common/encoding.ts` |

## P1：打字时那半秒

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| P1-1 | **Tab 不缩进** | `lib.rs:17222` 的按键 match 里**没有 `NamedKey::Tab` 分支** | ✅ Tab 缩进，Shift+Tab 缩进一级；片段进行中仍由片段接管 | `vs/editor/contrib/indentation/browser/indentation.ts` |
| P1-2 | **没有切换注释** | `toggle_comment`/`commentLine` 全仓零命中；命令表无此命令 | ✅ 行注释与块注释都能切换，进了命令表与菜单 | `vs/editor/contrib/comment/browser/comment.ts` |
| P1-3 | **行操作整套缺失** | 移动行 / 复制行 / 合并行 / 排序行 / 删除行全无；`Alt+↑/↓` 反而被「加光标」占用 | ✅ 五种行操作齐了，键位与 VS Code 一致 | `vs/editor/contrib/linesOperations/browser/linesOperations.ts` |
| P1-4 | **补全不会自动弹出** | 只有 Ctrl+Space 会请求服务器；协议层已有 `triggerCharacters` 但无人消费 | ✅ 服务器在握手里说的触发字符一敲就弹 | `vs/editor/contrib/suggest/browser/suggestController.ts` |
| P1-5 | **补全请求缺 `context`** | `crates/lsp/src/lib.rs:656` 的 params 只有 `textDocument`+`position` | ✅ 请求带上 `context.triggerKind`（字符触发 / 手动触发） | `vs/workbench/api/common/extHostLanguageFeatures.ts` |
| P1-6 | **补全只前缀过滤、无排序、无 commit character** | `crates/platform/src/editor/completion.rs:328` 只 `starts_with`；`sort_text` 解析了却从不用于排序；`CompletionItem` 无 `commitCharacters`/`preselect`/`additionalTextEdits`/`itemDefaults` 字段 | ✅ fuzzy 评分排序 + `sortText` 兜底 + `commitCharacters` + `preselect` + `additionalTextEdits` + `itemDefaults` 全接上 | `vs/editor/contrib/suggest/browser/suggestModel.ts` |
| P1-7 | **Ctrl+F 只有「区分大小写」** | `crates/platform/src/editor/find.rs:29` 只有 `case_sensitive` | ✅ 正则与全字都接上了，与搜索面板能力一致 | `vs/editor/contrib/find/browser/findController.ts` |
| P1-8 | **智能选区全缺** | 双击选词、三击选行、Ctrl+Alt+↑ 扩到括号都没有 | ✅ 双击选词、三击选行、扩展/缩小选区都有 | `vs/editor/contrib/smartSelect/browser/smartSelect.ts` |
| P1-9 | **缩进单位写死 4 空格** | `editor_view.rs:30` `const INDENT_STEP: usize = 4`；`editor.tabSize` 被归进 unknown 设置丢掉 | ✅ `editor.tabSize` / `insertSpaces` / `detectIndentation` 都生效 | `vs/editor/common/model.ts:1236` |
| P1-10 | **auto surround 对选区无效** | `crates/platform/src/editor/smart_edit.rs:30` 选区非空直接 `return None` | ✅ 选中一段后打引号或括号会包住它；规则照 VS Code 的四条硬条件 | `vs/editor/common/cursor/cursorTypeEditOperations.ts` |
| P1-11 | **片段同编号占位符不联动** | 原来：`crates/platform/src/editor/completion.rs:27` 解析时 `seen` 去重，同 index 只留第一处 | ✅ 同编号的占位符是一步：一起被选中，打字同时写进所有同编号的位置 | `vs/editor/contrib/snippet/browser/snippetSession.ts:259` |
| P1-12 | **撤销/重做进不了命令体系** | 键硬编码在事件分支里，命令表没有 `editor.undo/redo` | ✅ `editor.undo` / `editor.redo` 进命令表与 Edit 菜单 | `vs/editor/browser/editorExtensions.ts:646` |
| P1-13 | **无 cursorUndo（Ctrl+U 回上次光标位置）** | `crates/editor-core/src/lib.rs` 的 undo/redo 只回放文本 | ✅ `Ctrl+U` 把光标放回上次的位置；文字没动 | `vs/editor/contrib/cursorUndo/browser/cursorUndo.ts:136` |
| P1-14 | **诊断丢了 relatedInformation / tags / code** | `crates/lsp/src/protocol.rs:272` 只有 range/severity/message/source，但 initialize 对外宣称支持 relatedInformation | ✅ 三个字段都读进来；tags 在问题行上标出来，relatedInformation 变成可跳转的子行 | `vs/workbench/contrib/markers/browser/markersView.ts` |
| P1-15 | **semantic token 的 modifiers 全丢** | `crates/platform/src/services/semantic_tokens.rs:67` `chunks_exact(5)` 只取前 4 个，忽略 modifiers 位掩码 | ✅ 第 5 个字段读进来并解析成 modifier 名单 | `vs/editor/common/services/semanticTokensStyling.ts` |
| P1-16 | **代码操作没有分组、没有 disabled 原因、没有 resolve** | `crates/lsp/src/protocol.rs:186` 无 `disabled` 字段；`code_action.rs:150` 把 kind 当普通文本画；请求无 `context.only` | ✅ 按 kind 分组（快速修复 / 重构 / 源代码操作）、disabled 项画出并写明原因、请求带 `context.only`、服务器留着改动时走 `codeAction/resolve` | `vs/editor/contrib/codeAction/browser/codeActionModel.ts` |

## P2：工作台与生态

做了六条：P2-3（fuzzy 与最近使用）、P2-1（改键落盘）、P2-2（context key 与 when 表达式）、
P2-8（设置作用域：Folder 层 + settings.json 原文入口）、P2-5（文件树）与 P2-4（快速打开的前缀）。
P2-6、P2-7 本来就是 ✅，P2-9 ～ P2-15 也已补上。**P2-16 ～ P2-23 也已经补上**
（第 20～22 批）：面包屑的符号、可访问性层、四个语言能力、行尾策略、目录级监听、
热退出的工程隔离、格式化时机、扩展的保存钩子。这份清单里的每一条现在都是 ✅。

| # | 差距 | 我们的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|---|
| P2-1 | **改键不落盘** | 原来：`lib.rs:5661` 只调 `commands.rebind(...)`（内存）；`crates/platform/src/config/keybindings.rs` 全文只有 `parse/read/load/apply`，**没有写盘函数** | ✅ 改键写进**用户的** `keybindings.json`（`config/keybindings.rs` 的 `write_a_change`）：该命令的旧条目删掉、新条目追加到最后；文件坏了不覆盖，写不进去如实说 | `vs/workbench/contrib/preferences/browser/keybindingsEditor.ts:264` |
| P2-2 | **context key 只有 6 个** | 原来：`lib.rs:14345-14368` 只设 `hasFile/editorTextFocus/editorReadonly/editorHasSelection/hasWorkspace/resourceLangId`；`when` 表达式解析器（`crates/platform/src/config/when.rs`）其实早写好了，等于半空转 | ✅ 42 个 context key（焦点 / 编辑器状态 / 文件 / 工作区 / 仓库 / 机器），名字跟 VS Code 一样；`when` 表达式补上 `=~` 正则比较 | `vs/editor/common/editorContextKeys.ts`（61 处） |
| P2-3 | **命令面板与快速打开是子串匹配，没有 fuzzy、没有最近使用** | 原来：`crates/platform/src/ui/command_palette.rs:211` 与 `crates/platform/src/ui/quick_open.rs:135` 都用 `contains`；命令顺序是 id 字典序 | ✅ 三个面板共用一个 fuzzy 评分器（`crates/platform/src/fuzzy.rs`，照 VS Code 的逐字加分）；命令面板与快速打开按分数排序，最近用过的命令与文件存进 `recent.json`，空查询时置顶 | `vs/base/common/fuzzyScorer.ts` |
| P2-4 | **快速打开没有 `>`/`:` 前缀** | `Ctrl+P` 与命令面板是两个独立面板（`lib.rs:15272` vs `14430`），没有「`>` 切命令」「`:` 跳行」 | ✅ 快速打开的框里打头一个字符说了算：`>` 列出命令（用的是命令面板同一份列表），`:` 跳到当前文件的某一行（`12` 是第 12 行，`12:5` 是第 5 列），别的还是文件；前缀留在框里，删掉它就回到文件 | `vs/workbench/browser/parts/editor/editorQuickAccess.ts:16` |
| P2-5 | **文件树无多选、无拖拽移动、无筛选框、无 Git 角标、展开态不持久化** | `lib.rs:6150` 选中态是 `Option<PathBuf>` 单选；`crates/workspace/src/tree.rs:60` `TreeNode` 无 git 字段；`crates/platform/src/workbench/session.rs:95` 会话里没有展开态 | ✅ 多选（Ctrl/Shift+单击）、树键盘导航、**展开态持久化**（`session.json` 的 `expanded` 存绝对路径，重开窗口按层展开）、**Git 角标**（M/A/D/R/C/U/! 写进行右侧，目录继承子项里最重要的那个，git 查询放后台线程每 5 秒一次）、**筛选框**（树顶上输入文件名的一部分，只剩这些文件；树上直接打字就进筛选框）、**拖拽的复制与落点高亮**（Windows/Linux 按 Ctrl、macOS 按 Alt 拖是复制不是移动；落点那一行有高亮底色） | `vs/workbench/contrib/files/common/explorerModel.ts` |
| P2-6 | **删除没有撤销** | 与 P0-2 同源：删了就删了 | ✅ 树有键盘时 Ctrl+Z 从系统回收站拿回来（只记本次会话） | `vs/workbench/contrib/files/browser/fileActions.ts` |
| P2-7 | **工作区设置只有字号生效** | 原来：`crates/platform/src/config/workspace_settings.rs` 只认 7 个键，`editor.tabSize` 归入 unknown | ✅ 认 10 个键：`editor.fontSize`/`formatOnSave`/`formatOnType`/`files.trimTrailingWhitespace`/`files.autoSave`/`files.autoSaveDelay`/`workbench.colorTheme`/`editor.tabSize`/`editor.insertSpaces`/`editor.detectIndentation`，全部生效 | `vs/workbench/services/configuration/common/configurationModels.ts` |
| P2-8 | **设置没有 Folder 作用域，没有 settings.json 原文入口** | 原来：`crates/platform/src/ui/settings_ui.rs` 的 `Scope` 只有 `User/Workspace`；全仓 `.vscode` 只命中 `crates/platform/src/services/debugging/launch.rs:40` | ✅ 设置页有第三层「文件夹」（`<folder>/.vscode/settings.json`，读写都在）；优先级 Workspace > Folder > User；三个无键命令打开设置原文：打开设置(JSON) / 打开工作区设置(JSON) / 打开文件夹设置(JSON) | `vs/workbench/contrib/preferences/browser/preferences.contribution.ts` |
| P2-9 | **Git 只有文件级 stage/unstart，没有 hunk 级、没有三方 diff、没有 amend/merge/rebase/stash** | `crates/platform/src/services/source_control/git.rs:466-510` 整文件 stage/unstage；`git.rs:280` 的 diff 只两方 | ✅ **hunk 级**：改动面板按 Enter 进到「一处一处的改动」，S 只把**挑的那一处**放进暂存区、U 只把它拿出来（文件本身一个字不动）；**三方 diff**：分支页按 D 看出「共同点 / 我们这边 / 他们那边」；**amend**（A 改上一次的提交说明）、**merge**（M）、**rebase**（R）、**stash**（Z 放起来 / X 取回来），合并不了或变基不了时 K 能放弃 | `vs/workbench/contrib/scm/common/scmService.ts` |
| P2-10 | **提交信息框是空的** | 原来：`lib.rs` 的 `open_source_control_commit_input` 只弹一个空输入框，无生成、无历史复用 | ✅ 提交框能**生成**（`git.generateCommitMessage` 的答案落进框里，可以改完再提交），也能**复用**：↑/↓ 在这个仓库写过的提交说明之间走（像 shell 走命令历史），说明存在会话旁的 `commit-messages.json`，**按仓库分开** | `vs/workbench/contrib/scm/common/scmService.ts`（`SCMInput` 的 `HistoryNavigator2`） |
| P2-11 | **任务系统只有一个「构建」按钮** | 原来：`crates/platform/src/services/task.rs:284` 硬编码 cargo/npm/go 三分支；`tasks.json`/`problemMatcher`/`dependsOn` 全仓零命中 | ✅ 读 `<工程>/.vscode/tasks.json`（VS Code 的字段：`label`/`type`/`command`/`args`/`options.cwd`/`group`/`dependsOn`/`dependsOrder`/`problemMatcher`/`presentation`）；命令「**运行任务…**」列出它们，**`dependsOn` 的任务先跑**（递归），**`problemMatcher` 把任务输出里的问题读出来**放进「问题」面板（内置 `$rustc`/`$gcc`/`$tsc`/`$eslint-compact`/`$eslint-stylish`/`$go`/`$msCompile`，也能在文件里自己写正则）；`group.isDefault` 的那个是 Ctrl+Shift+B 跑的，没有文件时仍按 manifest 猜 cargo/npm/go | `vs/workbench/contrib/tasks/browser/taskService.ts` |
| P2-12 | **终端单实例、无 profile、无 shell integration** | 原来：`lib.rs` 的 `terminal_task: Option<Terminal>` 单值；`crates/platform/src/services/task.rs:288` 硬编码 `cmd.exe`/`sh` | ✅ **profile**：读 `terminal.integrated.profiles.<平台>` 与 `terminal.integrated.defaultProfile.<平台>`（键名与 VS Code 一样），命令「**选择默认终端…**」把选中的名字写进用户的 `settings.json`；编辑器自己也会**找到机器上的 shell**（Windows 上是 PowerShell / 命令提示符 / Git Bash / WSL）并标成「自动找到的」；**多实例**：终端可以开好几个，面板上方一行标签写着各自是哪一个，点一下就换过去，命令「**新建终端**」再开一个；**shell integration**：按 VS Code 的 `OSC 633` 序列与 shell 对话，认得出**一条命令什么时候结束、退出码是几、当前在哪个目录**（bash 与 PowerShell 注入脚本，脚本被 Windows 的执行策略拒绝时照样能开终端，只是没有集成） | `vs/platform/terminal/common/terminalProfiles.ts` |
| P2-13 | **DAP 缺异常断点、日志点、restart、source** | `crates/dap/src/lib.rs:617-843` 的请求方法里没有 `setExceptionBreakpoints`/`setFunctionBreakpoints`/`setDataBreakpoints`/`restart`；无 watch 面板 | ✅ **异常断点**：适配器在握手里说它能抓哪些异常（`capabilities.exceptionBreakpointFilters`），调试侧栏**照它说的列**（`☑`/`☐`，点一下开关），开哪些会发给适配器，**它不认的名字说出来**；**日志点**：断点上按 **Ctrl+Alt+F9** 写一句「记什么」，程序**不停**在那儿、只把这句话写下来（侧栏断点行写着「记「…」」）；**函数断点**：侧栏「函数断点 · 点这里加」写函数名；**监视**：侧栏「监视 · 点这里加」写表达式，程序**每停一次**就把值算出来显示在旁边；**restart**：命令「**重新启动调试**」（Ctrl+Shift+F5），能不能重启是适配器说了算，说不行就把原因说出来；`source` 协议层本来就有（栈帧与断点都带文件） | `vs/workbench/contrib/debug/browser/debugService.ts:1235` |
| P2-14 | **扩展贡献点窄** | `crates/extensions/src/compat.rs:371` 只有 commands/views/menus/themes/languages/snippets/grammars；没有 keybindings/configuration/debuggers/taskDefinitions | ✅ **四种新贡献点都读了**（清单的字段名跟 VS Code 一样）：**键位**（`contributes.keybindings`）放在扩展自己的命令上，**人自己写的键最大**；**设置**（`contributes.configuration`）进设置页自己的「扩展」分类里，改了写进用户的 `settings.json`，种类改不了的**说出来**；**调试器**（`contributes.debuggers`）由 `launch.json` 里的 `"type"` 点名，谁带来那种种类谁来调，`type` 也发给适配器；**任务类型**（`contributes.taskDefinitions`）由 `tasks.json` 里的 `"type"` 点名，任务自己的字段**交给扩展**，`required` 里的字段少了就说出来 | `vs/workbench/services/extensions/common/extensionsRegistry.ts` |
| P2-15 | **无 Toast / 通知中心** | 原来：所有反馈都走状态栏单行 `self.status`（`lib.rs:2002` `refuse`）；`toast`/`notification` 在 `crates/platform/src` 零命中 | ✅ **角上的消息**（`crates/platform/src/ui/toast.rs`）：编辑器说的话浮在窗口右下角，**最多三条**，**按种类自动过期**（提示 10 秒 / 警告 12 秒 / 错误 15 秒，与 VS Code 的 `PURGE_TIMEOUT` 一样）；左边一道颜色条加图标说清多严重，右上角一个叉关掉它；**消息上可以带按钮**，按钮写的是**命令 id**，按下就跑那条命令；**通知中心**：状态栏最右边一个**铃铛**（有没读过的消息时是 `bell-dot`，不打扰时是 `bell-slash`），点开是**所有消息的列表**（新的在上面），`↑`/`↓` 走，`Enter` 跑选中那条的第一个按钮，`Esc` 关掉，列表上有「**全部清除**」与「**不打扰**」两个按钮；`refuse()`（编辑器拒绝一件事）现在**同时**升起一条错误消息；命令 id 与 VS Code 一样（`notifications.showList` / `notifications.hideList` / `notifications.toggleList` / `notifications.clearAll` / `notifications.toggleDoNotDisturbMode`） | `vs/workbench/browser/parts/notifications/notificationsToasts.ts` |
| P2-16 | **面包屑只有路径，没有符号层级** | `crates/platform/src/editor/breadcrumbs.rs:1` 的 `Crumb` 只有 label/path/file | ✅ 路径后面接**符号链**：`textDocument/documentSymbol` 说的符号树里，包含光标那一行的最外层到最内层（文件 › 类型 › 方法）；点一段就跳到它的名字那一行。服务器不说符号时，这一行还是路径 | `vs/workbench/browser/parts/editor/breadcrumbsModel.ts` |
| P2-17 | **没有可访问性层** | `crates/platform/src` 搜 `accessibility`/`aria-label` 零命中；渲染是自绘 `FrameScene`，无语义树 | ✅ 窗口有一棵**语义树**（角色 / 名字 / 值 / 位置 / 键盘在哪），命令 `workbench.showAccessibilityView` 把它写成文字开成一页（只读）；布局 JSON 里也写着同一棵树，窗口级检查能读。**读屏软件的桥（UIA / AT-SPI）还没有**：树是那条桥要的接口，桥本身不在这一版 | `vs/platform/accessibility/browser/accessibleView.ts` |
| P2-18 | **四个语言能力缺席** | `textDocument/documentLink`、`textDocument/foldingRange`、`textDocument/selectionRange`、`textDocument/documentColor` 全部零命中 | ✅ 四个都接上：**折叠**（服务器说的区域也是行号旁的箭头）、**链接**（Ctrl+单击打开：`file:` 开文件，`http(s)` 交给系统浏览器，别的地址不运行）、**按层选区**（扩展/收缩选区先问服务器给的链）、**颜色**（光标在颜色上时状态栏写 `#rrggbb`） | `vs/editor/contrib/links/browser/getLinks.ts` |
| P2-19 | **没有 `files.eol`、没有 insertFinalNewline/trimFinalNewlines** | `crates/workspace/src/lib.rs:99` `LineEnding{Lf,Crlf}`；`files.eol` 零命中；混合行尾不提示 | ✅ 三个设置都生效（用户 / 文件夹 / 工作区三层）：`files.eol` 定写盘用的行尾，`files.insertFinalNewline` 补最后一个换行，`files.trimFinalNewlines` 删末尾空行（先删后补，两个一起开就是「末尾恰好一个换行」）；**混合行尾**在打开时就说，保存时**原样写回**，不改成一种 | `vs/workbench/contrib/files/browser/files.contribution.ts:238` |
| P2-20 | **没有真正的目录级文件监听** | `crates/workspace/src/watch.rs:18` 注释明说「不监视目录，也不找新文件」；只轮询已打开文件的 len+mtime | ✅ 目录里的名字每 2 秒比一次（`crates/workspace/src/dirwatch.rs`）：**只比树读过的那几个目录**（根 + 展开过的），新出现的 / 不见了的写进状态栏（一个说名字，多个说个数），树跟着重读。面板没开着也照样比 | `vs/platform/files/node/watcher.ts` |
| P2-21 | **热退出没有窗口会话隔离** | `crates/platform/src/config/hot_exit.rs:128` 备份按文件平铺在一个目录，`read_all` 读回**全部**备份 → 任何窗口启动都会恢复所有窗口的未保存内容 | ✅ 备份按**工程**分目录：`hot-exit/<工程根目录的哈希>/`（没有工程时是 `hot-exit/no-project/`），和语义索引的缓存同一个命名法。打开一个工程只读回**那个工程**的备份；别的工程的备份原地不动 | `vs/workbench/services/workingCopy/common/workingCopyBackupService.ts` |
| P2-22 | **格式化的时机不对** | `lib.rs:3127` 先写盘、**之后**再格式化并二次写盘（`lib.rs:3140`）；而二次写盘保存的是「当前活动标签」`lib.rs:7299`，期间切标签页就会存错文件 | ✅ 手动保存**先格式化再写**（最多等 300 ms）：写一次，写下去的就是服务器排好的样子；等不到就先写、答案到了再写**那一个标签**（不是「当前标签」）。服务器跟不上后面的标签时**说出来**，不假装排过 | `vs/workbench/contrib/codeEditor/browser/saveParticipants.ts`（格式化在写入前） |
| P2-23 | **没有 save participant / 扩展保存钩子** | `willSave`/`didSave`/`saveParticipant` 全仓零命中 | ✅ 编辑器在写盘**前**给声明的扩展发 `save/willSave`（地址、路径、**要写的文本**、`save`），写盘**后**发 `save/didSave`；只发给声明了 `workspace.read` / `workspace.write` 的**进程**扩展（Wasm 模块没有钩子，编辑器说清楚）。**扩展改文本的 participant 还没有**：钩子是通知，不是编辑 | `vs/workbench/contrib/codeEditor/browser/saveParticipants.ts` |

---

## 第 23 批：交互差距（2026-12-08）

这一批补的是**盘点出来的交互差距**：8 组、11 项。每一项都对着仓库里 vendored 的
VS Code 源码（`vscode-main/`）核过行为，不是照着印象补的。

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| I-1 | **调试没有「继续」** | `crates/dap/src/lib.rs:712` 有 `continue_()`，platform 零调用；F8 键是「结束调试」 | ✅ **F5 是开始也是继续**：程序停在断点上时按 F5 就是让它接着跑（`app/debug/mod.rs:1105` `continue_debug`）。**单步搬进命令表**：F8 跳过 / F11 进去 / Shift+F11 出来 / Shift+F5 结束；调试器里写死的那几个键删掉了——命令表才是认它们的地方，改键才改得动 | `vs/workbench/contrib/debug/browser/debugService.ts` |
| I-2 | **编辑区右键无菜单** | 原来只给标签页与资源管理器开右键菜单 | ✅ 编辑区里按右键浮出菜单（`crates/platform/src/ui/menu_ui.rs`）：剪切 / 复制 / 粘贴 / 全选 / 格式化文档 / 切换行注释 / 转到定义 / 查找所有引用 / 重命名 / 快速修复 / 重构 / 打开方式。菜单只给命令的名字，命令照常用命令表跑；`↑`/`↓` 走，`Enter` 跑，`Esc` 关 | `vs/editor/contrib/contextmenu/browser/contextmenuController.ts` |
| I-3 | **Ctrl+Enter / Ctrl+Shift+Enter 插行没有** | `Enter` 只做自动缩进，两个组合键没人认 | ✅ 两个键都通。**语义照 VS Code 的 `lineInsertAfter` / `lineInsertBefore`**（`vscode-main/src/vs/editor/common/cursor/cursorTypeEditOperations.ts:690`）：在**行尾**按回车，文字**不被切开**，新行是空的、只有照抄过来的缩进；上面插行时缩进抄的是**上面那一行**的，最上面一行没有上面可以抄，光标就不动。`editor-core` 里三个方法：`insert_line_below`（`lib.rs:383`）/ `insert_line_above`（`lib.rs:402`）/ `add_cursors_at_the_line_ends`（`lib.rs:718`） | `vs/editor/contrib/linesOperations/browser/linesOperations.ts:683` |
| I-4 | **键位与 VS Code 撞车** | Ctrl+Shift+L=排序行、Ctrl+Shift+M=Agent 面板、Ctrl+Shift+U=运行命令、Ctrl+Shift+T=终端、**没有 Ctrl+G** | ✅ **VS Code 的键优先**：Ctrl+Shift+L=在每行末尾加光标（排序行让位到命令面板）、Ctrl+Shift+M=问题面板、Ctrl+Shift+U=输出面板、Ctrl+Shift+T=恢复关闭的标签页、终端=**Ctrl+`**、**Ctrl+G=转到行**。本编辑器自己的功能让位：Agent 面板挪到 Ctrl+Shift+Y，运行命令框（VS Code 也没有键）只留在命令面板里 | VS Code 默认键位（`vs/workbench/browser/parts/...` 的 keybindings 贡献点） |
| I-5 | **鼠标手势缺** | Alt+单击加光标本来就有；没有 Shift+Alt 拖拽列选、Ctrl+滚轮缩放、中键粘贴 | ✅ 三样都补上：**Shift+Alt 拖**是列选（框里的每一行取同样的几列，`app/editing.rs:1835`）、**Ctrl+滚轮**在正文上缩放字号（缩放的是人的字号，状态栏说清楚）、**中键**把剪贴板贴到**指针指着的地方**，不是光标那里（`app/editing.rs:2134`） | `vs/editor/browser/...`（列选与滚轮缩放） |
| I-6 | **悬停提示不自动弹** | `request_hover` 只有一个调用点（键盘） | ✅ **指针停在文字上不动**，编辑器就去问服务器指针下面是什么（`app/language/mod.rs:1412`），提示画在**指针**那里；键盘问的那个仍画在光标旁。问过的地方不再问第二次 | `vs/editor/contrib/hover/browser/hoverController.ts` |
| I-7 | **没有「打开最近」** | 最近打开的文件只用来给快速打开排序 | ✅ File 菜单里多一条「**打开最近…**」：一份浮在正文上的名单（`crates/platform/src/ui/picker_ui.rs`），按打开的先后排，`↑`/`↓` 挑，`Enter` 打开，`Esc` 关 | VS Code 的 File 菜单 → Open Recent |
| I-8 | **没有「以其他编码重新打开」** | 只有全局的 `files.encoding` 设置，改了会影响所有文件 | ✅ File 菜单里多一条「**以其他编码重新打开…**」：列出所有编码，挑一个就按它把**这一个文件**重读一遍（`app/panels.rs:317` → `workspace` 的 `open_with`）；**全局设置不动**——这一次的读法只是这一个文件的 | `vs/workbench/services/textfile/common/encoding.ts` |

> 说明：I-4 让本编辑器自己的两个功能让了位（Agent 面板、运行命令框）。这是
> 「VS Code 的键优先」这条规矩的直接后果，不是漏做：两个功能都还在命令面板里。

---

## 第 24 批：键位对齐的第二轮与问题导航（2026-12-09）

上一批改完键位之后，这一批是**拿机器再对一遍**：写了一个脚本，把 vendored 的 VS Code
源码（`vscode-main/src/vs`，16000 多个 `.ts`）里所有 `keybinding.primary` 抽出来，
再把本编辑器的命令表抽出来，两边按「键」和「意思」两两对照。脚本在
`.tmp-tests/extract-keys.ps1`（不入库）。对照下来，编辑器里真正缺的东西不多，
但有一处是**上一批自己弄错的**——这就是这一批存在的理由。

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| K-1 | **F8 键位与 VS Code 相反** | 上一批把「单步跳过」放在 F8。VS Code 的单步跳过是 **F10**；**F8 是「跳到下一个问题」** | ✅ 「单步跳过」改到 **F10**，F8 让给 K-2。调试的单步键现在与 VS Code 一致：F5 开始也是继续、F10 跳过、F11 进去、Shift+F11 出来、Shift+F5 结束 | `vs/workbench/contrib/debug/browser/debugCommands.ts:504` |
| K-2 | **没有「跳到下一个/上一个问题」** | 命令表里没有这一对命令；问题面板能看见问题，却没法从一个跳到下一个 | ✅ **F8 / Shift+F8** 在当前文件的问题之间走：光标落在问题的那一段上（那一段被选中），状态栏说跳到了第几行。诊断的行/列用 `services/language/language_services.rs` 的 `offset_of` 换算成字节偏移。**不回绕**：走到头就没有了，编辑器把实情说出来，不假装跳了 | `vs/editor/contrib/gotoError/browser/gotoError.ts:249` |
| K-3 | **快速修复没有键** | `editor.quickFix` 是一条**无键**命令，只在命令面板和右键菜单里 | ✅ **Ctrl+.**（VS Code 的 `editor.action.quickFix` 用的就是这个键） | `vs/editor/contrib/codeAction/browser/codeActionCommands.ts:80` |
| K-4 | **重构与快速修复混在一起** | `editor.quickFix` 与 `editor.codeAction` 问的是同一样东西：三种类（quickfix / refactor / source）一次全问，列出来的单子里得自己找 | ✅ 拆开：**Ctrl+.** 只问 `quickfix`（把这一行修好），**Ctrl+Shift+R** 只问 `refactor`（把周围的代码改掉）；Alt+Enter 仍旧是三类全列出来 | `codeActionCommands.ts:142` |
| K-5 | **不能删掉一个词** | 命令表里没有这一对命令；写错半个词只能按方向键一个字一个字地退 | ✅ **Ctrl+Backspace** 删掉光标左边那个词（连着它后面的空白），**Ctrl+Delete** 删掉右边那个。空白怎么处理照 VS Code 的启发式（`cursorWordOperations.ts:413`）：光标左边紧挨着**两个以上**空白时只删空白，词留在原地；只有一个空白时它不够吃，空白跟词一起走 | `vs/editor/contrib/wordOperations/browser/wordOperations.ts:423` |
| K-6 | **不能一次改掉所有同名的地方** | Ctrl+D 是一次一处地加光标，按到底还得一个一个来 | ✅ **Ctrl+F2** 把光标下那个词的**每一处**都选中，之后打的那个字同时落到所有地方 | `vs/editor/contrib/multicursor/browser/multicursor.ts:832` |
| K-7 | **Ctrl+Shift+R 被占着** | `workspace.removeFolder`（把文件夹拿出工作区）占着这个键 | ✅ 让给「重构…」。把文件夹拿出工作区改成**无键命令**——VS Code 里它本来也没有键 | VS Code 的默认键位 |

> 这一批的取舍：**F8 在 VS Code 里是「在文件之间找问题」**，本编辑器现在只在**当前
> 文件**里走（本编辑器只为打开着的文件记着诊断）。这是有意留下的差距，不是漏做：
> 跨文件去找问题要先有「所有打开文件的诊断」这一层，而问题面板现在只画当前文件。

> 这一批的第二处取舍：**「词」的定义没有照抄 VS Code**。VS Code 用的是一张
> ASCII 的分隔符表（`` `~!@#$%^&*()-=+[{]}\\|;:'",.<>/? ``），表里没有中文的标点，
> 所以在 VS Code 里 `你好，世界。` 是**一整个词**。本编辑器的删词用的是「字母、
> 数字、下划线连起来的东西」，于是 `你好` 和 `世界` 是两个词——这跟本编辑器
> **已有的** Ctrl+D（加下一个同样的词）和 F2（重命名）是一套的（那两个走的是
> `editor/rename.rs` 的 `word_at_caret`），三处对同一个词的说法是一致的。代价是
> 与 VS Code 不一致，收益是中文里按词删、按词改是对的。

---

## 第 25 批：标签页之间的走动（2026-12-09）

上一批改完键位之后，脚本扫出来的下一批缺口里有三条是**标签页之间怎么走**。
这三条都对着 vendored 的 VS Code 源码核过。

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| L-1 | **没有「下一个/上一个标签页」** | 命令表里没有这一对命令；标签页只能点 | ✅ **Ctrl+PageDown / Ctrl+PageUp**。走法照 VS Code 的 `nextEditor`：先在**这一栏**里走，走到这一栏的末尾就到**旁边那一栏**的第一个标签页；旁边也没有了就停下来——**不绕回开头** | `vs/workbench/browser/parts/editor/editorActions.ts:1277` |
| L-2 | **没有「切到上一个用过的文件」** | 没有「刚才在哪个文件里」的名单 | ✅ **Ctrl+Tab** 回到**刚刚还在的那个文件**（VS Code 的 `quickOpenPreviousRecentlyUsedEditorInGroup`），**Ctrl+Shift+Tab** 走到**最久没用过**的那一个。名单只留还开着的标签页，关掉的标签页从名单里去掉；名单只在这一栏里算 | `editorActions.ts:1877` |
| L-3 | **Ctrl+0 与 VS Code 撞车** | 我们的 Ctrl+0 是「重置缩放」；VS Code 的 Ctrl+0 是「把键盘交给侧栏」，重置缩放在 **Ctrl+Numpad0** | ✅ Ctrl+0 改成「**把键盘交给侧栏**」（树从那时起认方向键）；重置缩放没有键了——本编辑器说不了数字小键盘的键，它留在命令面板里 | `vs/workbench/browser/parts/sidebar/sidebarActions.ts:39`、`vs/workbench/electron-browser/actions/windowActions.ts:218` |

> 顺带修的两处（都是做这批时才露出来的）：
> ① 「刚刚在哪个文件里」那份名单在 `activate_tab` 里更新，标签页**本来就在前面**
> 时也算数——不然那个文件记不上，Ctrl+Tab 就没得可回；启动时打开的那个文件也要
> 记进去（窗口是在它准备好之后才有的）。
> ② 侧栏的键盘排在欢迎页前面：树是**人特意叫过去的**，页面只是因为它在前面才有
> 键盘（`app/modal.rs` 的 `the_keyboard`）。

---

## 第 26 批：编辑区里最常用的那几个键（2026-12-09）

这一批是拿脚本把 vendored 的 VS Code 的 `keybinding.primary` 全抽出来（698 条），
再和本编辑器的命令表机器比对出来的缺口。全选、新建文件、块注释这三个键
**在 VS Code 里人人会用**，本编辑器要么没有、要么按的不是那个键。

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| N-1 | **Ctrl+A 按不出来** | `editor.selectAll` 这条命令是有的，但它在「没有键」的那张名单里——Ctrl+A 在编辑区里什么也不做 | ✅ **Ctrl+A** 选中整个文档。键属于**文本**的时候是这个意思；**树**有键盘的时候，同一个键说的是「树上的文件都选中」（`explorer.selectAll`），跟 VS Code 一样 | `vs/editor/browser/editorExtensions.ts:708` |
| N-2 | **块注释按的不是 VS Code 的键** | 块注释是 Ctrl+Shift+/，而 VS Code 在 Windows 与 Linux 上给块注释的是 **Ctrl+Shift+A**（Mac 上是 Shift+Alt+A）；Ctrl+Shift+A 在我们这儿是「把文件夹加进工作区」 | ✅ 块注释改成 **Ctrl+Shift+A**；「把文件夹加进工作区」挪到 Ctrl+Alt+Shift+A。VS Code 的键优先 | `vs/editor/contrib/comment/browser/comment.ts:139` |
| N-3 | **没有「新建文件」** | 只有资源管理器里的「新建文件」（Ctrl+Alt+Shift+N），没有 VS Code 那个 Ctrl+N | ✅ 新命令 **Ctrl+N**：开一个还没有文件在后面的新文档，保存的时候才问写到哪儿 | `workbench/contrib/files/browser/fileCommands.ts:702` |
| N-4 | **没有「选中整行」** | 扩展选区只有 Shift+Alt+→（扩到词、括号、整个文档），没有 VS Code 的 Ctrl+L | ✅ 新命令 **Ctrl+L**：选中光标所在的那一整行，**连着它的换行**——行数不变，打字盖上去也不多不少一行（VS Code 的 `expandLineSelection`） | `vs/editor/contrib/lineSelection/browser/lineSelection.ts:22`、`vs/editor/common/cursor/cursorMoveCommands.ts:124` |
| N-5 | **「每行末尾加光标」按的不是 VS Code 的键** | 那是 Ctrl+Shift+L，VS Code 的 Ctrl+Shift+L 是「选中所有和选中的一样的地方」 | ✅ 改成 **Shift+Alt+I**（VS Code 的 `insertCursorAtEndOfEachLineSelected`） | `vs/editor/contrib/multicursor/browser/multicursor.ts:154` |

> 顺带做的两件事：
> ① 命令表里多了一个条件 `When::EditorTextFocus`（`workbench/commands.rs`）：条件是
> 「键盘在文本上」，和 VS Code 的 `editorTextFocus` 是一个意思。Ctrl+A 靠它分清
> 「文本」和「树」。
> ② 键位文字现在是 VS Code 的写法（`Ctrl+PageDown` 而不是 `Ctrl+PAGEDOWN`），
> 这是上一批顺手做的。
> ③ **Ctrl+S 对一个还没有文件的文档会问「写到哪儿」**（打开的是「另存为」那个
> 盒子）。不然 Ctrl+N 开出来的文档存不下去——那就不是一个能用的功能了。
> `workbench.save` 的条件因此从「有文件」改成「一直都在」，命令表里多了一个
> `When::EditorTextFocus` 之外的分支（`app/tabs.rs` 的
> `the_tab_is_an_untitled_document`）。

**没做的**：VS Code 的 **Alt+Z（自动换行开关）**本编辑器还没有「自动换行」这个能力
（`editor.wordWrap` 现在还是不认识的用户设置），等自动换行做出来再说。

---

## 第 27 批：找东西的那几个键（2026-12-09）

接着上一批的比对，又找出四个键：三个是「找东西」的入口，一个是把键盘送到某一栏。
每个都对着 vendored 的 VS Code 源码核过。

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| O-1 | **「打开最近」没有键** | `file.openRecent` 在「没有键」的那张名单里——打开最近只能从菜单点 | ✅ **Ctrl+R** | `vs/workbench/browser/actions/windowActions.ts:302` |
| O-2 | **工作区符号按的不是 VS Code 的键** | 那是 Ctrl+Shift+O | ✅ 改成 **Ctrl+T**（`workbench.action.showAllSymbols`「在工作区里找符号」） | `vs/workbench/contrib/search/browser/searchActionsSymbol.ts:32` |
| O-3 | **文档大纲按的不是 VS Code 的键** | 那是 Ctrl+Alt+T | ✅ 改成 **Ctrl+Shift+O**（`editor.action.quickOutline`「在文件里找符号」） | `vs/editor/standalone/browser/quickAccess/standaloneGotoSymbolQuickAccess.ts:53` |
| O-4 | **没有「把键盘交给某一栏」** | 窗口分成几栏以后，键盘回不去 | ✅ 新命令 **Ctrl+1** 把键盘交给**第一栏**（`workbench.action.focusFirstEditorGroup`；VS Code 这版的 Ctrl+2～Ctrl+9 没有键） | `vs/workbench/browser/parts/editor/editorActions.ts:299` |

> 顺带修的四处（不做就会自相矛盾）：
> ① **符号面板自己的快捷键也改了**。面板在 [app/search/mod.rs](../crates/platform/src/app/search/mod.rs)
> 的 `handle_symbol_panel_key` 里自己认 Ctrl+Shift+O；不改的话，Ctrl+Shift+O 会先
> 被面板拿走，「文档大纲」就永远轮不到。改成 Ctrl+T 之后，面板和命令表说的是
> 同一件事。面板只吃**光秃秃的** Ctrl+T：Shift 或 Alt 按着都不算，否则
> Ctrl+Shift+T（恢复关闭的标签页）会被面板抢走。
> ② **两个窗口级验收脚本按的就是这些键**：[tools/symbol-check.ps1](../tools/symbol-check.ps1)
> 按的 Ctrl+Shift+O 改成 Ctrl+T，[tools/lsp-outline-check.ps1](../tools/lsp-outline-check.ps1)
> 按的 Ctrl+Alt+T 改成 Ctrl+Shift+O。脚本没改的话，CI 上这两个检查会红。
> ③ README 里那两处键也改了（`Ctrl+Alt+T` / `Ctrl+Shift+O`）。
> ④ [tools/workspace-roots-check.ps1](../tools/workspace-roots-check.ps1) 从第 24 批起
> 就是坏的：它按 Ctrl+Shift+A 加文件夹（那一批这个键给了重构）、按 Ctrl+Shift+R 拿走
> 文件夹（那一批这个键没了）。现在加文件夹按 Ctrl+Alt+Shift+A，拿走文件夹走命令面板
> （Ctrl+Shift+P → `workspace.removeFolder` → 回车），和
> [tools/command-check.ps1](../tools/command-check.ps1) 走的是同一条路。

---

## 第 28 批：搜索面板标题上的那三个按钮（2026-12-15）

这一批不是比键位比出来的，是**写命令 id 的地方有三份、其中一份漏了**造成的：
命令表（[workbench/commands.rs](../crates/platform/src/workbench/commands.rs)）、
分派表（[app/commands.rs](../crates/platform/src/app/commands.rs)）、
以及菜单与侧栏按钮里的 id。漏掉命令表的那一份，命令就跑得起来、却**没人能叫出它的名字**。

| # | 差距 | 原来的现状（证据） | 现在 | VS Code 参考 |
|---|---|---|---|---|
| P-1 | **搜索面板标题上的三个按钮跑的是「叫不出名字」的命令** | 标题栏的三个按钮指向 `search.refresh` / `search.clearResults` / `search.collapseAll`（[app/chrome.rs](../crates/platform/src/app/chrome.rs) 的 `the_actions_of_the_title_bar`），分派表里也接住了它们（`run_a_command_of_the_tools`）；但**命令表里没有这三个 id**——命令面板搜不到，也绑不了键 | ✅ 三条命令进了命令表（分类「搜索」，**无键**：VS Code 也给它们无键），中英文标题都补了 i18n | `vs/workbench/contrib/search/common/constants.ts:35,39,42`（`search.action.refreshSearchResults` / `search.action.collapseSearchResults` / `search.action.clearSearchResults`）；`vs/workbench/contrib/search/browser/searchActionsTopBar.ts:142` 的 `f1: true` 说明它们在 VS Code 的命令面板里是**看得见的** |

> id 沿用本项目自己的写法（`search.findInFiles` 就是本项目的写法，
> VS Code 那边叫 `workbench.action.findInFiles`），不是抄 VS Code 的 id。

> 顺带做的三件事：
> ① **命令表有条不变式，被守住了**。命令表里的命令都得有键；没有键的要进
>    `without_a_key` 那张名单并写明理由（[workbench/commands.rs](../crates/platform/src/workbench/commands.rs)）。
>    这三条进了名单，理由和 VS Code 一样：它们是面板标题上一键可达的，
>    而搜索的键是留给搜索本身的。
> ② **三条无窗口测试**，命令表和别处以后不会再走散
>    （[app/tests/keys.rs](../crates/platform/src/app/tests/keys.rs)）：
>    - `every_command_of_the_table_has_somebody_to_run_it`——命令表里每条命令
>      都得在分派表里有对应的臂。写了却没人接的命令，用户按了只会看到
>      「还不知道怎么跑」，而**这个兜底分支以前没有任何测试看着**。
>    - `every_button_of_the_title_bar_names_a_command_of_the_table`——侧栏标题上的
>      每个按钮都得指向命令表里有的命令。这一条正是本批那个差距的网。
>    - `the_three_things_of_the_title_of_the_search_are_commands_of_the_table`。
> ③ **CI 多了一道门**：[.github/workflows/tests.yml](../.github/workflows/tests.yml)
>    加了 `headless-regression` 这个 job，PR 每次都跑三个**不抢桌面**的检查
>    （git 的单元检查、问题筛选与 git 标记的检查、故障演练）。这组检查原来
>    只在手动触发的工作流里跑，而那个工作流不跑就是「没有证据」。

---

## 剩下的事（建议顺序）

P0 与 P1 已经全部补完：P1-11（片段同编号占位符联动）也做完了，见下面「片段」。

P2 按原来的分组推进：

**第 2 批（工作台「可配置」名实一致）**
P2-5 文件树多选与角标：**已全部补完**——多选与键盘导航、展开态持久化、Git 角标、筛选框、拖拽的复制与落点高亮，见下面「文件树：展开态、角标与筛选」。
（P2-3 fuzzy 搜索、P2-1 改键落盘、P2-2 context key 补齐、P2-7 工作区设置、P2-8 设置作用域已补，见上面
「fuzzy 搜索与最近使用」「改键落盘」「context key 与 when 表达式」与「设置作用域」。）

**第 3 批（生态与工程化）**
P2-9 Git hunk 级 · P2-10 提交信息框 · P2-11 任务系统 · P2-12 终端 · P2-13 DAP · P2-14 扩展贡献点 · P2-15 Toast：**这七条已补**——hunk 级暂存、
三方 diff、amend/merge/rebase/stash 见上面「Git：一处一处地暂存」与「Git：分支之间的事」，
提交说明的生成与复用见上面「提交说明：生成与复用」，任务文件、依赖与问题匹配器
见下面「任务：文件里写的任务」，终端的 profile、多实例与 shell integration
见下面「终端：选哪个 shell、开几个、命令到哪儿了」，调试的异常断点、日志点、监视与重新启动
见下面「调试：异常断点、日志点、监视与重新启动」，扩展的四种新贡献点
见下面「扩展：键位、设置、调试器与任务类型」，角上的消息与通知中心
见下面「通知：角上的消息与通知中心」。

**第 4 批（最后一公里）**
P2-16～P2-23：**这八条已补**——面包屑的符号链、可访问性层与可访问性视图、四个语言能力、
行尾策略、目录级监听、热退出的工程隔离、格式化时机、扩展的保存钩子，见下面「最后一公里：
符号、可访问性、语言能力、行尾、监听、热退出、格式化与保存钩子」。

**这份清单里没有剩下的事了。** 清单之外的差距（P0/P1/P2 都不是）记在别处：GPU 与 AI 的
验收数字在 [GPU_AI_ROADMAP.md](GPU_AI_ROADMAP.md)，扩展契约里没做的在
[EXTENSION_API.md](EXTENSION_API.md) 的「当前未实现」。

---

## 这次是怎么做的

下面是补的时候定下的规矩。**行为对不上 VS Code 的地方都写在这里**，
后来的人可以直接照着改，也别把它当成 bug。

### 一次语义变更 = 一次事务

仓库的约定是「一次语义变更就是一个撤销单元」，这条压过 VS Code 的做法：

- 补全的 `additionalTextEdits` 与主 edit **落在同一个事务**里。VS Code 是
  两次 undo stop，这里是一次——用户按一次 Ctrl+Z 就该回到打补全之前。
- 与主 edit 重叠的附加 edit **直接跳过**，不报错：一个 edit 被吃掉比整个
  补全失败好。

### 补全

- 过滤文本只用 `filterText`，没有才用 `label`。**不再回退到 `sortText`**——
  VS Code 的 `filterText` 为假值时用的是 `label`，`sortText` 只是排序用的。
- 排序是 **fuzzy 评分降序 → `sortText` → 原顺序**，稳定排序。依据是
  `vscode.d.ts` 对 `sortText` 的说明：它只在最初排序里用，而且只在
  「候选匹配得同样好」时才起作用。
- `itemDefaults` 在**协议层**展开进每个 item（对齐 language client 的行为），
  item 级的 `commitCharacters` 优先于列表级的。
- commit character 的语义对齐
  `vscode-main/src/vs/editor/contrib/suggest/browser/suggestCommitCharacters.ts`：
  在字符**真正写进文档之前**采纳补全，字符随后照常写入；Ctrl/Alt 组合键
  不触发。

### 自动包裹（选中后打引号）

规则照 `vscode-main/src/vs/editor/common/cursor/cursorTypeEditOperations.ts` 的
`SurroundSelectionOperation` 抄，四条硬条件缺一不可：

1. 字符在配对表里（`{ }` `[ ]` `( )` `< >` `"` `'` `` ` ``，与 VS Code 的
   默认 surrounding pairs 一致）。
2. 选区不空。
3. 选中的文字**不全是空白**——全空白是在缩进，不是在引用。
4. 引号盖在引号上时**不包裹**：那是换引号，不是加引号。

包裹之后，**选区还在原来那段文字上**（VS Code 的
`SurroundSelectionCommand.computeCursorState` 就是这么算的），并且一对括号
是**一次事务**：一次 Ctrl+Z 把两边一起拿走。

已知限制：**只支持单选区**。多选区时字符照旧替换所有选区——要支持多选区，
得先给 `editor-core` 加一个「设置多个选区」的接口。

### 光标的撤销（Ctrl+U）

和 VS Code 的 `cursorUndo` 一样：**文字不动，光标回到上次的地方**。
规则也照 `vscode-main/src/vs/editor/contrib/cursorUndo/browser/cursorUndo.ts`：

- 挪光标、扩选、点选都把「刚才在哪儿」记下来；
- **文字一变，栈就清空**——旧文字里的位置在新文字里不是位置了；
- 栈最多 50 层，同一个位置连着记不算两层。

编辑本身把光标放回该在的地方（自动包裹后把选区放回原文、补全落位后把光标
放到词尾）**不算一次移动**——那是编辑的一部分，不是人挪了光标。

所以 Ctrl+U 只在「没改文字、只是挪光标」的时候有用，这跟 VS Code 一样。

键位：`editor.cursorUndo` = **Ctrl+U**（VS Code 也是 Ctrl+U）。
VS Code 的光标重做是 Ctrl+Shift+U，本编辑器那个键给了「运行命令…」，
所以**光标重做没有做**。

### 文件与编码

- **另存为拒绝覆盖已存在的别的文件**（`WorkspaceError::AlreadyThere`）。这跟
  VS Code 的「弹窗问你要不要覆盖」不同——我们直接不覆盖，安全优先。
- 编码在 [workspace/src/encoding.rs](../crates/workspace/src/encoding.rs) 里，
  用的是 Mozilla 的 `encoding_rs`（WHATWG 编解码表，Firefox 在用）加
  `chardetng`（Firefox 用的那个检测器）。认的编码：
  **UTF-8 / UTF-8 BOM / UTF-16 LE / UTF-16 BE / Latin-1 / Windows-1252 /
  GBK / Shift_JIS / Big5 / EUC-JP / EUC-KR**。
- 判断的顺序：**BOM 说了算** → 合法 UTF-8 就是 UTF-8 → **人指定的编码**
  （`files.encoding`）→ 检测器 → Latin-1 兜底（每个字节一个字符，一个字都不丢）。
- **本机的代码页在检测器证据不足时打破平局**：短文件里 GBK / Big5 /
  EUC-KR 的字节互相读得通，检测器没有话说；中文 Windows 知道自己
  的文件是 GBK 写的，就由它说了算。检测器说了**日语**（假名是特征）或
  **西方文字**时不动——否则一台中文机器会把法文文件读成中文。
- `files.encoding` 设置的**名字跟 VS Code 一样**（`gbk` / `shiftjis` /
  `euckr` / `cp950` / `windows1252` / `iso88591` …），写给那个编辑器的
  `settings.json` 在这里也能用。三层作用域：工作区 > 文件夹 > 用户。
- 编码装不下文本时**拒绝写盘**（`WorkspaceError::CannotBeWritten`），
  绝不静默丢字。文件**读出来再写回去还是同一段文字**才写。
- 状态栏右边**写着当前文件是什么编码**；打开非 UTF-8 的文件时会说一句
  「这个文件是用 GBK 写的：保存时还是用这个编码」。
- **还没有** VS Code 的「以其他编码重新打开…」（`workbench.action.files.reopenWithEncoding`）：
  猜错了只能改 `files.encoding` 再重新打开文件，没有一个一次性的、单文件的开关。
- 回收站走 Windows 的 `SHFileOperationW` + `FOF_ALLOWUNDO`，并用
  `SHQueryRecycleBinW` 判断该盘有没有回收站，以便如实告诉用户「进了回收站」
  还是「永久删除」。非 Windows 平台回退为直接删除。

### 键位

- `Ctrl+Shift+S` 给了**另存为**（对齐 VS Code）。
- VS Code 的「保存工作区」是 `Ctrl+K S`（和弦键位），本编辑器不支持和弦，
  改用 `Ctrl+Alt+Shift+Z`。

### 改键落盘

在「键盘快捷方式」页改了键，**写进用户的 `keybindings.json`**
（`%APPDATA%/CodeWeaver/keybindings.json`，与 `settings.json` 同一个目录）。
写法照 VS Code 的 `keybindingsEditor.ts`：

- **读原文件 → 删掉该命令的旧条目 → 把新条目追加到最后**。一个命令的最后
  一条说了算，所以新键就是下次启动时用的键；别的命令的条目原样留着。
- 命令的条件是写出来的（`Clause`）时一并写上；条件是内部默认值
  （`HasFile` 之类）时不写。
- **文件坏了不覆盖**：不是 JSON、或者不是一个列表，就**不写**，把原因说出来。
  人手写的文件只被读懂一半时，不能把它改短。
- 写不进去（文件夹不存在、那个路径是个文件）**如实说**「没有写进文件」，
  但**键在编辑器里照样改好了**——内存里的键位先改，落盘是后补的。
- 写好了状态栏会说「已写进 keybindings.json」。

跟 VS Code 不一样的地方：

- **不写 `-command` 移除条目**。VS Code 改默认键时会往用户文件里追加一条
  `{ "key": "escape", "command": "-a" }`，用来撤掉默认键。我们的键位文件
  **不认识** `-` 开头的命令名，写了会让自己的加载器报「没有叫 -a 的命令」。
  所以改成**直接删掉该命令在用户文件里的旧条目**——效果一样，文件更干净。
- **写用户的文件，不写工程的**。工程的 `keybindings.json` 优先级更高：
  同一个命令两边都写了，**工程赢**（`load_from` 先读用户、再读工程，工程后读）。
  所以在编辑器里改了键，而工程里也写了同一个命令时，工程那条仍然盖住
  用户那条——这跟 VS Code 的优先级一样，本编辑器不额外提示。
- **没有「恢复默认键」按钮**：把条目从用户文件里删掉就是恢复默认，
  但目前编辑器里没有这个按钮（P2 里也没单列这一条）。

### context key 与 when 表达式

`keybindings.json` 里的 `when` 条件现在问得到真东西了。

**补了 42 个 context key**：

- **焦点**：`editorTextFocus`（文字有键盘）、`editorFocus`（编辑器区域有键盘，
  查找框开着也算）、`textInputFocus`、`inputFocus`、`terminalFocus`、`panelFocus`、
  `explorerFocus`、`explorerViewletFocus`、`sidebarFocus`、`viewFocus`、
  `explorerHasSelection`；
- **编辑器的状态**：`hasFile`、`editorReadonly`、`editorHasSelection`、
  `editorHasMultipleSelections`、`editorUndo` 与 `canUndo`、`editorRedo` 与 `canRedo`、
  `editorIsOpen`、`editorIsDirty`、`editorSuggestWidgetVisible`、`inSnippetMode`、
  `editorTabMovesFocus`、`editorMultiCursorModifier`、`editorColumnSelection`；
- **文件**：`resourceScheme`、`resourcePath`、`resourceFilename`、`resourceBasename`、
  `resourceExtname`、`resourceDirname`、`resourceLangId`、`editorLangId`；
- **工作区**：`hasWorkspace`、`workspaceFolderCount`；
- **仓库**：`gitRepository`、`scmProvider`；
- **机器**：`isWindows`、`isLinux`、`isMac`、`terminalHasBeenCreated`。

**大部分名字跟 VS Code 一样**（逐个在 vendored 的 `vscode-main/src` 里核过），
所以为 VS Code 写的键位文件在这边也认得。**这几个是我们自己的名字**，
VS Code 里没有同名的键：`editorUndo` / `editorRedo`（VS Code 叫 `canUndo` /
`canRedo`，两个都给了）、`editorIsDirty`、`editorSuggestWidgetVisible`、
`editorMultiCursorModifier`、`explorerFocus`（VS Code 叫 `explorerViewletFocus`，
两个都给了）、`sidebarFocus`、`viewFocus`、`explorerHasSelection`、
`resourceBasename`、`hasWorkspace`。

**只有编辑器能如实回答的键才在这里**：键没有答案时它就是假，
所以一条命令不会因为一个没人告诉它的键就用不了。

**`when` 表达式补了 `=~`（正则比较）**，写法跟 VS Code 一样：

```json
{ "key": "ctrl+alt+j", "command": "editor.find", "when": "resourceFilename =~ /^notes\\.rs$/" }
```

正则写成 `/pattern/flags`：`i` 不分大小写、`m` 行尾就是行尾、`s` 点也匹配换行。
正则读不出来时**那条条件被点名**，不是猜。

跟 VS Code 不一样的地方：

- **`resourcePath` 没有开头那个斜杠**：VS Code 在 Windows 上给的是 `/c:/Users/…`，
  本编辑器给的是 `D:/Users/…`（分隔符统一是斜杠）。按目录名匹配的条件两边都成立，
  按盘符开头匹配的条件只在这边成立。
- **没有 `config.xxx` 条件**：VS Code 允许 `config.editor.tabSize == 4`。
  这里的键位文件写它，那一条**永远不成立**（键不在表里就是假）。
- **只有 `==`、`!=`、`=~` 和 `!`**：VS Code 的 `when` 还有 `<`、`<=`、`>`、`>=`
  和 `in`；这里写了别的，那一条会被点名拒绝。

### 设置作用域

设置现在有**三层**，和 VS Code 一样的优先级：

**工作区 > 文件夹 > 用户**。

- **用户层**：`%APPDATA%\CodeWeaver\settings.json`（Windows）。老规矩。
- **文件夹层**：`<folder>/.vscode/settings.json`。文件与工作区一样，是 VS Code 的写法，
  **值保留自己的种类**（数字是数字，开关是开关），读进来才转成文本，
  这样其余的代码不用管这件事。
- **工作区层**：`.code-workspace` 文件里的 `settings`。

设置页顶部现在有三个作用域的按钮：**用户 / 文件夹 / 工作区**，从左到右
就是优先级从低到高。选了「文件夹」，改设置就写进那个文件夹的
`.vscode/settings.json`；写之前会**把文件重新读一遍**，文件里编辑器不认识的
设置要留着，文件不是对象的时候**不覆盖**。

**坏的值往下掉一层**：工作区里 `editor.fontSize` 写成了 `"big"`，这一条会被点名，
然后去看文件夹层；文件夹层也没有就用用户的。坏设置不能把编辑器带下去，
但也不能被吞掉。

**三个命令打开设置原文**（在命令面板里，**没有键**——VS Code 也是这么给的）：

- `workbench.openSettingsJson` —— 打开设置(JSON)
- `workbench.openWorkspaceSettingsJson` —— 打开工作区设置(JSON)
- `workbench.openFolderSettingsJson` —— 打开文件夹设置(JSON)

文件不在的时候**先建一个**（内容是 `{}`），因为想打开它的人就是要往里写。
工作区的设置文件是 `.code-workspace`，它**当文本打开**，不当工作区打开——
想看 JSON 的人是想看 JSON。

跟 VS Code 不一样的地方：

- **多根工作区只取第一个根**的 `.vscode/settings.json`。VS Code 是每个根各有各的；
  这里只取第一个，因为设置页只有一层「文件夹」。
- **文件夹层认 10 个设置**（和 P2-7 的工作区层是同一批）：
  `editor.fontSize`、`editor.formatOnSave`、`editor.formatOnType`、
  `files.trimTrailingWhitespace`、`files.autoSave`、`files.autoSaveDelay`、
  `workbench.colorTheme`、`editor.tabSize`、`editor.insertSpaces`、
  `editor.detectIndentation`。别的键会**被点名**（「这个设置编辑器还不认」），
  但不会被丢掉。
- **设置页上只有目录里有的那些设置**：`editor.tabSize` / `editor.insertSpaces` /
  `editor.detectIndentation` 这三个是 P1-9 补进缩进里的（工作区层认它们），
  但**设置页的目录里还没有它们**，页面上改不了。要改就用
  「打开文件夹设置(JSON)」那个命令——这正是 P2-8 另一半的用处。
- **字号是谁定的会说清楚**：状态栏写「文件夹定的」还是「工作区定的」，
  而不是一律写「工作区定的」。
- **三个作用域一直都在**：没有打开工程时，「文件夹」这一层写不进去，
  会如实说「没有文件夹，这个设置没有地方可写」，而不是悄悄写进用户的文件里。

### 冲突比较

- 「比较」做成**浮层双栏 diff**（左=磁盘、右=编辑器），不是新开一个底部面板
  页签——改 `BottomTab` 枚举会牵动既有测试。
- 「另存为」复用 P0-5 的路径输入框。

### fuzzy 搜索与最近使用

**评分器**：三个面板共用一个，`crates/platform/src/fuzzy.rs`。补全、命令面板、
快速打开问的是同一个问题，所以给的是同一个答案。

评分照 `vscode-main/src/vs/base/common/fuzzyScorer.ts` 的 `computeCharScore`
抄，**逐字累加**：

- 每个对上的字 +1；
- **挨着的字更值钱**：一串里第二个 +6、第三个 +12、第四个 +18，再往后 +3
  一个（VS Code 的 `min(seq,3)*6 + max(0,seq-3)*3`）；
- 大小写相同再 +1；
- 文字的**第一个字** +8；**分隔符之后**（`/ \ _ - . 空格 ' " :`）+4 或 +5
  （路径分隔符算 5）；**驼峰的拐角**（`FooBar` 的 `B`）+2，但挨着的字不给；
- **文字以这个词开头**额外 +10000——这就是 VS Code 的「前缀匹配」那档分，
  写名字的开头一定找得到那个名字。

**没抄的部分**：VS Code 用一个矩阵找「词在文字里的最佳摆法」，这里取**第一个
能放的位置**。绝大多数情况答案一样（`fb` 在 `FooBar` 里都落在 `F` 和 `B`），
但遇到同一个字出现多次时可能选到次优的那一处。

**最近使用**：存 `recent.json`，跟会话文件放在一起（命令 20 条、文件 20 条，
新的在前）。命令面板与快速打开**空查询时**把最近用过的排在前面，其余按分组
顺序（命令）或文件顺序（快速打开）；**一旦写了字就按 fuzzy 分数排**，最近使用
不再占头——这跟 VS Code 一致。

**窗口恢复不算「打开过文件」**：把窗口放回来时打开的那些文件**不记进最近使用**，
否则每次启动都会把上次关窗时的文件顶到最前面。

### 跟 VS Code 不一样的地方（取舍）

- **VS Code 的命令面板其实不是 fuzzy 排序**。
  `vs/platform/quickinput/browser/commandsQuickAccess.ts` 用的是**词过滤**
  （query 的每个词都要出现在名字里）+ 精确 id 匹配 + tf-idf 相似度，
  **排序按最近使用（MRU）**。差距清单这一条引的是 `fuzzyScorer.ts`，
  所以这里给命令面板也上了 fuzzy 分数排序——与 VS Code 的内部做法不同，
  但正是这一条要的东西。
- **写字时最近使用还占不占头**：VS Code 的命令面板**写字时仍然按 MRU 排**；
  本编辑器**写字时按 fuzzy 分数排**，最近使用只在空查询时占头。
  快速打开与 VS Code 一致（空查询才按最近使用）。
- **什么算「用过」**：VS Code 只有**从面板里选中**的命令才进历史
  （`accept` 里 `commandsHistory.push`），键位和菜单跑的命令不进。
  本编辑器**所有跑过的命令都记**（在 `run_named_command` 里记）——
  键盘党常用的命令（Ctrl+S、Ctrl+P）才会出现在面板顶上。
  从面板里选中命令当然也算。
- **历史条数**：VS Code 默认 50 条（`workbench.commandPalette.history`），
  本编辑器命令与文件各 20 条。
- **什么时候落盘**：VS Code 的命令历史**只在关机时**存一次（怕存储太频繁）；
  本编辑器每跑一条命令、开一个文件就写一次 `recent.json`——
  跟 `session.json` 一个做法，文件很小，崩了也不丢。写不进去只在开发日志里说一句，
  不打断人。
- **命令面板的空查询**：VS Code 会分组画「最近使用 / 常用命令 / 其他命令」；
  本编辑器只有一列，最近使用的排在最上面。

### 快速打开的前缀

`Ctrl+P` 那个框现在**看头一个字符**决定自己要什么：

- `>` = 列命令；
- `:` = 跳到当前文件的某一行；
- 别的字符 = 还是找文件。

**模式不是另存的状态**，就是框里的第一个字（`ui/command_ui.rs` 的 `Mode` 与
`mode()`）。所以前缀被删掉，模式自己就变回文件，不用按什么键切换。

**前缀留在框里**。照 VS Code 的做法（`vs/platform/quickinput/browser/quickAccess.ts:121`
的过滤器取的是前缀**之后**的那段文字），框里写着 `>for`，过滤器看到的只是 `for`；
用户看得见自己要的是什么，删掉 `>` 就回到文件。

**`>` 用的是命令面板同一份列表**，不是另抄一份命令表：`QuickOpen` 里放着一个
`CommandPalette`（`ui/command_ui.rs`），它按前缀之后的字过滤，回车就跑那条命令。
两处画行的是同一个函数（`command_palette::draw_rows`），所以两边列出来的命令
长得一样。

**`:` 的行号是前缀匹配**：`:1` 列出第 1 行，也列出 10～19 行、100～199 行——
不是「只有第 1 行」。跟 VS Code 的 `gotoLineQuickAccess.ts`（`PREFIX = ':'`）
一个意思。列表里每一行都写着行号和那一行的字，**跳之前能看见要跳到哪**，
这是这个面板值得存在的理由。

**`12:5` 的列按字符算**，不是按字节：中文一个字算一列。行号是 1 起的，列也是。

**跳过去只挪光标**，不改文字，也不改文件。

**跟 VS Code 不一样的地方**：VS Code 只有一个浮动 widget（`quickInput` 一套，
命令面板与快速打开是它的两种模式，打 `>` 只是把那一栏换掉）；我们是**两个面板**——
`Ctrl+Shift+P` 弹的是整窗的命令面板，`Ctrl+P` 再打 `>` 弹的是浮在编辑器上的小框。
两处列出来的命令**外观不一样**，这是我们自己的取舍。

### Git：一处一处地暂存

改动面板里按 **Enter** 进到「一处一处的改动」那一页：挑中的文件被拆成**一处一处**
的改动——git 说几处就是几处。**S** 只把挑的那一处放进暂存区，**U** 只把它拿出来。

**文件本身一个字不动**：放进暂存区的是那几行，不是整个文件。文件里别处的改动
还站在原地，暂存区里也只有那几行。

**怎么做到的**：git 自己会把这几处写成一块一块的补丁（`git diff --unified=0`），
把这块补丁原样喂给 `git apply --cached --unidiff-zero`——`--cached` 是
「只动暂存区」，`--unidiff-zero` 是「这种没有上下文的补丁也认」。取消暂存是
同一块补丁反着来（`--reverse`）。

**为什么用 git 的补丁，不用自己算行号**：行号是 git 说的，它最清楚；
自己按行号去改文件，改错了是常事。

**没有暂存的那几处在前，已暂存的那几处在后**：两组分得很清楚，因为它们是
两件不同的事——一组是还没进暂存区的，一组是已经进去的。

**git 不认识的新文件**（`??`）算一整处：它本来就是一次改动，进到那一页看到的
是一条「整个文件是新的」，S 就是把整个文件放进去。

**取舍**：VS Code 是在每个文件下面把几处改动直接摊开，每一处旁边有个按钮；
我们是**多一页**（Enter 进去、Esc 回来）。改动面板是自绘的列表，多一页比在一页
里塞按钮好做。

**右边还是那个完整的差别**（带上下文），左边是能动手的几处——右边看得清上下文，
左边点得准。两边的分组可能对不上：右边的差别带三行上下文，相邻的两处改动会并成
一块；左边是按 git 的零上下文算法分的，一处就是一处（跟 VS Code 一样）。

### Git：分支之间的事

分支页上多出来的几件事，每一件都是 git 自己会做的事，我们只是把它叫出来：

- **M 合并**：把挑中的分支合进现在这个分支。合并不了（两边改了同一行）时，
  面板切到「改过的文件」，冲突的文件带着冲突的记号在那儿；**K 能放弃**
  （`git merge --abort`，变基没做完时是 `git rebase --abort`）。
- **R 变基**：把现在这个分支的提交拿下来，搁到挑中的分支上。
- **D 三方**：看两个分支**分开的那个提交**（共同点），以及**我们这边**和
  **他们那边**各自改了些什么。合并就是把这两边合起来，三方就是合并之前的样子。
- **A 改上一次的提交**：上一次提交重新做一遍，提交说明换成新的，**改了些什么
  一点没变**（`git commit --amend`）。
- **Z 放起来 / X 取回来**：还没提交的改动先放到一边（`git stash push`），工作区
  回到上次提交的样子；X 再把它们拿回来（`git stash pop`）。面板的标题上会写着
  「放着 N 处」，免得忘了还有东西在别处。

**失败就说 git 自己的话**：合并不了时说的是 git 那句
「Automatic merge failed; fix conflicts and then commit the result.」，
不翻译也不加修饰——那句话里是 git 说的哪一步不行。

**放弃要两条命令**：合并的放弃和变基的放弃是两回事（`merge --abort` 与
`rebase --abort`），所以 K 两个都试，哪个算数就用哪个。

### 提交说明：生成与复用

VS Code 的提交框（`scmService.ts` 的 `SCMInput`）有两件我们原来一样都没有：
**它是空的**，而且**写过的说明留不下来**。现在两件都补上了。

**生成**：命令 `git.generateCommitMessage` 把要提交的改动交给 agent，答案
**落进提交框**，不是停在 agent 面板里等人手抄。落进去的是**能改的**：框照旧
开着，人读过、改过，回车才提交。

答案里的话要洗一遍才进框（`ai_ask::the_message_of_the_commit`）：跳过代码围栏、
跳过 markdown 标题、剥掉首尾的引号，取第一条像 Conventional Commits 的行
（冒号前面是一小段小写的词：`feat` / `fix` / `refactor(ui)`，冒号后面有话说）；
一条都不像时，退回答案的第一行——那也是一句说明，人可以改。

**复用**：↑ 与 ↓ 在**这个仓库**写过的提交说明之间走，像 shell 走命令历史。
- ↑ 往更老的走，↓ 往更新的走；走到头就不动了（最老的说明就是最老的）；
- 人在框里写字，历史就放下了——写的是自己的话，不是别人的；
- 走回来时，刚才写的那句话**原样回来**。

**存哪儿**：会话旁边的 `commit-messages.json`
（[workbench/commit_messages.rs](../crates/platform/src/workbench/commit_messages.rs)），
**按仓库分开**。VS Code 也是按仓库分的（`SCMInputHistory` 的 key 是
「provider 标签 + 仓库根」），只是它存在工作区存储里，我们存在会话旁边。

**和 VS Code 不一样的地方**：VS Code 记的是**输入框里出现过的每一个值**
（打字就存，存 100 条）；我们记的是**真的提交出去过的说明**（每个仓库 20 条）。
少存的是没提交就丢掉的话，多存不了的是半句话。

**这不是 `git log`**：`git log` 给的是已经提交上去的说明；这里给的是这个人
在这个仓库里写过的说明——改过一次提交说明之后，旧的那句也还在。

### 任务：文件里写的任务

原来只有一个「构建」按钮：它按 `Cargo.toml` / `package.json` / `go.mod` 猜一条命令，
跑完就完。现在任务系统是 VS Code 那套。

**读哪个文件**：`<工程>/.vscode/tasks.json`，字段跟 VS Code 一样
（`vs/workbench/contrib/tasks/common/jsonSchema_v2.ts`）：`label`（**必须有**）、
`type`（`shell` / `process`，不写就是 `process`）、`command`、`args`、
`options.cwd`、`group`、`dependsOn`、`dependsOrder`、`problemMatcher`、
`presentation`、`isBackground`、`detail`、`hide`。

**变量**：`${workspaceFolder}`、`${workspaceFolderBasename}`、`${file}`、
`${fileBasename}`、`${fileExtname}`、`${fileDirname}`、`${cwd}`、`${userHome}`、
`${env:NAME}`、`${pathSeparator}`、`${/}`。不认的变量**原样留着**——
填不上要看得见。

**怎么跑**：
- 命令「**运行任务…**」列出文件里的任务（fuzzy 过滤，↑↓ 挑，回车跑，Esc 取消）；
- **Ctrl+Shift+B** 跑 `group` 里 `isDefault` 的那个；文件里没有这样的任务时，
  仍旧按 manifest 猜 cargo/npm/go（老行为不丢）；
- 命令「**运行测试任务**」跑 `group: test` 里 `isDefault` 的那个。

**dependsOn**：被依赖的任务**先跑**，而且是**递归**的（`a` 依赖 `b`、`b` 依赖 `c`，
那么 `c` → `b` → `a`）。依赖的任务不在文件里，或者任务依赖它自己，都**说出来**。

**problemMatcher**：任务说的话里藏着问题。匹配器知道哪一段是文件、哪一段是行、
哪一段是消息，把问题读出来放进「**问题**」面板，点一下就跳到那一行。

- 内置的有 `$rustc`（**我们的**：`rustc` 的输出是两行的——先
  `error[E0308]: mismatched types`，再 `  --> src/main.rs:4:18`，
  所以 `$rustc` 是两个模式的匹配器）、`$gcc`、`$tsc`、`$eslint-compact`、
  `$eslint-stylish`、`$go`、`$msCompile`；
- 也能在文件里**自己写**：

  ```json
  "problemMatcher": {
    "owner": "my-tool",
    "pattern": {
      "regexp": "^(.*):(\\d+): (.*)$",
      "file": 1, "line": 2, "message": 3
    }
  }
  ```

  组号从 1 起；`location` 那个组可以写 `12`、`12,5` 或 `12,5,13,7`。
  模式写成数组就是多行的匹配器，最后一个可以写 `"loop": true`——
  文件名说一次，后面每一个错误各是一个问题（eslint 的长格式就是这样）。

**和 VS Code 不一样的地方**：
- 我们一次只跑一个任务（老设计如此），所以 `dependsOrder: parallel` 也是顺序跑的；
- `$rustc` 是我们自己的匹配器：VS Code core 的内置表里没有它（那儿是
  `msCompile`/`gulp-tsc`/`cpp`/`csc`/`vb`/`lessCompile`/`jshint`/
  `jshint-stylish`/`eslint-compact`/`eslint-stylish`/`go`），Rust 扩展才有；
- `fileMatch`（匹配器只对哪些文件生效）我们还没读；
- `type` 认 `shell` 和 `process`，别的那种（`npm`、`typescript`……）
  **说清楚**「只有扩展能跑」，不假装跑过了。

### 终端：选哪个 shell、开几个、命令到哪儿了

原来终端只有一个，还是**硬编码**的：Windows 上是 `cmd.exe`，别的机器上是 `sh`。
现在这三件事都做了。

**profile（选哪个 shell）**

键名跟 VS Code 一样：`terminal.integrated.profiles.<平台>` 与
`terminal.integrated.defaultProfile.<平台>`，平台是 `windows` / `linux` / `osx`
（macOS 在键里叫 `osx`，不是 `macos`——这是 VS Code 的写法，settings 文件得通用）。

```json
{
  "terminal.integrated.profiles.windows": {
    "PowerShell": { "path": "powershell.exe", "args": ["-NoLogo"] },
    "My Bash": { "path": "C:\\Program Files\\Git\\bin\\bash.exe", "env": { "LANG": "C" } }
  },
  "terminal.integrated.defaultProfile.windows": "PowerShell"
}
```

- 认的字段是 `path`、`args`（一个字符串或一串都行）、`env`；
- **写坏的一个 profile 不带走其余的**，错的**说出来**；
- 编辑器自己也会**找到机器上的 shell**（Windows 上是 PowerShell、命令提示符、
  Git Bash、WSL；别的机器上是 bash、zsh、sh），在列表里标成「**自动找到的**」，
  排在人写的**后面**——人没主动要的 shell 不该抢在前面；
- 命令「**选择默认终端…**」列出所有 profile（fuzzy 过滤、↑↓ 挑、回车定、
  Esc 取消），选中的名字写进**用户的** `settings.json`；
- 默认的 profile 指向一个**不存在的名字**时，说出来，并退回第一个能用的。

**多实例（开几个）**

- 终端可以开好几个，各自有各的屏幕、光标和 shell；
- 底部面板上方**一行标签**写着「几号 + 是哪个 profile」，**点一下就换过去**；
- 命令「**新建终端**」再开一个（没有键位，VS Code 的这两个命令也没有）；
- 命令「**结束终端会话**」只关掉**当前这一个**，其余的不受影响；
- shell 自己退出时**屏幕留着**（VS Code 也是这样），标签上写明「结束了」。

**shell integration（命令到哪儿了）**

编辑器跟 shell 用 VS Code 那套 `OSC 633` 序列对话：

| 序列 | 意思 |
|---|---|
| `A` | 提示符出来了 |
| `B` | 命令开始了 |
| `C` | 命令在跑了 |
| `D;<退出码>` | 命令结束了，退出码是几 |
| `E;<命令行>` | 命令行长什么样 |
| `P;<键>=<值>` | 属性（比如当前在哪个目录） |

- 序列**从屏幕上拿掉**——人看不见它，其余部分照样看得懂；
- 一条序列被一次读取**切成两半**也认得出（解析器把后半截留着）；
- 认得出来的 shell：**bash**（`--init-file`）与 **PowerShell**
  （`-NoExit -Command "try { . \"脚本\" } catch {}"`——**包在 try 里**：
  Windows 的执行策略可能拒绝这个脚本，VS Code 也是这么绕过去的；
  被拒绝时终端**照样能开**，只是没有集成）；
- **zsh 暂时没有集成**（它要 `ZDOTDIR` 那一套文件，VS Code 另有一整套）；
- **cmd.exe 没有集成**（VS Code 对它另有一套 doskey 的做法）。

**和 VS Code 不一样的地方**

- profile 只从**用户的** `settings.json` 读：工作区设置那边存的是扁平的
  字符串，放不下对象；
- 终端标签是**底部面板里的一行**，不是独立的标签页；
- 退出码与当前目录**画在面板的标题旁边**：「上一条命令退出码 1 · 在 C:\work」。

### 调试：异常断点、日志点、监视与重新启动

原来调试只有「行断点」，异常断点、日志点、函数断点、监视表达式、重新启动
**一个都没有**。现在这几样都做了。

**异常断点（程序自己出岔子时停下来）**

- 适配器在握手里说它能抓哪些异常（`capabilities.exceptionBreakpointFilters`），
  编辑器**照它说的列**，**不自己造**——编辑器不知道适配器认哪些异常；
- 每个异常一行，前面是 `☑` / `☐`，**点一下开关**；
- 开了哪些会发给适配器（`setExceptionBreakpoints`），用的就是适配器给的那个名字；
- 适配器**不认识**的名字**说出来**（「适配器不认识这个异常：…」），
  不当成已经开了。

**日志点（不停在那儿，只记一句）**

- 断点上按 **Ctrl+Alt+F9**，写一句要记的话（框上写着「记什么」）；
- 这句话**跟着断点一起发给适配器**（`setBreakpoints` 里的 `logMessage`）——
  **VS Code 的 logpoint 就是这个**，不是另立的一套机制；
- 侧栏的断点行写着「记「…」」，一眼能看出这是日志点而不是普通断点；
- 断点被拿掉时这句话**一起走**；写成空的等于没写。

**函数断点**

- 侧栏「函数断点 · 点这里加」写函数名，回车放上；
- 放上去走的是 `setFunctionBreakpoints`（VS Code 用的同一个请求）；
- 同一个函数**不放两遍**；点一下列表里的函数名就拿掉。

**监视表达式**

- 侧栏「监视 · 点这里加」写一个表达式；
- 程序**每停一次**，编辑器就把这些表达式在当前栈帧里求值，值显示在表达式右边；
- 求值走**自己的一条通道**（`context` 是 `watch`），**不进适配器的记录**——
  监视是编辑器自己的事，不该混进调试控制台的流水；
- 表达式求不出来时，**把原因说出来**（「… 求不了：…」）。

**重新启动**

- 命令「**重新启动调试**」，键位 **Ctrl+Shift+F5**（VS Code 一样）；
  调试侧栏的标题上还有一个「重新开始」按钮；
- **能不能重启是适配器说了算**：它说不行，编辑器就**把原因说出来**
  （状态栏一句、调试输出里一句），不会假装重启过了。

**和 VS Code 不一样的地方**

- 异常过滤器的名字**只认适配器给的**，编辑器不自造；
- watch 的求值走独立通道，答案不进适配器的 transcript；
- `restart` 的语义由适配器决定，失败要**说出口**；
- **数据断点目前只有协议层**（`setDataBreakpoints` 与请求方法），
  **没有「右键一个变量加断点」的完整链路**——这是还没做的部分，别当成已有。

### 扩展：键位、设置、调试器与任务类型

原来扩展只能加**命令、视图、菜单、主题、语言、片段、语法**七种东西。
现在多了四种，每一种都**真的用上了**。

**键位（`contributes.keybindings`）**

- 键的写法跟 VS Code 一样（`"ctrl+shift+p"`），`when` 也是 VS Code 的条件写法；
- 这个键**放在扩展自己的命令上**：命令已经在命令表里了，键也就在那儿；
- **命令已经有键的时候，扩展的键不夺它**——编辑器自己的键不被扩展拿走；
- **人自己写的键最大**：`keybindings.json` 里的键在扩展的键**之后**放上去；
- 键读不出来、或者命令不在，**说出来**，不是悄悄丢掉。

**设置（`contributes.configuration`）**

- 设置页里多了一个分类：**扩展**；
- `type` 决定它怎么改：`boolean` 是开关、`number` 是数字、`string` 是文本，
  有 `enum` 的是一张**选择的单子**；
- 改它**写进用户的 `settings.json`**，键就是设置的名字；
- **种类是编辑器改不了的（`array`、`object`）就说出来**，那个设置**不上页面**
  ——改了却没反应的设置比没有更坏；
- **一个设置的名字属于一个扩展**：先来的赢，后来的被说出来。

**调试器（`contributes.debuggers`）**

- `launch.json` 里的 `"type"` 点名的是**调试器的种类**：带来那种种类的扩展，
  就是它来调试；
- 适配器的程序在**扩展自己的文件夹里**；`runtime` 说它跑在哪个程序里（`node`），
  **适配器是那个程序的第一个参数**；
- **没有 `program` 的调试器不算调试器**：没有东西可以启动，说出来；
- 一种种类**属于一个扩展**：先来的赢；
- 配置里点名的种类**没有扩展带来**，编辑器**说出来**并且**不启动**；
- `type` **也发给适配器**（DAP 的 `launch` 请求里有 `type`）。

**任务类型（`contributes.taskDefinitions`）**

- `tasks.json` 里的 `"type"` 点名的是**任务的种类**；
- 这种任务**可以没有 `command`**：跑它的是扩展，不是编辑器；
- 任务里**不是编辑器自己的字段**（`script` 之类）**交给扩展**——它们是扩展要的；
- `required` 里的字段**必须有**，少了就说出来——扩展跑不了它；
- 任务的 `command` 说**扩展的哪条命令**来跑它。

**和 VS Code 不一样的地方**

- VS Code 跑自定义任务靠「任务提供者」（`Tasks.registerTaskProvider`），
  我们**还没有那个 API**：这里是**任务里的 `command` 点名扩展的命令**，
  任务自己的字段作为**参数**交给它；
- 扩展的设置**编辑器改得了**（在设置页里），扩展自己**还读不到**
  （还没有 `workspace/configuration` 这个方法）。

### 通知：角上的消息与通知中心

原来编辑器说的话只有一条路：状态栏中间那一行 `self.status`。下一件事一说，
上一句就没了——「保存不了这个文件」和「好了」长得一模一样。现在分成两层：

**角上的消息（toast）**——`crates/platform/src/ui/toast.rs`

- 浮在窗口**右下角**、状态栏**上面**，最多**三条**（VS Code 的
  `MAX_NOTIFICATIONS = 3`）：角落里堆满消息的角落是读不了的角落。
- **按种类自动过期**：提示 10 秒、警告 12 秒、错误 15 秒——VS Code 的
  `PURGE_TIMEOUT` 就是这三个数，**越严重待得越久**，因为看漏了的人需要时间读。
- 左边一道**颜色条**加一个图标说清多严重（`info` / `warning` / `error`），
  右上角一个**叉**关掉它。
- **消息上可以带按钮**，按钮写的是**命令 id**，按下就跑那条命令。按钮与画它
  的地方是同一处算出来的（`the_boxes`），所以**画在哪儿就点在哪儿**。
- 同一句话**连着说两次只算一次**（半秒之内）：重复的消息是没人读的消息。

**通知中心**——状态栏最右边一个**铃铛**（`status_bar::Bell`）

- 图标跟 VS Code 一样：没消息是 `bell`，有没读过的消息是 `bell-dot`，
  不打扰时是 `bell-slash` / `bell-slash-dot`。
- 点开是**所有消息的列表**（新的在上面）：`↑`/`↓` 走，`Enter` 跑选中那条的
  第一个按钮，`Esc` 关掉。列表上有「**全部清除**」与「**不打扰**」两个按钮。
- **打开列表就算读过了**：没读过的条数归零（VS Code 的 `newNotificationsCount`
  在打开中心时清零）。
- **不打扰**时消息**照写不误**，只是**不浮在角上**。

**接进编辑器的地方**

- `refuse()`（编辑器拒绝一件事）现在**同时**升起一条错误消息。
- 资源管理器里删掉文件之后，角上会浮一条消息，**带一个「撤销」按钮**，按钮
  跑的就是 `explorer.undoDelete`。
- 命令 id 与 VS Code 一样：`notifications.showList` / `notifications.hideList` /
  `notifications.toggleList` / `notifications.clearAll` /
  `notifications.toggleDoNotDisturbMode`。

**和 VS Code 不一样的地方**

- 消息的**按钮**跑命令时**不再问命令的 `when` 条件**：按钮是编辑器递到人
  手里的**提议**，人接了提议，命令就跑。命令自己该说的话照说
  （`run_the_command` 与 `run_named_command` 分开了）。
- VS Code 的通知中心有**来源**（source）这一层，我们的消息没有来源，
  列表里只有消息本身。

### 片段：同编号的占位符一起填

VS Code 的 `OneSnippet` 把占位符**按编号分组**
（`snippetSession.ts` 的 `groupBy(_snippet.placeholders, Placeholder.compareByIndex)`），
一组就是一个「停靠点」：Tab 走到这一组时，**组里所有位置一起被选中**，
所以打一个字会同时写进所有同编号的位置。我们照这个做：

- 解析时**不再按编号去重**（原来 `seen` 只留第一处），同编号的每一个位置都留着；
- 解析时**补上 `$0`**（VS Code 的 `parse(template, true)`）：片段有占位符时，
  末尾多一个空的落点，那是没有填完时光标最后待的地方；
- `SnippetSession` 按编号分组，`$0`（最后那个落点）排在最后；
- Tab / Shift+Tab 在**组**之间走，走到哪一组，那一组的**所有位置**一起选中；
- 走到最后一组时**片段结束**：Tab 键又是缩进键了（VS Code 在
  `isAtLastPlaceholder` 时 `cancel()` 掉会话，行为一样）；
- 状态栏里的「片段 1/3」数的是**组数**，不是位置数。

### 位置怎么跟着文字走

原来靠「光标位置 + 长度差」推算，多光标一打字就错。现在改成**照着实际的编辑走**：

- 编辑器每次改文字都会记下这次改了哪些区间（`Editor::last_change()`），
  占位符按这些区间重算位置：一个位置在某个编辑之前就跟着它挪，
  被编辑盖住的那些位置就长成新文字那么大；
- 多光标打字时那几个编辑在**同一个事务**里，所以一次就把所有位置算对；
- 判断「文字有没有变」用的是**缓冲区版本号**，不是长度——长度没变但字换了
  （把 `a` 改成 `b`）也算变了。

### 语义 token 与诊断

- 渲染层没有 italic/bold（`TextStyle` 只有 color/size/line_height/family），
  所以 modifiers 通过**映射到 `HighlightKind`** 来体现效果：
  `readonly` → `Constant`、`documentation` → `Comment`。
- 诊断的 `relatedInformation` 变成 depth=2 的子行，可点击跳转；
  `tags`（1=不需要、2=已废弃）追加在问题行的说明里。

### 代码操作

- 分组取 kind 第一个点之前的一段（`quickfix` / `refactor` / `source`），
  组内保持服务器给的顺序。
- disabled 的项**画出来但不可选**，旁边写明服务器给的理由。
- 请求带 `context.only`（`quickfix` / `refactor` / `source` 三种都要）。
- 服务器把改动留在自己那边、只回一个名字时，走 `codeAction/resolve` 问第二次。

---

## 已实现、不要再重复排查的（对照时容易误报）

- **context key 表达式解析器**：`crates/platform/src/config/when.rs` 已经完整实现
  `editorTextFocus && !editorReadonly` 这类表达式、`resourceLangId == rust` 比较与
  `resourceFilename =~ /\.md$/` 正则比较，`keybindings.json` 也能解析并加载
  （`config/keybindings.rs`）。**键太少**与**改键不落盘**都已经补上了，见上面
  「context key 与 when 表达式」与「改键落盘」。
- **命令注册表与命令面板显示键位**：`crates/platform/src/workbench/commands.rs` 有完整命令表，
  面板会显示键位（`ui/command_palette.rs:393`）。
- **多光标**：Alt+Click 加光标（`lib.rs:7852`）、Ctrl+D 选下一处（`lib.rs:2899`）、
  键盘列选择（`crates/platform/src/editor/multicursor.rs`）、多光标一致插入与重合选区合并
  （`crates/editor-core/src/lib.rs:866`）都在。
- **撤销的「按资源分组」语义**：VS Code 的 `undoRedoService` 是单一栈按资源分组，
  我们用「每文档一条栈 + 跨文件组栈」达到了等价行为（`crates/platform/src/services/filesystem/workspace_undo.rs`）。
  真正缺的是 cursorUndo 与命令化——**两个都补上了**（`editor.cursorUndo`，
  Ctrl+U，见上面「光标的撤销」）。
- **折叠**：能折的地方由语法树说了算，折叠状态记锚点，跟着文字走；
  `editor.foldAll`/`editor.unfoldAll`/`editor.toggleFold` 命令也在（`commands.rs:545-547`）。
  缺的是 LSP foldingRange 与按缩进折叠。
- **括号**：光标旁的配对括号有底色，字符串与注释里的括号不算。
- **软换行**：`crates/ui/src/layout.rs` 的 `wrap()` 会按宽度折行，
  只是没有 `editor.wordWrap` 这个开关（永远折）。
- **缩进参考线**：按 `editor.tabSize` 画（`crates/platform/src/editor/editor_view.rs`）。
- **查找**：侧边栏搜索面板有正则/大小写/全字（`crates/platform/src/ui/search.rs:216-217`）
  与增量索引缓存（`ui/search.rs:693`）；文件内查找条（`editor/find.rs`）也接上了。
- **Git 内联变更标记**：行号旁的绿/黄/红色带已经有了（`crates/platform/src/services/source_control/git.rs:328`），
  只是操作面停在文件级。
- **热退出**：每 5 秒备份一次、启动时恢复，都有了；缺的是窗口会话隔离与更短的周期。
- **hover**：走通用请求通道实现了（`lib.rs:9035`），只是没有独立协议类型与能力声明。
- **fuzzy 搜索与最近使用**：**已经补上了**（`crates/platform/src/fuzzy.rs` 评分器 +
  `crates/platform/src/workbench/recent.rs` 的 `recent.json`）。命令面板、快速打开、
  补全三处都按 fuzzy 分数排；空查询时最近用过的置顶。见上面「fuzzy 搜索与最近使用」。
  快速打开的 `>`/`:` 前缀**也已经补上了**，见上面「快速打开的前缀」。
- **扩展的贡献点**：`crates/extensions/src/manifest.rs` 现在读 commands / views / menus /
  themes / languages / snippets / grammars **和** keybindings / configuration / debuggers /
  taskDefinitions；编辑器那一侧在 `crates/platform/src/services/extensions/extension_services.rs`
  （`keybindings_of` / `settings_of` / `debuggers_of` / `task_definitions_of`）。
  见上面「扩展：键位、设置、调试器与任务类型」。
- **角上的消息与通知中心**：**已经补上了**（`crates/platform/src/ui/toast.rs`
  的 `Toasts` / `Severity` / `ToastButton`，`status_bar::Bell` 的铃铛，
  `lib.rs` 的 `refuse` → 错误消息）。见上面「通知：角上的消息与通知中心」。

### 资源管理器：键盘、多选、菜单、撤销删除

照着 VS Code 的 Explorer 补了这几样，做法记在这里，后来的人别当成 bug：

- **谁有键盘**：点中一行，树就拿走键盘（`explorer_focus`）。`When::ExplorerFocus`
  的键只在树有键盘时成立，`command_of_the_key` 会先找这类命令、不成立就让给
  「一直都在」的那条——所以 **F2** 在树里是重命名文件、在正文里是重命名光标处的名字，
  **Ctrl+C/X/V/Z** 同理。命令表的「同一键冲突」检查因此放行「树的一条 + 正文的一条」
  这种组合（`CommandRegistry::conflicts`）。
- **树里的键**：↑↓ 走行（自动滚动）、Home/End、←→ 折叠/展开（展开的目录 → 右走子项，
  子项 → 左回父目录）、Enter 打开、Backspace 回上层目录、Esc 把键盘还给正文。
  正文里按的字母在树有键盘时**不会打进文档**，但树也还没有「打字过滤」。
- **多选**：`explorer_selection: Vec<PathBuf>` + `explorer_anchor`。单击选一个，
  Ctrl+单击加/减，Shift+单击按可见行取区段。选中的行按
  `list_active_selection_background`（树有键盘）/ `list_inactive_selection_background`
  （树没有）画底色，不再是名字前面加个「●」。
- **删除**：删的是整个选择，只问一次；删完把每条记进 `explorer_deleted`。
- **撤销删除（Ctrl+Z，树有键盘时）**：去**系统回收站**里把文件拿回来，不是编辑器自己
  另存一份。Windows 上按 `$Recycle.Bin\<SID>\$I…` 记录里的原始路径配对 `$R…` 文件，
  再搬回原位（[`workspace/trash.rs`](../crates/workspace/src/trash.rs) 的 `put_back`）。**只对本次会话记着**，重启后
  不再有这条撤销；回收站里读不到/没有这个文件时如实说，让人自己去回收站还原。
- **右键菜单**多了三项：复制相对路径（相对项目根）、在文件管理器中显示
  （Windows 用 `explorer /select,`）、在终端中打开（终端从这个路径的目录起，
  已经在跑的终端会先关掉再起）。

### 文件树：展开态、角标与筛选

P2-5 剩下的几样补上了，做法记在这里，后来的人别当成 bug：

- **展开态记在哪**：树每变一次，就把「当前打开的目录」写进 `session.json` 的 `expanded`
  字段（`workbench/session.rs` 的 `Session.expanded`），存的是**绝对路径**列表。
  换了工程旧路径自然失效，不会把别的工程的目录拉进来。
- **为什么存绝对路径**：相对路径换台机器就没了，绝对路径在同一个工程里一直对。
  目录名里带空格、带中文都不怕（存的是路径本身，不是拼出来的字符串）。
- **重开窗口怎么恢复**：树是**懒读**的（没展开的目录根本没读盘），所以不能一把全展开：
  `FileTree::expand` 先把**祖先目录逐层打开**，再打开自己（`crates/workspace/src/tree.rs`）。
  多根工作区里每个根各开各的（`FileForest::expand_paths`）：**被点名的那个根**会开，
  没被点名的保持关闭；根里有路径被点名时，根也跟着开（不然看不见它下面的目录）。
- **角标**：字母写进行右侧（`Row.detail`，`ui/workbench_chrome.rs` 的 `tree_rows`）。含义照 VS Code：
  `M` 改过、`A` 新增、`D` 删了、`R` 重命名、`C` 未合并、`U` 未跟踪、`!` 冲突。
  VS Code 把冲突画成实心圆，我们只有字母可用，用叹号免得跟别的字母混。
- **目录上的字母**：目录自己不一定改过，但里面的文件改了。目录显示的是**它下面最重要的那个**
  （`!` > `D` > `M` > `A` > `U` > 其他），一眼扫过去就知道哪里有麻烦。
- **git 查询不挡窗口**：`git status --porcelain` 放到**后台线程**
  （`std::thread::spawn` + `mpsc::channel`），每 5 秒问一次，结果到了才画。
  窗口不等 git，大仓库也不会卡住。
- **筛选框**：树顶上有一个输入框（`sidebar::FILTER_HEIGHT` 给它留位），写下文件名的一部分，
  树里就只剩这些文件。命令是 `explorer.toggleFilter`（**没有键**，从命令面板进）；
  **在树上直接打字也会进筛选框**，这是 VS Code 的做法。
- **筛选是重新读盘的**：筛选找的是「不知道在哪儿的文件」，所以关着的目录也要读
  （`FileTree::filtered`）。匹配的是**文件名**（不分大小写）；文件夹的名字里也有这个词时，
  它下面的东西全都在。筛完画的是**另一棵树**，面板自己的树没动过，筛选框一关就回来了。
- **筛选框开着的时候，树不响应展开**：画出来的是筛选出来的那棵树，
  在面板自己的树上展开一个目录，人在屏幕上什么也看不到。
- **拖拽复制**：拖的时候按住 **Ctrl**（Windows/Linux）或 **Alt**（macOS）是**复制**不是移动，
  这跟 VS Code 一样（`vs/workbench/contrib/files/browser/views/explorerViewer.ts` 的
  `isCopy`）。放下去的那一行有高亮底色（`list.dropBackground`），人一眼看得见文件落在哪。

---

## 最后一公里：符号、可访问性、语言能力、行尾、监听、热退出、格式化与保存钩子

这是 P2-16 ～ P2-23 的做法。**行为对不上 VS Code 的地方都写在每一条里**，
后来的人可以直接照着改，也别把它当成 bug。

### 面包屑的符号（P2-16）

路径后面接符号链，链是从服务器给的**符号树**里挑出来的：包含光标那一行的最外层到最内层。
点击一段就打开它指向的那一行——`Crumb` 多了一个 `line`，是路径和符号的分别：路径的 `line`
是 `None`，符号的是行号（一基）。

- **什么时候问**：文件打开时、切到它时问一次 `textDocument/documentSymbol`。答案同时给
  大纲面板与这一行，`OutlineRequest` 说这一次是给谁的（`panel: true/false`）。
- **什么时候重算**：光标换到另一行时才重算链（`pane.crumb_line` 记着上次算的是哪一行）。
  同一个函数里挪光标，链没有变，不重算。
- **服务器不说符号时**：这一行还是路径，没有空格子也没有「正在加载」。
- **和 VS Code 不一样**：VS Code 的面包屑是一层一层**下拉**（点类型可以选兄弟类型），
  这里点一段是**跳**到那一行。下拉要有菜单，这一轮没有做。

### 可访问性层（P2-17）

窗口的语义树在 `crates/platform/src/accessibility.rs`：`Role`（窗口 / 菜单栏 / 工具栏 /
面板 / 树 / 列表 / 编辑器 / 文字 / 状态栏 / 一组）、名字、值、位置、键盘在哪、子节点。
`NativeApplication::the_accessibility_tree()` 每次问的时候重新算——窗口每敲一个键就变了。

三处用它：

1. **可访问性视图**（命令 `workbench.showAccessibilityView`，**没有键**，从命令面板进）：
   把树写成缩进的文字开成一页，**只读**。它是窗口那一瞬间的照片。
2. **布局 JSON**：`the_numbers_of_the_layout` 多一个 `accessibility`，里面是 `parts`（几个
   部分）和 `text`（同一棵树）。窗口级检查读它，不必知道树是怎么搭的。
3. **树本身**：`Node::at(point)` 回答「这一点下面是什么」，`Node::the_focused()` 回答
   「键盘在哪儿、怎么走到的」。

**没有做**：读屏软件的桥。Windows 要 UIA、别的系统要 AT-SPI，桥需要一个平台依赖
（accesskit），这一版的仓库里没有它。树是桥要的接口，桥不在；**别的编辑器（Zed）也没有
这层桥**，所以这不是漏做了一步，是这一步还没开始。

### 四个语言能力（P2-18）

四个请求都走 `Client` 的 `request_document_*`，答案走一条**共用的路**
（`drain_documents`）：答案是哪个问题，`DocumentQuery` 说着。`ServerCapabilities`
多读五个字段：`documentFormattingProvider`、`documentLinkProvider`、
`foldingRangeProvider`、`selectionRangeProvider`、`colorProvider`。

- **折叠**：服务器说的行区间（`foldingRange`）变成行号旁的箭头，与语法树给的那些
  **并在一起**（同一个区间只画一个箭头）。树看不见的区域（比如一段 `#region`）也能折了。
  文本改了以后服务器的区间会先留着旧的，等下一次问回来再换——区间是按行说的，行号漂了
  最多让箭头晚一次刷新。
- **链接**：`Ctrl+单击`先看光标下有没有 `documentLink`。`file:` 的开文件；`http(s)` 的交给
  系统（`services/filesystem/opener.rs`，起程序**不等它**、输出接空）；别的协议**一律不运行**——
  地址是从文档里来的，不是从人手里来的。
- **按层选区**：`Shift+Alt+→/←`（扩展/收缩）先问服务器要光标处的 `selectionRange` 链
  （最多等 120 ms）；有链就按链走，没有就还是语法树那套规则。
- **颜色**：`documentColor` 的区间里，光标落上去时状态栏写 `#rrggbb`（有透明度时写八位 +
  百分比）。**没有色块**：色块要画在行号旁边，那要改 `frame.rs` 的 gutter 绘制；这一轮
  先让颜色「说得出」。

**什么时候问**：文件打开时、保存之后。打字过程中不问——三个答案都是关于整个文档的，
每敲一个键问一次只会让服务器忙。**和 VS Code 不一样**：VS Code 在文档变化后增量地问，
这里是在两个明确的时刻问。

### 行尾策略（P2-19）

三个设置：`files.eol`（`"\n"` / `"\r\n"` / `"auto"`）、`files.insertFinalNewline`、
`files.trimFinalNewlines`。三层设置（用户 / 文件夹 / 工作区）都认，设置页里也有。

- **写盘用哪个行尾**：`Eol::Auto` 用文件打开时的那个；写了具体值就用那个值，**文档记住它**，
  下一次保存还用同一个。
- **末尾的换行**：`trimFinalNewlines` 先删掉末尾所有空行（只留最后一行），
  `insertFinalNewline` 再补一个。两个一起开 = 末尾**恰好一个**换行。两个都是**一次事务**，
  一次 Ctrl+Z 回退；屏幕上的文本也跟着变，存下去的就是屏幕上看到的。
- **混合行尾**：文件里有两种行尾时，**打开就说**「两种行尾都有：保存时按原来的写法写回去」。
  这种文件**不会被改成一种**：`files.eol` 写了具体值也不改——把 `\r\n` 换成 `\n` 会重写
  没人碰过的行，而哪一行该是哪种行尾没有诚实的答案。保存时它原样写回（`\r` 留在行尾，
  与打开时一致）。
- **保存为**也遵守 `files.eol`：新文件的第一个行尾就是设置说的那个。

**和 VS Code 不一样**：VS Code 会把混合行尾统一成多数派的那个；这里不统一，只说。

### 目录级监听（P2-20）

`crates/workspace/src/dirwatch.rs` 的 `DirectoryWatcher` 每 2 秒看一次**树读过的目录**
（根，以及展开过的目录），把名字与上一次比：

- 新出现的名字 → 「文件树：X 出现了」；不见了的 → 「文件树：X 不在了」；
  多个就数个数字（「多了 3 个」），一行能读完。
- 有变化就让树重读（`FileForest::refresh`），选中和锚点里已经不存在的路径清掉。
- **只比读过的目录**：没展开的目录没人看，整棵树每两秒读一遍是大项目付不起的价。
- **面板没开着也比**：原来只有「文件」面板在屏幕上时才刷新，现在不是了——面板关着，
  树仍然是树的真相。

**和 VS Code 不一样**：VS Code 用系统的文件通知（`ReadDirectoryChangesW` 一类），
这里是轮询，延迟最多 2 秒，开销是每次读那几个目录的名字。

### 热退出的工程隔离（P2-21）

备份按**工程**分目录：`%APPDATA%\CodeWeaver\hot-exit\<工程根目录的哈希>\`。
哈希与语义索引的缓存是同一个函数（`mobius_workspace::cache::the_name_of`），
所以一个工程在备份里和在缓存里是同一个名字。没有工程的窗口用 `no-project`。

- 打开一个工程，**只读回那个工程**的备份；别的工程的备份原地不动。
- 工程变了（打开文件夹、打开工作区、树挪到某个目录）→ `project_roots` 跟着变，
  备份的落点跟着变。
- 工程的根是**真实路径**（`canonicalize`），同一个文件夹的两种写法是一个工程。

**没有做**：同一个工程的两个窗口仍然共用一个备份目录（同一个工程的工作本来就该一起回来）；
窗口自己的会话（标签、分屏）还是按窗口存的，这部分没有变。

### 格式化的时机（P2-22）

手动保存时，**先格式化再写盘**：

1. 服务器支持 `documentFormattingProvider` 时，请求**整个文档**的格式化（不是选区）。
2. 答案最多等 `THE_WAIT_FOR_THE_FORMATTING`（300 ms）：等到就**先改进缓冲区**（一次事务），
   再写盘——**只写一次**，写下去的就是排好的样子。
3. 等不到就先写现在的文本，答案到了再写**那一个标签**（`save_after_format: Option<TabId>`，
   不再是「当前活动标签」——期间切了标签也不会存错文件）。
4. 保存的是**后面的标签**时，服务器没跟这个文档：**说出来**（「切到它再保存就会排版」），
   不假装排过。

**代价**：保存最多多等 300 ms（只在 `editor.formatOnSave` 开着、服务器说它会格式化时）。
VS Code 的格式化也在写盘前，但它等的是异步的保存流程；这里用一个小等待换「只写一次」。

### 保存钩子（P2-23）

编辑器在写盘前给扩展发 `save/willSave`：`{uri, path, text, reason}`，`text` 是**将要写下去
的文本**；写盘后发 `save/didSave`：`{uri, path}`。

- 只发给声明了 `workspace.read` 或 `workspace.write` 的扩展：保存是文件的消息，读不了
  文件的扩展不该听到。
- 只发给**进程**扩展：Wasm 模块的对话是一次一问，没有地方放一条它没问过的通知；
  发给它会被拒，编辑器说得清楚。
- **不等回答**：保存不等扩展，扩展慢了是扩展的事。

**和 VS Code 不一样**：VS Code 的 `onWillSaveTextDocument` 可以让扩展**改文本**
（save participant）。这里的钩子是**通知**，不是编辑：要改文本的扩展得跑一条命令、
通过 `editor/replaceSelection` 改，再等下一次保存。做「扩展在保存时改文本」要一条
「答案带回编辑」的请求，这一轮没有做。

### 同步文档

- [EXTENSION_API.md](EXTENSION_API.md) 的协议部分补了两条通知；
- [README](../README.md) 的「当前状态」补了这一批；
- 布局 JSON 多了 `accessibility`，窗口级检查可以读；没有新增窗口级脚本。
