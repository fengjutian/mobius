# 与 VS Code 的实现差距清单

这份清单记的是 **CodeWeaver 相对 VS Code 还没实现的细节**。
参照物是仓库里 vendored 的 VS Code 源码（`vscode-main/`，MIT 许可），
抄的是它的**行为定义与边界条件**，不是它的 DOM 渲染层。

- 核查方式：ripgrep 静态检索 + 源码阅读，每条都带我们仓库的 `file:line` 证据。
- 判定原则：**只报能证实的**。没有在源码里找到实现，就写「零命中 + 搜过什么」。
- 时间：2026-12-06，对应仓库 HEAD `e3fa15f`。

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

## 核查方法上的一个坑（先看这条）

`crates/platform/src/lib.rs` 有 **1.35 MB**。本机 ripgrep 的**目录级**检索会
**静默跳过**超过约 1 MB 的文件，glob 过滤也会连带把它滤掉。

也就是说：用 `grep crates/` 得到「零命中」就下「这个功能没有」的结论，
对 `lib.rs` 是**假阴性**。本清单里所有涉及 `lib.rs` 的结论都用
**单文件路径**重查过；后来的人继续补这份清单时也必须这么做。

---

## P0：有数据风险，或者会让人以为自己做了其实没做

| # | 差距 | 我们的现状（证据） | VS Code 参考 |
|---|---|---|---|
| P0-1 | **关窗口不检查未保存** | `crates/platform/src/lib.rs:16652` `CloseRequested` → 只 `save_session()` 然后直接关，全程没有 dirty 检查与 veto | `vs/workbench/services/workingCopy/common/storedFileWorkingCopyManager.ts:220` |
| P0-2 | **删除是硬删除，没有回收站** | `crates/platform/src/lib.rs:12330-12334` 直接 `remove_dir_all` / `remove_file`；全仓 `trash`/`回收站` 零命中 | `vs/workbench/contrib/files/browser/fileActions.ts` |
| P0-3 | **Ctrl+Shift+Z 是撤销，不是重做** | `crates/platform/src/lib.rs:17300-17304` 只判 `control_key() && "z"`，不判 shift → 常用的重做键静默回滚修改 | `vs/editor/browser/editorExtensions.ts:673` |
| P0-4 | **「保存时删除行尾空格」是空开关** | 设置读进来了（`lib.rs:1636`）、设置页也显示了（`lib.rs:5419`），但保存路径 `lib.rs:3126` 直接写 `editor.text()`，**没有任何一处裁剪行尾** | `vs/workbench/contrib/codeEditor/browser/saveParticipants.ts:58` |
| P0-5 | **没有 Save As** | `Workspace::save_as` 定义在 `crates/workspace/src/lib.rs:305`，**零调用者**；`lib.rs` 里只有 `save_over_tab`（覆盖同一路径） | `vs/workbench/services/workingCopy/common/workingCopyFileService.ts` |
| P0-6 | **冲突解决没有「比较/另存」** | `lib.rs:285` 文案只有「R 重新加载 · S 保留我的修改 · I 先不管」，没有 diff 入口 | `vs/workbench/contrib/files/browser/fileActions.ts:496` |
| P0-7 | **非 UTF-8 文件直接打不开** | `crates/workspace/src/lib.rs:349` `decode_utf8` 只剥 UTF-8 BOM，其余报 `NotUtf8`；`files.encoding`/`autoGuessEncoding`/`gb18030` 全仓零命中 | `vs/workbench/services/textfile/common/encoding.ts` |

## P1：打字时那半秒

| # | 差距 | 我们的现状（证据） | VS Code 参考 |
|---|---|---|---|
| P1-1 | **Tab 不缩进** | `lib.rs:17222` 的按键 match 里**没有 `NamedKey::Tab` 分支**；只有片段进行中 Tab 才被接管（`lib.rs:8477`）。editor-core 也没有缩进 API | `vs/editor/contrib/indentation/browser/indentation.ts` |
| P1-2 | **没有切换注释** | `toggle_comment`/`commentLine` 全仓零命中（只命中 tree-sitter 节点名）；命令表 `crates/platform/src/workbench/commands.rs:515-601` 无此命令 | `vs/editor/contrib/comment/browser/comment.ts` |
| P1-3 | **行操作整套缺失** | 移动行 / 复制行 / 合并行 / 排序行 / 删除行全无；`Alt+↑/↓` 反而被「加光标」占用（`lib.rs:17261-17270`），与 VS Code 的键位**正好相反** | `vs/editor/contrib/linesOperations/browser/linesOperations.ts` |
| P1-4 | **补全不会自动弹出** | 只有 Ctrl+Space 会请求服务器（`lib.rs:8600`）；协议层已有 `triggerCharacters`（`crates/lsp/src/protocol.rs:1210`）但无人消费 | `vs/editor/contrib/suggest/browser/suggestController.ts` |
| P1-5 | **补全请求缺 `context`** | `crates/lsp/src/lib.rs:656` 的 params 只有 `textDocument`+`position`，没告诉服务器「这次是字符触发的」 | `vs/workbench/api/common/extHostLanguageFeatures.ts` |
| P1-6 | **补全只前缀过滤、无排序、无 commit character** | `crates/platform/src/editor/completion.rs:328` 只 `starts_with`；`sort_text` 解析了却从不用于排序；`CompletionItem` 无 `commitCharacters`/`preselect`/`additionalTextEdits`/`itemDefaults` 字段（`crates/lsp/src/protocol.rs:565-583`） | `vs/editor/contrib/suggest/browser/suggestModel.ts` |
| P1-7 | **Ctrl+F 只有「区分大小写」** | `crates/platform/src/editor/find.rs:29` 只有 `case_sensitive`；而 Ctrl+Shift+F 的搜索面板**有**正则和全字（`crates/platform/src/ui/search.rs:216-217`）——同一个仓库两个入口能力不一致 | `vs/editor/contrib/find/browser/findController.ts` |
| P1-8 | **智能选区全缺** | 双击选词、三击选行、Ctrl+Alt+↑ 扩到括号都没有；`smart_select`/`expand_selection` 全仓零命中 | `vs/editor/contrib/smartSelect/browser/smartSelect.ts` |
| P1-9 | **缩进单位写死 4 空格** | `crates/platform/src/editor/editor_view.rs:30` `const INDENT_STEP: usize = 4`；`editor.tabSize` 在 `crates/platform/src/config/workspace_settings.rs:332` 被归进 **unknown 设置**丢掉 | `vs/editor/common/model.ts:1236` |
| P1-10 | **auto surround 对选区无效** | `crates/platform/src/editor/smart_edit.rs:30` 选区非空直接 `return None` → 选中一段后打引号不会包住 | `vs/editor/common/cursor/cursorTypeEditOperations.ts` |
| P1-11 | **片段同编号占位符不联动** | `crates/platform/src/editor/completion.rs:27` 解析时 `seen` 去重，同 index 只留第一处 | `vs/editor/contrib/snippet/browser/snippetSession.ts:259` |
| P1-12 | **撤销/重做进不了命令体系** | 键硬编码在事件分支里，命令表没有 `editor.undo/redo`，Edit 菜单（`crates/platform/src/ui/menu_bar.rs:96`）和命令面板都没有 | `vs/editor/browser/editorExtensions.ts:646` |
| P1-13 | **无 cursorUndo（Ctrl+U 回上次光标位置）** | `crates/editor-core/src/lib.rs` 的 undo/redo 只回放文本；`cursor_undo` 零命中 | `vs/editor/contrib/cursorUndo/browser/cursorUndo.ts:136` |
| P1-14 | **诊断丢了 relatedInformation / tags / code** | `crates/lsp/src/protocol.rs:272` 只有 range/severity/message/source，但 initialize **对外宣称支持 relatedInformation**（`crates/lsp/src/lib.rs:1605`）——对服务器说了假话 | `vs/workbench/contrib/markers/browser/markersView.ts` |
| P1-15 | **semantic token 的 modifiers 全丢** | `crates/platform/src/services/semantic_tokens.rs:67` `chunks_exact(5)` 只取前 5 个字段里的前 4 个，忽略 modifiers 位掩码 → `deprecated`/`readonly`/`static` 不生效 | `vs/editor/common/services/semanticTokensStyling.ts` |
| P1-16 | **代码操作没有分组、没有 disabled 原因、没有 resolve** | `crates/lsp/src/protocol.rs:186` 无 `disabled` 字段；`crates/platform/src/editor/code_action.rs:150` 把 kind 当普通文本画；请求无 `context.only`（`crates/lsp/src/lib.rs:832`） | `vs/editor/contrib/codeAction/browser/codeActionModel.ts` |

## P2：工作台与生态

| # | 差距 | 我们的现状（证据） | VS Code 参考 |
|---|---|---|---|
| P2-1 | **改键不落盘** | `lib.rs:5661` 只调 `commands.rebind(...)`（内存）；`crates/platform/src/config/keybindings.rs` 全文只有 `parse/read/load/apply`，**没有写盘函数** | `vs/workbench/contrib/preferences/browser/keybindingsEditor.ts:264` |
| P2-2 | **context key 只有 6 个** | `lib.rs:14345-14368` 只设 `hasFile/editorTextFocus/editorReadonly/editorHasSelection/hasWorkspace/resourceLangId`；`when` 表达式解析器（`crates/platform/src/config/when.rs`）其实早写好了，等于半空转 | `vs/editor/common/editorContextKeys.ts`（61 处） |
| P2-3 | **命令面板与快速打开是子串匹配，没有 fuzzy、没有最近使用** | `crates/platform/src/ui/command_palette.rs:211` 与 `crates/platform/src/ui/quick_open.rs:135` 都用 `contains`；命令顺序是 id 字典序 | `vs/base/common/fuzzyScorer.ts` |
| P2-4 | **快速打开没有 `>`/`:` 前缀** | `Ctrl+P` 与命令面板是两个独立面板（`lib.rs:15272` vs `14430`），没有「`>` 切命令」「`:` 跳行」 | `vs/workbench/browser/parts/editor/editorQuickAccess.ts:16` |
| P2-5 | **文件树无多选、无拖拽移动、无筛选框、无 Git 角标、展开态不持久化** | `lib.rs:6150` 选中态是 `Option<PathBuf>` 单选；`crates/workspace/src/tree.rs:60` `TreeNode` 无 git 字段；`crates/platform/src/workbench/session.rs:95` 会话里没有展开态 | `vs/workbench/contrib/files/common/explorerModel.ts` |
| P2-6 | **删除没有撤销** | 与 P0-2 同源：删了就删了 | `vs/workbench/contrib/files/browser/fileActions.ts` |
| P2-7 | **工作区设置只有字号生效** | `crates/platform/src/config/workspace_settings.rs` 只认 7 个键，`editor.tabSize` 归入 unknown | `vs/workbench/services/configuration/common/configurationModels.ts` |
| P2-8 | **设置没有 Folder 作用域，没有 settings.json 原文入口** | `crates/platform/src/ui/settings.rs:83` `Scope` 只有 `User/Workspace`；全仓 `.vscode` 只命中 `crates/platform/src/services/launch.rs:40` | `vs/workbench/contrib/preferences/browser/preferences.contribution.ts` |
| P2-9 | **Git 只有文件级 stage/unstart，没有 hunk 级、没有三方 diff、没有 amend/merge/rebase/stash** | `crates/platform/src/services/git.rs:466-510` 整文件 stage/unstage；`git.rs:280` 的 diff 只两方 | `vs/workbench/contrib/scm/common/scmService.ts` |
| P2-10 | **提交信息框是空的** | `lib.rs:12449` 只弹一个空输入框，无生成、无历史复用 | `vs/workbench/contrib/scm/browser/scmViewPane.ts` |
| P2-11 | **任务系统只有一个「构建」按钮** | `crates/platform/src/services/task.rs:284` 硬编码 cargo/npm/go 三分支；`tasks.json`/`problemMatcher`/`dependsOn` 全仓零命中 | `vs/workbench/contrib/tasks/browser/taskService.ts` |
| P2-12 | **终端单实例、无 profile、无 shell integration** | `lib.rs:679` `terminal_task: Option<Terminal>` 单值；`crates/platform/src/services/task.rs:268` 硬编码 `cmd.exe`/`sh` | `vs/platform/terminal/common/terminalProfiles.ts` |
| P2-13 | **DAP 缺异常断点、日志点、restart、source** | `crates/dap/src/lib.rs:617-843` 的请求方法里没有 `setExceptionBreakpoints`/`setFunctionBreakpoints`/`setDataBreakpoints`/`restart`；无 watch 面板 | `vs/workbench/contrib/debug/browser/debugAdapterManager.ts` |
| P2-14 | **扩展贡献点窄** | `crates/extensions/src/compat.rs:371` 只有 commands/views/menus/themes/languages/snippets/grammars；没有 keybindings/configuration/debuggers/taskDefinitions | `vs/workbench/api/common/extHostLanguageFeatures.ts` |
| P2-15 | **无 Toast / 通知中心** | 所有反馈都走状态栏单行 `self.status`（`lib.rs:2002` `refuse`）；`toast`/`notification` 在 `crates/platform/src` 零命中 | `vs/workbench/browser/parts/notifications/notificationsToasts.ts` |
| P2-16 | **面包屑只有路径，没有符号层级** | `crates/platform/src/editor/breadcrumbs.rs:1` 的 `Crumb` 只有 label/path/file | `vs/workbench/browser/parts/editor/breadcrumbsModel.ts` |
| P2-17 | **没有可访问性层** | `crates/platform/src` 搜 `accessibility`/`aria-label` 零命中；渲染是自绘 `FrameScene`，无语义树 | `vs/platform/accessibility/browser/accessibleView.ts` |
| P2-18 | **四个语言能力缺席** | `textDocument/documentLink`、`textDocument/foldingRange`、`textDocument/selectionRange`、`textDocument/documentColor` 全部零命中（折叠目前只靠 Tree-sitter） | `vs/editor/contrib/links/browser/getLinks.ts` |
| P2-19 | **没有 `files.eol`、没有 insertFinalNewline/trimFinalNewlines** | `crates/workspace/src/lib.rs:99` `LineEnding{Lf,Crlf}`；`files.eol` 零命中；混合行尾不提示（`workspace/src/lib.rs:441` 明确断言不重写） | `vs/workbench/contrib/files/browser/files.contribution.ts:238` |
| P2-20 | **没有真正的目录级文件监听** | `crates/workspace/src/watch.rs:18` 注释明说「不监视目录，也不找新文件」；只轮询已打开文件的 len+mtime | `vs/platform/files/node/watcher.ts` |
| P2-21 | **热退出没有窗口会话隔离** | `crates/platform/src/config/hot_exit.rs:128` 备份按文件平铺在一个目录，`read_all` 读回**全部**备份 → 任何窗口启动都会恢复所有窗口的未保存内容 | `vs/workbench/services/workingCopy/common/workingCopyBackupService.ts` |
| P2-22 | **格式化的时机不对** | `lib.rs:3127` 先写盘、**之后**再格式化并二次写盘（`lib.rs:3140`）；而二次写盘保存的是「当前活动标签」`lib.rs:7299`，期间切标签页就会存错文件 | `vs/workbench/contrib/codeEditor/browser/saveParticipants.ts`（格式化在写入前） |
| P2-23 | **没有 save participant / 扩展保存钩子** | `willSave`/`didSave`/`saveParticipant` 全仓零命中 | `vs/workbench/contrib/codeEditor/browser/saveParticipants.ts` |

---

## 重排后的优先级（建议顺序）

**第 0 批（半天内，止损）**
P0-1 关窗确认 · P0-3 Ctrl+Shift+Z · P0-4 行尾空格开关 · P1-1 Tab 缩进 · P1-2 切换注释。

这五条的共同点：**改动都小，但每天踩**。P0-1 与 P0-3 是会丢东西的，
P1-1 与 P1-2 是写代码时最高频的两个键。

**第 1 批（补齐打字手感）**
P1-4/P1-5/P1-6 补全自动触发 + context + 排序/commit character（一条链，一起做）·
P1-7 Ctrl+F 接上面板已有的正则/全字（能力已存在，只是没接）· P1-3 行操作 ·
P1-8 智能选区 · P1-9 缩进单位设置化。

**第 2 批（工作台「可配置」名实一致）**
P2-1 改键落盘 · P2-2 context key 补齐 · P2-7/P2-8 设置作用域 ·
P2-5 文件树多选与角标 · P2-3 fuzzy 搜索（一次改动同时喂饱命令面板与快速打开）。

**第 3 批（生态与工程化）**
P2-9 Git hunk 级 · P2-11 任务系统 · P2-12 终端 profile ·
P2-13 DAP 异常断点 · P2-14 扩展贡献点 · P0-5/P0-6 Save As 与冲突比较。

---

## 已实现、不要再重复排查的（对照时容易误报）

- **context key 表达式解析器**：`crates/platform/src/config/when.rs` 已经完整实现
  `editorTextFocus && !editorReadonly` 这类表达式与 `resourceLangId == rust` 比较，
  `keybindings.json` 也能解析并加载（`config/keybindings.rs`）——缺的只是**键太少**和**改键不落盘**。
- **命令注册表与命令面板显示键位**：`crates/platform/src/workbench/commands.rs` 有完整命令表，
  面板会显示键位（`ui/command_palette.rs:393`）。
- **多光标**：Alt+Click 加光标（`lib.rs:7852`）、Ctrl+D 选下一处（`lib.rs:2899`）、
  键盘列选择（`crates/platform/src/editor/multicursor.rs`）、多光标一致插入与重合选区合并
  （`crates/editor-core/src/lib.rs:866`）都在。
- **撤销的「按资源分组」语义**：VS Code 的 `undoRedoService` 是单一栈按资源分组，
  我们用「每文档一条栈 + 跨文件组栈」达到了等价行为（`crates/platform/src/services/workspace_undo.rs`）。
  真正缺的是 cursorUndo 与命令化。
- **折叠**：能折的地方由语法树说了算，折叠状态记锚点，跟着文字走；
  `editor.foldAll`/`editor.unfoldAll`/`editor.toggleFold` 命令也在（`commands.rs:545-547`）。
  缺的是 LSP foldingRange 与按缩进折叠。
- **括号**：光标旁的配对括号有底色，字符串与注释里的括号不算。
- **软换行**：`crates/ui/src/layout.rs` 的 `wrap()` 会按宽度折行，
  只是没有 `editor.wordWrap` 这个开关（永远折）。
- **缩进参考线**：按 4 空格一步画（`crates/platform/src/editor/editor_view.rs:758`）。
- **查找**：侧边栏搜索面板有正则/大小写/全字（`crates/platform/src/ui/search.rs:216-217`）
  与增量索引缓存（`ui/search.rs:693`）；文件内查找条（`editor/find.rs`）才缺。
- **Git 内联变更标记**：行号旁的绿/黄/红色带已经有了（`crates/platform/src/services/git.rs:328`），
  只是操作面停在文件级。
- **热退出**：每 5 秒备份一次、启动时恢复，都有了；缺的是窗口会话隔离与更短的周期。
- **hover**：走通用请求通道实现了（`lib.rs:9035`），只是没有独立协议类型与能力声明。
