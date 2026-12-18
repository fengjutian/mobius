# 与 VS Code 的交互细节对齐审计

> 状态只在 [一致性台账](parity/ledger.md) 里维护；这份文档保留审计证据、补法和取舍。

## 结论先行

**判断：差距不在能力层，在交互层；而且不是「细节打磨」，是若干处会做错事的实现问题。**

- 本次审了 **7 个面**（命令面板、快速打开、查找替换、设置、Git 面板、编辑器内交互、
  浮层与焦点），逐条对照 vendored 的 VS Code 源码，共 **158 条**差异条目，
  每条两侧都有 `file:line`。
- 其中 **6 条是正确性问题**，不是体验问题：
  对比视图开着时打字会写进背后的文档；命令面板回车会静默执行一条屏幕上没有高亮的命令；
  查找框里 Ctrl+V 会把内容粘进正文；查找栏的「替换当前」有实现无入口；
  Git 的 `MM` 文件只显示已暂存那一半；冲突文件被算成已暂存且保存后侧边栏不刷新。
  **这 6 条已于 2026-12-15 全部修复并补了单元测试**，逐条怎么修的见[第三节](#p0--正确性会做错事先修)。
- **能力层已经追平甚至更好**：LSP、DAP、ACP、扩展宿主、任务、终端都在；
  提交说明历史按仓库持久化比 VS Code 还强。差的是「同一个动作之后屏幕长什么样、
  谁排在最上面、焦点落在哪、输入框里显示什么文字」。
- **根因是结构性的**：`crates/ui-kit` 51 个模块（约 416 KB）与整个应用层只有
  **46 处**引用；`crates/platform/src/ui/` 另有 18 个手写文件（约 790 KB）。
  两套并行，同一类交互在不同面板各写一遍，行为必然分叉。
- **最划算的一条**：命令面板、快速打开、查找这三面共用同一条
  「输入 → 浮层 → 焦点」链路，差距整整齐齐落在这条链路上。先修这条链路，
  一次能消掉三四个面上的差异。
- **提示通道已接通（2026-12-16）**：P3 里排第一的那条（"优先接 `tooltip` / `hover_overlay`"）
  已经做完——指针命中 → 延迟 → 气泡 → 收掉，端到端跑通，第一个使用者是活动栏。
  详见[第五节](#五提示通道tooltip已接通--2026-12-16)。
- 优先级与补法见[第三节](#三优先级重排)。

## 这份审计要回答什么

[实现差距清单](VSCODE_PARITY_GAPS.md) 的 28 批全部标为「✅ 已补」，但用起来仍然不像
VS Code。本审计换判据，补上清单没有回答的那一问：

> 同一个用户动作，在 VS Code 与本编辑器里，是不是**同一串可见结果**。

清单问的是「有没有这条代码路径」；本审计问的是「做出来是不是同一回事」。
两者不是一回事，这正是「功能看着都有，细节差很多」的来源。

- 参照物：仓库内 vendored 的 VS Code 源码 `vscode-main/`（MIT 许可，只读）。
- 时间：2026-12-15，对应仓库 HEAD `b8f1960`。
- 取证规则：每条结论两侧都要有 `file:line`，无法取证的一律不写。

## 取证规则

1. **VS Code 一侧只认 vendored 源码**，不凭记忆写行为。
2. **本编辑器一侧只认盘上代码**，不拿 `git log` 里的 commit 当作当前状态——
   本仓库有并发自动提交机制，commit 不等于现状。
3. **大文件必须用单文件绝对路径重查**。本机 ripgrep 的目录级检索会静默跳过超过
   约 1 MB 的文件，且目录级 grep 的命中会骗人。凡是要断言「某个行为我们没有」，
   必须对最大的几个文件用单文件路径再跑一遍同样的 pattern。目录级零命中不等于不存在。
4. **区分四种差异性质**，混为一谈会得出「补了就行」的错觉：
   - `缺失`：我们没有这个行为
   - `多余`：我们多做了 VS Code 没有的
   - `不同`：两边都有，结果不一样
   - `相同`：查过了，行为一致——这类必须列，用来界定已对齐的边界
5. **不写无法证实的东西**。没有测量就不写速度差距；没有代码就不写「可能更慢」。

---

## 一、结构性发现：组件层写好了，运行路径只用上一半

`crates/ui-kit`（crate 名 `mobius-ui`，52 个文件约 416 KB）提供了整套控件状态模型。
`crates/ui`（crate 名 `mobius-editor-ui`）把全部 51 个模块再导出给 `crates/platform`
（`crates/ui/src/lib.rs:15`）。

逐模块核对 `crates/platform`、`crates/workbench`、`crates/agent-ui` 的**真实引用**
（严格按 `mobius_ui::<模块>` 路径前缀计数——宽松匹配会把自己写的同名方法算进来）：

**真实接入 12 个，全部 46 处引用**：

| 模块 | 引用数 | 模块 | 引用数 |
|---|---|---|---|
| `overlay` | 12 | `split_pane` | 3 |
| `list` | 7 | `single_line` | 2 |
| `command` | 7 | `picker` | 2 |
| `popup_menu` | 4 | `tree` | 2 |
| `command_palette` | 4 | `variable_list` | 1 |
| | | `anchored_popup` | 1 |
| | | `scroll_view` | 1 |

**初版扫描曾报零引用 39 个（历史快照；现以 P3 的严格导入解析口径为准）**：
`accessibility` `action` `animation` `badge` `breadcrumb` `button` `clipboard`
`context_menu` `dialog` `dock` `drag_drop` `focus` `form` `form_controls` `grid`
`hover_overlay` `interaction` `keybinding_editor` `list_state` `measure`
`menu_state` `multi_split` `notification` `progress` `quick_pick`
`quick_pick_state` `select` `tab_state` `table` `table_state` `tabs` `text_field`
`text_input` `theme` `toast_stack` `toolbar` `tooltip` `tree_state` `virtual_tree`

注意 `focus`、`theme`、`tabs`、`select` 也在这张零引用表里——它们在应用层都有同名
的**自己的**实现（`app/tabs.rs`、`crate::theme`），与 ui-kit 的同名模块无关。

一个 416 KB、51 个模块的组件库，与整个应用层之间**总共只有 46 处引用**。
组件层基本是一套与运行路径平行的、几乎没被使用的平行实现。

对这批模块逐个做**二次核实**（按行为关键词而不是类型名——类型名对不上
不代表功能缺失），结论分成两类。**这一点修正了「各处自己另写一套」的笼统说法：
实际是两类并存。**

### A 类：平台压根没有这个概念——组件层是「未来件」

| ui-kit 模块 | platform 运行路径命中 | 说明 |
|---|---|---|
| `tooltip` / `hover_overlay` | **0** | 全仓库 `tooltip` 仅 2 处命中，都在 `app/tests.rs` 的 `tooltip: None` 默认值里。运行时没有任何提示气泡 |
| `animation` | **0** | 没有动画/缓动 |
| `dock` `grid` `virtual_tree` `multi_split` | **0** | 这些布局概念在平台侧不存在 |
| `tab_state` `tree_state` `list_state` `table_state` `quick_pick_state` | 初版为 **0**；`quick_pick_state`、`list_state` 已于 2026-12-16 接入 | 其余状态仍由平台用别的方式管理 |
| `toolbar` | 5 处，全是 `accessibility.rs` 里的角色枚举与一条注释 | 没有工具栏控件 |
| `progress` | 3 处 | 无进度条控件 |

**`tooltip` 整条线缺失最值得注意**：VS Code 里 tooltip 是高频反馈通道（悬停看
文档、悬停看 Git 角标说明、悬停看截断内容），我们这一层是空的。

### B 类：平台自己另写了一套——绕开了组件层

| 能力 | 平台自己的实现 | ui-kit 里被绕开的模块 |
|---|---|---|
| 右键菜单 | `app/window_events.rs` 的 `press_editor_context_menu` / `press_tab_context_menu` / `sync_context_menu_overlays`；菜单栏已接 ui-kit 动态构建 | `context_menu` 已接菜单栏，右键菜单仍待迁移 |
| 拖放 | 38 处命中，分布在 `app/explorer/mod.rs`、`services/terminal/`、`ui/workbench_chrome.rs` | `drag_drop` |
| 消息通知 | `ui/toast.rs` 自有 `Toast` / `Toasts` / `ToastBox` | `notification` / `toast_stack` |
| 无障碍 | `crates/platform/src/accessibility.rs`（62 处命中） | `accessibility` |
| 剪贴板 | `services/clipboard.rs`（104 处命中） | `clipboard` |
| Git 角标 | `ui/workbench_chrome.rs` 41 处自绘 | `badge` |
| 菜单 | `ui/menu_ui.rs`（71 KB）保留业务动作与绘制适配 | `menu_state` 已接四类菜单，`context_menu` 已接菜单栏 |
| 面包屑 | `editor/breadcrumbs.rs` | `breadcrumb` |

**B 类是「细节差距」的直接产地**：同一类交互在不同面板里各画各的，
所以一个面板有某个反馈、另一个没有；一个面板的 Esc 返回上一层、另一个直接关窗。
每处单看都合理，加总起来手感就散了。

---

## 二、各面的行为差异

### 2.1 命令面板（Ctrl+Shift+P）

**差距不在「有没有」，在排序与反馈链路。** VS Code 是「命中集合 → MRU 排序 → 分组
分隔线 → 命中高亮」的完整链路；我们只有前半段的模糊打分，而且把匹配质量放在了
MRU 之上——所以体感最强的差异是「常用的那条命令被一条更字面匹配、但从没用过的
命令挤下去」。

| # | 动作/场景 | VS Code 的行为 | 我们的行为 | 性质 | 频次 | 补法建议 |
|---|---|---|---|---|---|---|
| 5 | **列表超过 10 行后的键盘导航** | 列表高度是窗口高 40%，可滚动；上下键移动时 `tree.reveal()` 把选中项滚进视野。`vscode-main/src/vs/platform/quickinput/browser/quickInputController.ts:1053`、`quickInputList.ts:1271-1284` | 最多只画 10 行（`MAX_VISIBLE_ROWS = 10`，`crates/ui-kit/src/picker.rs:4,21-22`、`crates/platform/src/ui/command_ui.rs:580`），但光标在**全部**结果里循环（`crates/ui-kit/src/command_palette.rs:166-180`）——第 11 行往下高亮消失，**回车会执行一条看不见的命令** | 不同 | 几十次 | 给列表加滚动视口并让光标带动滚动。**本面唯一带「静默错误执行」性质的缺陷，最该先修** |
| 3 | **打完字之后列表怎么排** | 标签/别名命中的命令**按 MRU 排序**，匹配质量不参与排序；未命中的靠 tf-idf 落到末尾的「similar commands」组。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:147-175,203-204` | 先按 `fuzzy_score` 降序排，MRU 只在同分时当次级键——命中最像的那条永远压过常用的那条。`crates/ui-kit/src/command_palette.rs:153-162,267-283` | 不同 | 几十次（每次打字） | 改成「命中集合内 MRU 优先、label 兜底」，匹配分只用于剪枝 |
| 6 | **匹配字符高亮** | 命中区间写进 `commandPick.highlights`，渲染时作为 `matches` 传给 `setLabel`。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:94-108`、`quickInputList.ts:513-514,524` | `draw_rows` 用单一 `TextStyle` 画标题，无分段着色。`crates/platform/src/ui/command_ui.rs:619-634` | 缺失 | 几十次（每次输入） | 把命中区间从匹配层回传，渲染时按区间着色 |
| 11 | **打错字 / 无结果** | 无结果时插入一条 `No matching commands`。`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:85-88`、`vscode-main/src/vs/platform/quickinput/browser/pickerQuickAccess.ts:190-202` | `matches` 为空只剩输入框，**列表区空白**，无任何提示。`crates/ui-kit/src/command_palette.rs:140-142`、`crates/platform/src/ui/command_ui.rs:518-522` | 缺失 | 每天几次 | 空结果插一条「没有匹配的命令」 |
| 7 | **空查询/有查询时的分组** | 四种分隔线：`recently used` / `similar commands` / `commonly used` / `other commands`。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:218,223,229,236` | `PaletteRow` 只有 `command` + `enabled` 两个字段，绘制时没有分隔行。`crates/platform/src/ui/command_ui.rs:186-191,580-657` | 缺失 | 几十次 | 加一条「分隔线」行类型 |
| 9 | **「用过」的定义** | 只有在面板里被**回车选中**才写历史（`accept` 里 `commandsHistory.push`，全仓唯一 push 点）。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:297-300` | 任何方式跑命令都写：`run_the_command_with_source` 无条件 `remember_the_command(id)`。`crates/platform/src/app/commands.rs:302-315`、`crates/platform/src/app/session/mod.rs:325-328` | 不同 | 几十次 | 只在面板里 accept 时记 MRU |
| 10 | **MRU 容量与落盘** | 默认 50 条，可配 `workbench.commandPalette.history`；只在关机时落盘。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:403,429-436,516-525` | 固定 20 条（`crates/platform/src/workbench/recent.rs:28,51`），且每跑一条命令整份写一次 `recent.json`（`crates/platform/src/app/session/mod.rs:327`） | 不同 | 几十次 | 容量提到 50 并可配；写盘合并到会话保存 |
| 4 | **过滤规则（多词/空格/大小写）** | `WORD_FILTER = or(matchesBaseContiguousSubString, matchesWords)`：整串必须**连续命中**，或按**词首**命中。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:56`、`vscode-main/src/vs/base/common/filters.ts:89-97,350-377` | `fuzzy_score` 逐字符**子序列**匹配，空格也要在 label 里找到并占分。`crates/ui-kit/src/command_palette.rs:267-283` | 不同 | 几十次 | 换成「连续子串 OR 词首」两段判定 |
| 14 | **键盘：翻页 / 首尾 / 跨分组** | PageDown/PageUp 翻页，Ctrl+Home/Ctrl+End 到首尾，Alt+↓/↑ 跨分隔线。`vscode-main/src/vs/platform/quickinput/browser/quickInputActions.ts:103-125,178-194` | 只处理 Esc / Enter / ↑ / ↓，其余键全落进输入框；PageUp/PageDown 无反应。`crates/platform/src/ui/command_ui.rs:386-415` | 缺失 | 偶尔一次 | 接 PageUp/PageDown/Ctrl+Home/Ctrl+End |
| 15 | **Esc 之后焦点回到哪** | 关闭时把焦点还给打开前的那个元素。`vscode-main/src/vs/platform/quickinput/browser/quickInputController.ts:939-949` | 开面板时清掉终端/控制台的键盘焦点，关闭时只关覆盖层，**不还原**。`crates/platform/src/app/panels.rs:897`、`crates/platform/src/app/debug/mod.rs:207-210`、`crates/platform/src/app/search/mod.rs:282-288` | 不同 | 偶尔一次（终端用户） | 记住打开前的焦点并在关闭时还原 |
| 1 | **打开面板后输入框的样子** | 输入框里有 `>` 前缀，光标落在 `>` 之后；占位文案 "Type the name of a command to run."。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:51`、`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:289` | 左侧是静态标签「命令」，输入框本身为空，空时显示占位「（还没有写）」；没有 `>`。`crates/platform/src/ui/command_ui.rs:292,498-519` | 不同 | 几十次 | 输入框内加 `>` 前缀、光标置其后 |
| 8 | **前置条件不满足的命令** | 只取 `getEnabledMenuItems(MenuId.CommandPalette, ...)`，按 `command.precondition` 过滤，不满足的**根本不出现**。`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:231`、`vscode-main/src/vs/platform/actions/common/menuService.ts:405-408` | 全部命令都列出，不可用的画成暗色。`crates/platform/src/ui/command_ui.rs:252,589-595` | 不同 | 偶尔一次 | 改用「不可用即不列出」 |
| 17 | **分类怎么呈现** | 分类是 label 的一部分，拼成一行同色文字 `Category: Title`。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:237-240,258`、`quickInputList.ts:524` | 分类单独画成 12px 暗色、标题 14px 正常色，两段并排。`crates/platform/src/ui/command_ui.rs:596-634` | 不同 | 几十次 | 合成一行「分类: 标题」，同字号同色 |
| 12 | **每行右侧的齿轮按钮** | 每条命令挂一个齿轮，点开是「Configure Keybinding」。`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:133-140` | 行内只有标题、分类、快捷键文本，无行内按钮。`crates/platform/src/ui/command_ui.rs:599-656` | 缺失 | 偶尔一次 | 行尾加齿轮，点了跳快捷键设置 |
| 13 | **清理历史 / 移出最近使用** | 有 `Clear Command History` 命令；每条最近使用的命令行尾有「Remove from Recently Used」× 按钮。`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:293-326`、`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:281-287,319-325` | 两者都没有。`crates/platform/src/workbench/commands.rs:594-613`、`crates/platform/src/ui/command_ui.rs:186-191` | 缺失 | 极少 | 加一条清历史命令 + 行内 × 按钮 |
| 19 | **同名命令** | 同名时把 `commandId` 作为 description 显示在行尾。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:134-144` | `PaletteRow` 没有 description 字段，同名命令在列表里看不出区别。`crates/platform/src/ui/command_ui.rs:186-191` | 缺失 | 极少 | 行尾加 detail 字段放 commandId |
| 18 | **相似命令兜底（tf-idf）** | filter 长度 ≥3 时对未命中的命令跑 tf-idf，阈值 0.5、最多 5 条，落在「similar commands」组。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:53-54,119-131,364-365` | 关键词只有命令 id 一项，没有 tf-idf，没有相似组。`crates/platform/src/ui/command_ui.rs:279-285` | 缺失 | 偶尔一次 | 先不做；等 #3 的匹配改造一起考虑 |
| 16 | **打开/关闭面板时的状态栏** | 打开只是 show 一个 picker，不写状态栏。`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:288-290` | 打开写「写几个字找命令，上下键挑，回车就跑，Esc 取消」，Esc 写「关掉了命令面板」。`crates/platform/src/app/panels.rs:907-911`、`crates/platform/src/app/search/mod.rs:286`、`crates/platform/src/app/chrome.rs:284` | **多余** | 几十次 | 去掉这两条状态栏文案 |
| 2 | 空查询时最近用过的命令排在哪 | 用过 `commandsHistory.peek` 的命令排在最前，其余按 label 排序。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:162-175,204` | 空查询所有命令 score=0，排序键为 score → recent 位置 → source_order，最近用过的同样排最前。`crates/ui-kit/src/command_palette.rs:132-134,153-162` | 相同 | — | 已对齐 |
| 20 | 行尾显示快捷键 | 行尾显示 keybinding。`vscode-main/src/vs/platform/quickinput/browser/commandsQuickAccess.ts:274-277,295`、`quickInputList.ts:526-527` | 行尾右对齐显示 keybinding 文本。`crates/platform/src/ui/command_ui.rs:635-656` | 相同 | — | 已对齐 |
| 21 | ↑/↓ 到头之后 | `shouldLoop = true`，到底回到头。`vscode-main/src/vs/platform/quickinput/browser/quickInputList.ts:929-935,1271-1288` | `move_cursor` 取模循环，同样绕回。`crates/ui-kit/src/command_palette.rs:166-180` | 相同 | — | 已对齐 |

**本面优先级前三**：#5 列表滚动与光标跟随（唯一会执行看不见的命令）、
#3 排序改为 MRU 优先（最高频的体感差异）、
#6 匹配高亮 + #11 空结果提示（成本低、每次输入都兑现）。
#9 与 #10 是同一处改动的两面，一起做收益最高。

> **对差距清单的修正**：`docs/VSCODE_PARITY_GAPS.md` 说「这份清单里没有剩下的事了」，
> 就命令面板这一个面而言这句话不成立——#5/#6/#7/#11/#12/#13/#14 属于
> 「有实现但行为不等价」或「完全没做」，而清单的判据是功能存在性，
> 静态检索本来就查不出这类差异。


---

### 2.2 设置界面（Settings）

**差距不在「有没有功能」，而在每个动作的中间步骤数量。** VS Code 是三段式
（搜索过滤 → 定位到行 → 行内操作），我们是两段式（搜索 → 直接改值）。代价是
过滤前缀、结果计数、齿轮菜单、重置入口四样全无，而数值/文本控件退化成
「只能靠方向键和 Enter」。

| # | 动作/场景 | VS Code 的行为 | 我们的行为 | 性质 | 频次 | 补法建议 |
|---|---|---|---|---|---|---|
| 16 | **改数字（字号、缩进宽度、语法高亮上限）** | `InputBox` 且 `type: 'number'`，整数 step=1，可直接键入并校验。`vscode-main/src/vs/workbench/contrib/preferences/browser/settingsTree.ts:2010,2045,2048-2052` | `draw_number` 画的是**只读文本框**，值还被 `round() as i64` 截断（`crates/platform/src/ui/settings_ui.rs:2158-2186`）；唯一改法是 ←/→ 调 step（`crates/platform/src/app/settings/mod.rs:915-924`），点击无反应（`:1525-1531` → `open_choices` 对 Number 返回 false，`settings_ui.rs:1348-1350`），Enter 也无反应（`begin_editing` 只允许 Text/Secret，`:1460-1483`） | 不同 | 0.3–1 次/天 | 给 Number 加可键入的编辑态（点一下进编辑，Enter 提交，保留 ←/→ 步进） |
| 12 | **切换作用域后列表里的值** | 切 target 会重建整个模型，每行按新 target 重算 `isConfigured` 与显示值；未配置项显示继承来的值，并标注「Modified elsewhere」与各作用域链接（`vscode-main/src/vs/workbench/contrib/preferences/browser/settingsEditor2.ts:951-956,1474-1479`、`settingsTreeModels.ts:322-323,776`；`settingsEditorSettingIndicators.ts:434-448`） | `reload_the_settings_page` **只覆盖该层文件里显式写了值的项**，没写的一律 `continue`（`crates/platform/src/app/settings/mod.rs:1410-1412`）→ Folder 层里仍显示着 User 层的值。代码注释把它写成有意为之：「文件没说的值就留着，那是编辑器自己的」（`crates/platform/src/app/settings/mod.rs:1362-1365`） | 不同 | 0.3–1 次/天 | 差异不在疏忽而在**可见后果**：VS Code 会显示继承值并标出「在别处改过」。要么按 target 重算整张表，要么补一个继承标记 |
| 1 | 搜 `@modified` | `parseQuery` 把 `@modified` 解析成 tag（`settingsTreeModels.ts:1291-1294`，正则表 `:1260-1264`），筛选菜单第一项就是 "Modified"（`settingsSearchMenu.ts:127-131`） | `belongs()` 只做 `contains`（`settings_ui.rs:1276-1291`），`@modified` 被当普通字符 | 缺失 | 0.1–0.3 次/天 | 在 `belongs()` 前加 `@modified`/`@ext:`/`@tag:` 前缀解析 |
| 3 | 搜枚举值 | 搜索会匹配枚举的字符串值（`preferencesSearch.ts:265-289`）与单值字符串（`:290-307`） | 只匹配 title / id / description（`settings_ui.rs:1288-1290`），枚举选项文案搜不到 | 缺失 | 0.2–0.5 次/天 | 在 `belongs()` 里补对 `Control::Choice.options[].title/value` 的匹配 |
| 5 | 命中计数 / 搜不到时 | 头部有计数徽章「N Settings Found」，零结果时显示 "No Settings Found" + "Clear Filters" 链接（`settingsEditor2.ts:912,2184-2234,1069-1082`） | `visible()` 为空就不画任何东西，无任何提示（`settings_ui.rs:1994-2097`） | 缺失 | 1–3 次/天 | 搜索框右侧加计数徽标，空结果显示「没有匹配的设置」 |
| 6 | 点某一行的齿轮菜单 | 齿轮点开的是上下文菜单：`Reset Setting` + `Copy Setting ID` + `Copy Setting as JSON` + `Copy Setting as URL`（`settingsTree.ts:2245-2263`） | `Page` 结构里没有任何行级菜单字段（`settings_ui.rs:1136-1155`），`Hit` 枚举也没有菜单项（`:1669-1689`）；单文件重查 `gear|reset|CopySetting` 只命中键位页的文档注释（`:2868-2870`） | 缺失 | 0.1 次/天 | 给 `Page` 加 `menu: Option<usize>` 状态，行右侧画齿轮 |
| 7 | 把某项重置回默认值 | 「Reset Setting」把 `value: undefined, manualReset: true` 抛给配置服务（`settingsTree.ts:2246-2258`） | `Setting.default` 只喂给 `is_changed()` 画蓝条（`settings_ui.rs:318,323-325`）；`UserSettings::remove` 存在（`config/user_settings.rs:158-159`）却没有任何 UI 路径调用它 | 缺失 | 0.1–0.2 次/天 | 齿轮菜单第 1 项接 `UserSettings::remove` |
| 17 | 改文本（AI 端点、模型名） | 文本框是真正的 input，点击即可聚焦并直接输入（`settingsTree.ts` 的 `SettingTextRenderer`） | 点击文本框**完全无反应**（`app/settings/mod.rs:1518-1531`）；必须先选中行再按 Enter 才开始写（`settings_ui.rs:1460-1483`） | 不同 | 0.1–0.3 次/天 | 点击 Text 控件时直接 `begin_editing()` |
| 21 | 在搜索框按 Enter | Enter 把焦点**移到第一条结果**，第二次 Enter 才进编辑（`preferences.contribution.ts:699-717`） | Enter 直接对当前选中行**开始编辑**（`app/settings/mod.rs:925-931`）——搜完按 Enter 立刻改起了值 | 不同 | 1–3 次/天 | 引入「搜索框聚焦 / 行聚焦」两态，Enter 先把焦点给行 |
| 19 | 左侧分类树层级 / 计数 / 搜索后折叠 | 三层 TOC + 顶层 "Commonly Used"，每项带**随搜索实时变化的计数**（`settingsLayout.ts:64-124`、`tocTree.ts:82-99,130-140`）；搜索时树切换为结果模型并展开（`settingsEditor2.ts:1951,1966,2069-2075`） | 一层扁平分类（`settings_ui.rs:1193-1202`，绘制 `:1962-1990`），无子分类、无计数、无「常用」分组；搜索时树**不变** | 不同 | 0.5–1 次/天 | 给 `categories()` 带上随搜索刷新的命中计数 |
| 20 | ↑/↓ 在搜索框翻历史搜索 | ↑ = 上一次搜索、↓ = 下一次；搜索框是带历史的 `SuggestEnabledInputWithHistory`（`settingsEditor2.ts:841-877`） | ↑/↓ **永远是移动行选中**（`settings_ui.rs:1312-1320`），无搜索历史 | 缺失 | 0.2–0.5 次/天 | 加搜索历史栈，搜索框聚焦时先翻历史 |
| 8 | 从设置页打开 settings.json | 标题栏右侧有 "Open Settings (JSON)" 按钮（`preferences.contribution.ts:1409-1436`） | 只能在命令面板里打命令（`workbench/commands.rs:749-754`），设置页头部无此按钮（`settings_ui.rs:1859-1948`） | 不同 | 0.1 次/天 | 在 `draw_header` 右侧加「打开 settings.json」图标按钮 |
| 13 | 作用域标签上的计数 | 每个作用域 tab 显示该项设置数，如 "User (12)"（`preferencesWidgets.ts:308-326`） | 三个作用域只是纯文字标签（`settings_ui.rs:1908-1948`），无计数 | 缺失 | 0.3 次/天 | 给三个标签各算一个「该层已配置数」 |
| 14 | 某项在别的作用域也改过 | 行内出现 "Modified in" / "Also modified in" 链接（`settingsEditorSettingIndicators.ts:403-411,434-448`） | 无跨作用域标记；非用户层只是把 ACP 端点类设置**藏起来**（`settings_ui.rs:1277-1279`） | 缺失 | 0.1 次/天 | 行内加「也在工作区改过」的链接，点击切 scope |
| 18 | 改枚举（颜色主题、自动保存） | `SelectBox` 下拉，每个选项带自己的说明文字（`settingsTree.ts:1900-1916,1961-1966`） | 自绘浮层只画选项标题（`settings_ui.rs:1812-1856`），无选项说明 | 不同 | 0.2 次/天 | 给 `Choice` 加 `description` 字段并在浮层里显示 |
| 2 | 用「筛选」按钮切换过滤条件 | 搜索框右侧有筛选下拉，共 12 项（Modified / Extension ID / Feature / Tag / Language / Setting ID / …）（`settingsSearchMenu.ts:124-216`） | `draw_header` 只画搜索框和三个作用域文字（`settings_ui.rs:1859-1948`） | 缺失 | 0.1 次/天 | 加筛选下拉按钮，复刻 `settingsSearchMenu.ts:124-216` |
| 4 | 搜紧凑写法 `editorformatonp` | 按字母数字归一化做连续子串匹配，再退化为分词匹配（`preferencesSearch.ts:199-206,209-229`） | 纯 `String::contains`（`settings_ui.rs:1288-1290`），紧凑写法命中不了 | 不同 | 0.1–0.3 次/天 | 搜索前把 needle 与 id 去掉 `.`/`_`/大小写后做一次包含判断 |
| 24 | 切换界面语言后设置文案 | 每条文案都走 `nls.localize`（`preferencesWidgets.ts:254-257`） | `localize_catalog` 只翻译 **12 个**设置 id（`settings_ui.rs:328-343`），其余 20 项标题/描述是写死的中文；分类标题只覆盖 10 个（`:362-377`） | 不同 | 1 次/天 | 把内置设置的标题/描述搬进 i18n 资源文件 |
| 11 | 设置 ID 显示在哪 | 只在 title 的 tooltip 里（`settingsTree.ts:1028-1033`），行内不占一行 | 行内第三行用 11px 灰字常驻显示 ID（`settings_ui.rs:2065-2075`） | **多余** | 1 次/天 | 去掉行内 ID 行，改成 title hover 提示 |
| 26 | 行的密度 | 两栏：左标题+描述、右控件，ID 在 tooltip（`settingsTree.ts:941-947`） | 每行固定 68px，行内三行文字（`settings_ui.rs:1587,2042-2075`） | 不同 | 1 次/天 | 去掉行内 ID 行、行高压到两行文字的量级 |
| 25 | 机密（secrets）类设置 | VS Code 设置界面里**没有** secrets 这一类（`preferences/` 全目录检索零命中），机密走 `SecretStorage` 扩展 API | 有独立的「机密」分类，值用圆点遮罩，文件是 `secrets.json`（`settings_ui.rs:100,992-1030,2294-2370`；`crates/workspace/src/secrets.rs:40`） | **多余** | 0.1–0.3 次/天 | 保留（这是比 VS Code 多的能力）；补一个「在 secrets.json 里打开」入口 |
| 9 | 看「已修改」标记 | 行左侧 2px 实线竖条，只在 `.is-configured` 时显示（`settingsEditor2.css:413-428`、`settingsTree.ts:942-945`） | 行左侧 2px 蓝色竖条（`settings_ui.rs:2030-2041`），但无 hover 说明 | 相同 | 1 次/天 | 保持；可补一句 hover 文案 |
| 10 | 改动后还能不能看出原值 | 不内联显示默认值，只用蓝条表示「已改」（`settingsTree.ts:1028-1033`） | 同样不内联显示默认值（`settings_ui.rs:2030-2041`） | 相同 | 1 次/天 | 已对齐，两边都不显示默认值 |
| 15 | 改布尔值 | `Toggle` 渲染成复选框，改描述文字也能点（`settingsTree.ts:2086,2139-2145`） | 16×16 方框 + 勾图标，点击即翻转（`settings_ui.rs:2142-2154`），空格也翻转（`app/settings/mod.rs:932-936`） | 相同 | 0.5–1 次/天 | 保持 |
| 22 | 按 Esc | 搜索框内 Esc = 清空搜索结果（`preferences.contribution.ts:622-642`）；编辑中 Esc = 取消（`settingsWidgets.ts:667-674`） | Esc = 清空搜索框（`app/settings/mod.rs:911`）；编辑中取消（`:872`）；下拉打开时关下拉（`:897`） | 相同 | 1 次/天 | 保持 |
| 23 | 改完之后什么时候落盘 | 改值即抛 `onDidChangeSetting`，当场写目标文件（`settingsTree.ts:1050`） | `put_the_setting` → `write_the_setting` → `UserSettings::set` → `write()` 当场写盘（`app/settings/mod.rs:1126,1290`；`config/user_settings.rs:152-155`） | 相同 | 1 次/天 | 保持 |

**本面优先级前三**：#16 数字控件不可键入（一次改动要按十次方向键，点击无反应——
不只是细节不同，是动作成本高一个量级）、#12 切换作用域后残留上一层的值
（用户会在错误的前提下改项目级设置，属于**行为正确性**问题）、
#1/#3/#5 搜索只有关键字子串（没有「常用设置」分组，用户每次进设置页都必然要搜，
这三样缺失是叠加放大的）。

> **已经对齐、不要重做**：布尔控件、修改标记、立即落盘、Esc 清搜索这四项两边行为序列一致。

### 2.3 快速打开（Ctrl+P）

**差距集中在三块**：架构层（VS Code 是「一个 quick input widget + 前缀切模式」，
我们是两个独立面板）、结果列表的信息密度、输入语义切分的完整度。

| # | 动作/场景 | VS Code 的行为 | 我们的行为 | 性质 | 频次 | 补法建议 |
|---|---|---|---|---|---|---|
| 1 | **按 Ctrl+P 与 Ctrl+Shift+P** | 两个键进**同一个** `quickAccess`：`showCommands` → `quickAccess.show('>')`（`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:281,289`，PREFIX 在 `:51`）；`quickOpen` → `quickAccess.show(undefined)`（`vscode-main/src/vs/workbench/browser/actions/quickAccessActions.ts:26,141,151`）。输入框的值一变就按新前缀**就地重建**同一个 picker（`vscode-main/src/vs/platform/quickinput/browser/quickAccess.ts:214-228`） | 两个独立模型对象：`search_state.palette`（`crates/platform/src/app/panels.rs:892-913`）与 `search_state.quick_open`（`crates/platform/src/app/session/mod.rs:903-908`），对应 `Modal::Palette` 与 `Modal::QuickOpen` 两态（`crates/platform/src/app/modal.rs:28,38,125-127,140-142`） | 不同 | 20–50 次 + 10–30 次/天 | 把命令面板并入快速打开的同一模型，`>` 只是前缀 |
| 2 | **Ctrl+Shift+P 打开后屏幕上是什么** | quick input 是浮在窗口上的小框，容器只设 top/left/width，不铺满窗口（`vscode-main/src/vs/platform/quickinput/browser/quickInputController.ts:1139-1145`），宽 `min(窗口宽×0.62, 600)`（`:1048`，MAX_WIDTH `:69`），列表高 `窗口高×0.4`（`:1053`），文档仍在后面 | **✅ 已于 2026-12-16 对齐**：整窗铺底去掉，面板改成浮在窗口上的浮框——`command_palette::draw` 画进 overlay 层（`crates/platform/src/ui/command_ui.rs`），`crates/platform/src/frame.rs` 里它不再算「盖住窗口的面板」，而是窗口画完后浮在上面；文档在面板后面 | 相同（浮框的宽度与位置仍是 #3 那样） | 10–30 次/天 | 已完成；宽度与位置见 #3 |
| 3 | Ctrl+P 浮框的尺寸与位置 | 宽 `min(窗口宽×0.62,600)` 随窗口缩放；顶边 = 标题栏偏移，水平居中于**窗口**（`vscode-main/src/vs/platform/quickinput/browser/quickInputController.ts:1048,1140-1141`） | 宽度写死 640（`crates/platform/src/ui/command_ui.rs:906,1486-1488`）；顶边 = 编辑器正文顶 +12px（`:1493,912`），比 VS Code 低一个标签栏高度 | 不同 | 20–50 次/天 | 宽度改 `min(窗口宽×0.62,600)`，顶边锚到窗口顶 |
| 6 | 已有查询时的排序 | 历史按查询过滤后**仍作为 "recently opened" 组排在最前**（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:669-681,563-566`） | **✅ 已于 2026-12-16 对齐**：最近文件作为 `QuickPickState` 的独立分组，查询过滤后仍在普通文件之前 | 相同 | 20–50 次/天 | 已完成 |
| 7 | 模糊匹配算法与多关键词 | DP 打分矩阵找最优对齐（`vscode-main/src/vs/base/common/fuzzyScorer.ts:79-80`）；查询按空格切成多段分别打分再求和（`:915-930,313-331`） | 单趟贪心扫描，每字母取第一个能放下的位置（`crates/platform/src/fuzzy.rs:41-100`，文件自述是 VS Code 矩阵的近似，`:10-15`）；带空格的查询被当一整段子序列，路径无空格即永不匹配 | 不同 | 20–50 次/天 | 换成矩阵打分，并按空格切分查询 |
| 14 | 在 Ctrl+P 里带行号 | `extractRangeFromFilter` 从查询尾部解析 `path:line:col` / `path#line`（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:346`；`vscode-main/src/vs/workbench/contrib/search/common/search.ts:172-173,180-187`） | 前缀只看**第一个字符**（`crates/platform/src/ui/command_ui.rs:1073-1079`），文件查询用整段文本（`:1238`）→ "main.rs:10" 被当文件名匹配，空结果 | 缺失 | 3–10 次/天 | 解析查询尾部 `:line[:col]` / `#line` |
| 9 | 每行右侧那列文字 | description 是**目录**的相对路径（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:1189-1191`） | **✅ 已于 2026-12-16 对齐**：label 是文件名，description 只保留相对父目录，同名文件可区分 | 相同 | 20–50 次/天 × 可见行数 | 已完成 |
| 10 | 命中字符高亮 | 命中区间写进 `pick.highlights` 并渲染（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:547-550`；`quickInputList.ts:524`） | **✅ 已于 2026-12-16 对齐**：`QuickPickRow::Item::matched_label` 的 UTF-8 字节区间进入分段绘制 | 相同 | 20–50 次/天 | 已完成 |
| 11 | 文件类型图标 | 每行取图标（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:1198` `getIconClasses`） | 无图标（`command_ui.rs` 单文件 grep `icon\|Codicon` 零命中） | 缺失 | 20–50 次/天 | 给文件行加语言图标 |
| 12 | `:` 行号模式的列表与预览 | 列表里**只有一条**，标签是一句话（"Press 'Enter' to go to line 12 at column 3."）（`vscode-main/src/vs/editor/contrib/quickAccess/browser/gotoLineQuickAccess.ts:99-106,226-228,240`）；每敲一键就 `revealRangeInCenter` + 给目标行加装饰（`:114-119,130`），相对行号临时改绝对（`:133-142`） | 列出**所有行号以输入数字开头的行**（`crates/platform/src/ui/command_ui.rs:2299-2311`；"1" 会列出 1、10-19、100…，见 `:2396-2409` 的测试），无实时滚动、无行装饰 | 不同 | 5–15 次/天 | 改成单条摘要 + 输入时实时预览并装饰目标行 |
| 13 | `:` 的列号语义 | 列号是**可见列**，tab 按 tabSize 展开（`vscode-main/src/vs/editor/contrib/quickAccess/browser/gotoLineQuickAccess.ts:216-219,236-239`） | 列号按**字符数**算（`crates/platform/src/app/editing.rs:1735-1743`），tab 不展开 | 不同 | 1–5 次/天 | 列号按可见列换算 |
| 15 | `@` 符号模式的匹配 | 模糊打分（`vscode-main/src/vs/editor/contrib/quickAccess/browser/gotoSymbolQuickAccess.ts:11,193`），支持 `@:kind` 按种类过滤、`@container symbol` 按容器过滤（`:50-52,247-248,250-253`） | 大小写不敏感**子串**匹配，保持原序不重排（`crates/platform/src/ui/command_ui.rs:1224-1234`），无 `@:` 种类过滤 | 不同 | 3–10 次/天 | 符号列表改用同一套模糊打分，支持 `@:` 前缀 |
| 16 | `@` 模式在编辑器里的反馈 | 活动项是编辑器符号时，编辑器实时滚动并高亮该符号（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:270-280,298-319` `decorateAndRevealSymbolRange`） | 只列出符号名和行号（`crates/platform/src/ui/command_ui.rs:1583-1592`），不回车不动编辑器 | 缺失 | 3–10 次/天 | 选中项变化时在编辑器里 reveal + 装饰 |
| 4 | 输入框里怎么表示「当前是什么模式」 | `>` 只是输入框里的一个字；切换模式时输入框内容不变，光标落在前缀之后（`vscode-main/src/vs/platform/quickinput/browser/quickAccess.ts:189,125`）；输入框有 placeholder（`quickInput.ts:1059-1061`） | 输入框左侧常驻一个中文标签（"快速打开/命令/跳到行/文件符号"，`crates/platform/src/ui/command_ui.rs:1083-1090,1638-1640`） | 不同 | 20–50 次/天 | 用模式图标替掉中文标签，或让标签不占输入行 |
| 5 | 空查询时的列表 | 两个分隔组："recently opened"（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:563-566`）与 "file results"（`:594`）；空查询时历史原样全出、不排序（`:660-662`） | **部分对齐**：最近打开已有独立标题并保持原序；普通文件紧随其后但暂不画“文件结果”标题 | 不同 | 1–3 次/天 | 剩余：普通文件组标题 |
| 8 | 打分口径 | label=文件名、description=相对目录（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:1188,1191`），打分**同时看 label 与 description**（`:543`） | **✅ 已于 2026-12-16 对齐**：`QuickPickState` 分别匹配 label 与 description，目录命中降权 | 相同 | 20–50 次/天 | 已完成 |
| 17 | Ctrl+Enter | Enter 接受；Ctrl/Alt/Shift+Enter 为**后台接受**（`vscode-main/src/vs/platform/quickinput/browser/quickInputActions.ts:212-228,230-249`） | 只认 Enter/Esc/↑/↓（`crates/platform/src/ui/command_ui.rs:1294-1311`） | 缺失 | 1–5 次/天 | 认 Ctrl/Shift+Enter 为后台接受 |
| 20 | 没有匹配时 | 一条可点的 "No matching results" 行（`vscode-main/src/vs/workbench/contrib/search/browser/anythingQuickAccess.ts:111-113`） | 一句不可点的提示文字（`crates/platform/src/ui/command_ui.rs:1605-1628`） | 不同 | 1–3 次/天 | 做成一条与 VS Code 相同的占位行 |
| 18 | 上下键到头 | 列表循环（`vscode-main/src/vs/platform/quickinput/browser/quickInput.ts:1091`） | 也循环（`crates/platform/src/ui/command_ui.rs:1350,1380`） | 相同 | — | 不用改 |
| 19 | Esc 与关闭后的焦点 | Esc 关掉整个快输，焦点回到之前的元素（`vscode-main/src/vs/workbench/browser/actions/quickAccessActions.ts:32-39`；`quickInputController.ts:939-949`） | Esc → `Command::Close`，焦点回到原处（`crates/platform/src/ui/command_ui.rs:1295`；`crates/platform/src/app/layout/tests.rs:52-55` 断言 Esc 后侧栏重新拿到焦点） | 相同 | — | 不用改 |

> **2026-12-16 一并修掉的同类问题**：命令面板之外，**任务选择器**（`crates/platform/src/ui/bottom_panel_ui.rs`
> 的 `task_picker`）、**终端配置选择器**（同文件的 `profile_picker`）与**调试启动配置选择器**
> （`crates/platform/src/services/debugging/launch.rs`）当时也是「先把整个 viewport 铺成不透明底、
> 再画浮框」，而且都算 `crates/platform/src/frame.rs` 里「盖住窗口的面板」——编辑器根本不被画。
> 现在三者都改成浮在窗口上的浮框，点浮框外面就关掉，跟快速打开一样。五个浮框（快速打开、
> 命令面板、任务选择器、终端配置选择器、调试启动配置选择器）共用
> `crates/platform/src/ui/picker_ui.rs` 的 `floating_box`：浮框画在 overlay 层（压在编辑器
> 文字之上，而不是被编辑器文字盖住）、自身底色不透明、四周描一圈 `widget.border`，顶部一条
> 焦点线。

### 2.4 查找与替换（Ctrl+F / Ctrl+H / Ctrl+Shift+F）

**差距不在「有没有功能」，而在「动作有没有产生可见后果」。**

| # | 动作/场景 | VS Code 的行为 | 我们的行为 | 性质 | 频次 | 补法建议 |
|---|---|---|---|---|---|---|
| 5 | **查找框里按 Ctrl+V** | 粘贴进查找框（输入框是真 input） | **Ctrl+V 被命令派发先截走，粘贴进文档正文**（`crates/platform/src/app/window_events.rs:1135` 命令派发早于 `:1185` 查找栏处理；`crates/platform/src/workbench/commands.rs:1065` `editor.paste`=ctrl+v；`crates/platform/src/app/editing.rs:2462-2492` 写进编辑器） | 不同 | 每天 3–10 次 | 命令派发前先判定 `self.find.is_some()`，让粘贴进查找框 |
| 2 | **边打字边看结果** | 每敲一个字就**跳到并选中**第一个匹配并滚动到视野中央（`vscode-main/src/vs/editor/contrib/find/browser/findModel.ts:234-236`→`255-265` `editor.setSelection(match)` + `revealRangeInCenterIfOutsideViewport`；`vscode-main/src/vs/editor/common/config/editorOptions.ts:1858` `cursorMoveOnType:true`） | 只更新匹配列表与高亮，光标/选区/滚动都不动（`crates/platform/src/editor/find.rs:149-155,200-225`；`crates/platform/src/app/core/tests.rs:46-54` 只断言 `current_index` 变化） | 不同 | 每天每次查找 | 查找后把 `find.current()` 应用为编辑器选区并 `keep_caret_visible` |
| 3 | 查找框里按 Enter / Shift+Enter | 移到下一个匹配并**选中+滚动**（`vscode-main/src/vs/editor/contrib/find/browser/findController.ts:786-790,807-811`；`findModel.ts:384-414`→`255-265`） | 只把 `current` 下标 +1/-1（`crates/platform/src/app/search/mod.rs:167-180`；`crates/platform/src/editor/find.rs:228-245`），画面上只有高亮颜色变化 | 不同 | 每次查找平均 2–5 次 | 同 #2 |
| 7 | **单独替换一处** | 有 "Replace" 按钮（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:1205-1218`）、`Ctrl+Shift+1`（`findController.ts:1153-1162`）、替换框内 Enter（`:1164-1173`） | `FindBar::replace_current` 存在但**没有任何入口调用**（唯一调用点是其自身单测 `crates/platform/src/editor/find.rs:250-261,402`；对 `app/commands.rs`、`app/window_events.rs`、`workbench/commands.rs`、`app/search/mod.rs`、`ui/search.rs`、`app/editing.rs` 逐文件单路径检索均无命中） | 缺失 | 每天 1–3 次 | 把 `replace_current` 接到 Ctrl+Shift+1 / 替换框 Enter，并画一个 Replace 按钮 |
| 6 | 查找框里按方向键 / Home / Ctrl+A | 在输入框内移动光标或全选（`vscode-main/src/vs/base/browser/ui/findinput/findInput.ts:109-127`） | **✅ 已于 2026-12-16 对齐**：方向键、Home/End、Shift 选区、Ctrl+方向键、Delete 与 Ctrl+A 都由查找栏的 `TextFieldState` 接管（`crates/platform/src/app/search/mod.rs`、`crates/platform/src/editor/find.rs`） | 相同 | 每天 1–5 次 | 已完成 |
| 4 | 查找栏的输入框本身 | 真 DOM 输入框：真实光标、可选中、可点击定位、可粘贴（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:840-844`） | **部分对齐**：query/replacement 已迁到 `TextFieldState`，光标、选区、粘贴和长文本水平滚动均使用 ui-kit；尚未接指针点击定位（`crates/platform/src/editor/find.rs`、`crates/platform/src/frame.rs`） | 不同 | 每天每次查找 | 剩余：用 `TextInputLayout::hit` 接点击定位 |
| 26 | 大小写不敏感的范围 | Unicode 感知（`vscode-main/src/vs/editor/common/model/textModelSearch.ts:59-65`） | 编辑器查找栏**只折 ASCII**（`crates/text/src/search.rs:114-118,144-175` `to_ascii_lowercase`），搜索面板却是 Unicode（`crates/workspace/src/search.rs:1122` `to_lowercase`）——**同一个产品里两套语义** | 不同 | 每天 0–2 次 | 编辑器查找栏改用 Unicode 折叠，与面板对齐 |
| 16 | 查找框与搜索面板之间的开关状态 | 从查找框带出搜索面板时，三个开关**一起带过去**（`vscode-main/src/vs/workbench/contrib/search/browser/searchView.ts:1297-1310`） | 面板是**另一套独立状态**，打开时全关；连查询串也不带（`crates/platform/src/ui/search.rs:312-321`；`crates/platform/src/app/search/mod.rs:431-445`） | 不同 | 每天 2–8 次 | 开面板时从 `FindBar` 拷贝 query + 三个开关 |
| 23 | 搜索面板的结果分组 | 文件→匹配的树，文件行带命中数徽章，顶部有 `N results in M files`（`vscode-main/src/vs/workbench/contrib/search/browser/searchResultsView.ts:176,293-364,386-466`；`searchView.ts:2261-2263`） | **扁平列表**，每行一个命中；按文件「折叠」只是把该文件的行合成一行（`crates/platform/src/ui/search.rs:1834-1935`） | 不同 | 每天每次全工程搜索 | 结果区改成按文件分组的树 |
| 24 | 搜索面板：打开一条结果 | 打开文件并把**匹配范围**设为选区（`vscode-main/src/vs/workbench/contrib/search/browser/searchView.ts:2310-2337,2597-2611`） | 打开文件后光标落在**行首**（`crates/platform/src/app/editing.rs:2520-2523`），`SearchHit` 里根本没有列信息（`crates/workspace/src/search.rs:77-88`） | 不同 | 每天 5–20 次 | `SearchHit` 增加列/范围，命中行带入选区 |
| 22 | 搜索面板：include / exclude | **两个独立输入框**，另有「只在打开的文件中搜/只在改动文件中搜」开关（`vscode-main/src/vs/workbench/contrib/search/browser/searchView.ts:580-622,594-601`） | 只有**一个**「路径包含」框，靠 `!` 前缀区分排除（`crates/workspace/src/search.rs:1044-1075`；`crates/platform/src/ui/search.rs:218-219,788-792`） | 不同 | 每天 1–5 次 | 拆成 include/exclude 两个框，再补两个开关 |
| 20 | 正则跨行匹配 | 支持：查找框是 textarea，`Ctrl+Enter` 插换行，模型按 `multiline` 正则搜（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:894-903,1009-1011`；`vscode-main/src/vs/editor/common/model/textModelSearch.ts:35-39,169-170`） | **不支持**：逐行匹配，匹配永不跨行（`crates/text/src/search.rs:10-14,75-86`；`crates/workspace/src/search.rs:1206-1210`） | 缺失 | 每天 0–2 次 | 查找引擎改成整篇匹配 |
| 8 | 正则替换里的反向引用 `$1` | 支持 `$0 $1 $2 $$ \n \t` 等（`vscode-main/src/vs/editor/contrib/find/browser/replacePattern.ts:215-228,289-342`） | 编辑器查找栏是**字面替换**，`$1` 原样写入（`crates/platform/src/editor/find.rs:254-255` → `crates/editor-core/src/lib.rs:1098-1137`）；而搜索面板的替换**是支持** `$1` 的（`crates/workspace/src/search.rs:1208-1215`） | 不同 | 每天 0–2 次 | 编辑器查找栏复用 `workspace::search::replacement_edits` |
| 21 | 「只在选区中查找」(Alt+L) | 有开关与 `Alt+L`（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:1102-1135`；`findModel.ts:51-54`） | 没有；`Alt+L` 被吞成空操作（`crates/platform/src/app/search/mod.rs:144-161` 只处理 C/W/R） | 缺失 | 每天 0–2 次 | 给 `FindBar` 加 `search_scope` |
| 9 | 「保留大小写」(Preserve Case) | 有独立开关，替换框内 `Alt+P`（`vscode-main/src/vs/editor/contrib/find/browser/findModel.ts:55-58`；`findWidget.ts:1163,1173-1187`） | 没有；查找栏里 `Alt+P` 被吞掉（`crates/platform/src/app/search/mod.rs:144-161`） | 缺失 | 每天 0–1 次 | 加 Preserve Case 开关；与现有 `Alt+P`（路径框）撞键，需换键 |
| 11 | 关掉再重新打开查找框 | 上次的查询串与三个开关都还在，并按工作区持久化（`vscode-main/src/vs/editor/contrib/find/browser/findController.ts:319-338,137,149-152,198-211`） | 整个 `FindBar` 被丢弃，查询与三个开关**全部清零**（`crates/platform/src/app/search/mod.rs:163-166,206-208,213-218`；`crates/platform/src/editor/find.rs:40-47`） | 不同 | 每天 5–15 次 | 关闭时保留 `FindBar` 实例 |
| 1 | 打开查找框时光标停在词上 | 输入框被**光标处的词**预填（`vscode-main/src/vs/editor/contrib/find/browser/findController.ts:51-57`；`vscode-main/src/vs/editor/common/config/editorOptions.ts:1860` `seedSearchStringFromSelection:'always'`） | 只有**存在选区**且不跨行才预填；光标停在词上时输入框是空的（`crates/platform/src/editor/find.rs:134-144`） | 不同 | 数十次/天 | `FindBar::open` 在选区为空时取 `word_at_caret` |
| 12 | 三个开关的位置 | 画在输入框**内部右侧**（Aa / ab / .*），`showCommonFindToggles:true`（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:1012`；`vscode-main/src/vs/base/browser/ui/findinput/findInput.ts:129-196`） | 画在输入框**外面**一排三个图标按钮（`crates/platform/src/frame.rs:1956-1965,2030-2042`） | 不同 | 每天每次查找 | 把三个开关画进输入框右侧 |
| 17 | 结果计数 | `1 of 12`，无结果时 `No results`，上限 19999 显示 `19999+`（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:77-78,457-487`） | `1/12` + 规则后缀 `（Match Case · Whole Word）`（`crates/platform/src/editor/find.rs:300-326`），无上限 | 不同 | 每天每次查找 | 计数文案改成 `N of M` |
| 18 | 找不到时 | 计数区显示 `No results`，上下个按钮变灰（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:480,537-538`） | 状态区显示「没有找到」（`crates/platform/src/editor/find.rs:322-323`），且**没有上下个按钮**（`crates/platform/src/frame.rs:2030-2042` 只画了 3 个规则按钮） | 不同 | 每天 0–3 次 | 补上下一个/上一个按钮 |
| 19 | 匹配高亮 | 所有匹配一种底色，当前匹配另一种底色**并带边框**（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:1474-1496`） | 两种底色，当前匹配只换色、**无边框**、也不选中（`crates/platform/src/editor/editor_view.rs:727-753`；`crates/platform/src/theme.rs:821-832`） | 不同 | 每天每次查找 | 给当前匹配加 1px 边框；配合 #2 选中它 |
| 29 | 查找栏展开/收起替换栏 | 有展开按钮，`Ctrl+F` 不会收起已展开的替换栏（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:1242-1254`） | 只能整条重新打开：`Ctrl+F` 会把替换栏**收掉**（`crates/platform/src/editor/find.rs:131-133`） | 不同 | 每天 0–3 次 | 加展开按钮，`open()` 不要覆盖 `replacing` |
| 10 | Esc | 关闭查找框，焦点回编辑器（`vscode-main/src/vs/editor/contrib/find/browser/findController.ts:1071-1080`；`findWidget.ts:641-643`） | 关闭查找框，键盘回正文（`crates/platform/src/app/search/mod.rs:163-166`） | 相同 | — | 不用改 |
| 13 | 三个开关的快捷键 | `Alt+C` / `Alt+W` / `Alt+R`（`vscode-main/src/vs/editor/contrib/find/browser/findModel.ts:39-50`） | 同样是 `Alt+C` / `Alt+W` / `Alt+R`（`crates/platform/src/app/search/mod.rs:144-161`） | 相同 | — | 不用改 |
| 14 | 三个开关的默认状态 | 全关（`vscode-main/src/vs/editor/contrib/find/browser/findState.ts:116-124`） | 全关（`crates/platform/src/editor/find.rs:40-47`；`crates/text/src/search.rs:27-33`） | 相同 | — | 不用改 |
| 15 | 切换开关后 | 立即重搜（`vscode-main/src/vs/editor/contrib/find/browser/findModel.ts:147-177`） | 立即重搜（`crates/platform/src/editor/find.rs:179-194`） | 相同 | — | 不用改 |
| 27 | 查找框的位置 | 编辑器右上角浮层（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:354-361` `TOP_RIGHT_CORNER`） | 编辑器正文右上角浮层（`crates/platform/src/frame.rs:1918-1938`） | 相同 | — | 不用改 |
| 28 | 查找与替换的入口键 | `Ctrl+F` 查找、`Ctrl+H` 替换（`vscode-main/src/vs/editor/contrib/find/browser/findController.ts:566-598,1004-1059`） | `Ctrl+F`（`crates/platform/src/workbench/commands.rs:1194-1200`）、`Ctrl+H`（`crates/platform/src/app/search/mod.rs:101-120`）、`Ctrl+Shift+F`（`crates/platform/src/workbench/commands.rs:1483-1489`） | 相同 | — | 不用改 |

> **一处自相矛盾的注释**：`crates/platform/src/editor/find.rs:12-14` 与
> `crates/text/src/search.rs:5-8` 都写着「两边规则一致」，但 #26 显示编辑器查找栏
> 只折 ASCII、搜索面板折 Unicode，代码已经不成立了。

### 2.5 源码管理面板（Git / Source Control）

> **先纠正差距清单里的一个前提**：`docs/VSCODE_PARITY_GAPS.md:703` 写
> 「VS Code 是在每个文件下面把几处改动直接摊开，每一处旁边有个按钮」——
> **不准确**。VS Code 的树只有「仓库 → 分组 → 文件」三级
> （`vscode-main/src/vs/workbench/contrib/scm/browser/scmViewPane.ts:531-587,629-717`），
> 改动细节在**点文件后打开的 diff 编辑器**里逐块摊开，行号槽右侧才有「暂存这一块」
> 的 `+` 按钮（`vscode-main/extensions/git/package.json:2877-2883`
> `diffEditor/gutter/hunk` → `git.diff.stageHunk`）。
> 两侧都摊开，只是摊开的位置不同——差距仍在，但不在清单写的那一处。

**差距集中在「一个动作要按几下键 / 看几层」**，不在「有没有这个功能」。

| # | 动作/场景 | VS Code 的行为 | 我们的行为 | 性质 | 频次 | 补法建议 |
|---|---|---|---|---|---|---|
| 2 | **丢弃改动（discard）** | 行内「丢弃」按钮 → **模态确认框**，含 "This is IRREVERSIBLE!" 文案（`vscode-main/extensions/git/src/commands.ts:2208-2243` → `:2274-2312` → `:2314-2341` `window.showWarningMessage(..., {modal:true})`） | **整个产品代码里没有丢弃**：全 crates 目录检索 `clean`/`checkout --`/`restore` 只命中 `crates/workspace/src/git.rs:737` 的 `restore --staged`（取消暂存）；对 `workbench_chrome.rs`、`search.rs`、`settings_ui.rs`、`app/tests/mod.rs`、`frame.rs`、`app/explorer/mod.rs`、`app/git/mod.rs`、`services/source_control/git.rs` 逐文件单路径复查，discard/丢弃 均 0 命中 | 缺失 | 每工作日 0–3 次（每次丢掉的是未保存的工作） | 补 `git clean` 能力 + **强制模态确认框**（复用现成 `GitBox`/`RenameBox` 模态） |
| 8 | 一个文件同时有暂存和未暂存改动（`MM`） | 同一文件**同时出现在**「Staged Changes」和「Changes」两个分组（`vscode-main/extensions/git/src/sourceControl.ts:177-180`） | `status()` 把 porcelain 的两个字母**压成一个**（`crates/workspace/src/git.rs:263-274`：`MM` → state=`M`, staged=true），文件**只出现在「暂存的更改」**，未暂存的那半在面板里**根本看不见**（`crates/platform/src/app/chrome.rs:602-607`） | 缺失 | 每工作日 0–3 次 | `GitStatus` 改成每个文件两条记录（staged/unstaged 各一） |
| 9 | 冲突文件 | 独立的第三个分组「Merge Changes」，冲突色 `gitDecoration.conflictingResourceForeground`，字母 `!`，可开合并编辑器（`vscode-main/extensions/git/src/sourceControl.ts:177`；`repository.ts:141-148,81-88,480-486`） | 没有冲突分组：冲突文件被算成**已暂存**（`crates/workspace/src/git.rs:263-274`，`UU` → state=`U`, staged=true），混在「暂存的更改」里，没有冲突解决入口 | 不同 | 每工作日 0–1 次（排查成本最高） | 拆出「冲突」分组并给单独的解决入口 |
| 17 | 刷新时机 | 事件驱动：监视 `.git` 目录变化，状态一变就重跑（`vscode-main/extensions/git/src/watch.ts:13-21`；`sourceControl.ts:171`） | 资源管理器角标**每 5 秒轮询一次**（`crates/platform/src/app/explorer/mod.rs:1080-1086`）；源代码管理侧边栏只在「切到该页 / 打开工程 / 自己操作过」之后重读（`crates/platform/src/app/layout/mod.rs:179-183`；`crates/platform/src/app/session/mod.rs:678-681`；`crates/platform/src/app/git/mod.rs:622-628`），**保存文件后不刷新** | 不同 | 每工作日 5–20 次 | 侧边栏状态接上 `.git` 目录监视，或至少在保存后重读 |
| 1 | 暂存/取消暂存一个文件 | 文件行右侧 **hover 出行内图标按钮**（`vscode-main/extensions/git/package.json:2558-2565` 挂 `git.stage`/`git.clean` 到 `scm/resourceState/context` 的 `inline@2`；`scmViewPane.ts:687,758-767`；`media/scm.css:372-378` 默认 `display:none`，`:380-389` hover 才显示） | 每个文件下面**多出一整行**文字「暂存」/「取消暂存」（`crates/platform/src/app/chrome.rs:629-642`），全屏面板里则完全没有按钮（`crates/platform/src/services/source_control/git.rs:823-875`） | 不同 | 每工作日 5–15 次 | 给侧边栏行加 hover 行内按钮（顺带要补上仓库里完全没有的 hover 命中测试机制） |
| 3 | 批量暂存/取消暂存 | 组标题行内「全部暂存/全部取消暂存/全部丢弃」（`vscode-main/extensions/git/package.json:2279-2287,2298-2317`）**并且**支持多选（`scmViewPane.ts:608-627` 把选中项全部传给 `action.run`） | 只有两个固定标题按钮「+全部」「-全部」（`crates/platform/src/app/chrome.rs:73-80` → `crates/platform/src/app/git/mod.rs:631-657,690-716`），**没有多选**，没有「全部丢弃」 | 不同 | 每工作日 1–4 次 | 加多选 + 组标题行的三个行内按钮 |
| 4 | 改动怎么摊开 | 树里只到**文件**一级；点文件开 **diff 编辑器**（`vscode-main/extensions/git/src/repository.ts:471-501` `resolveChangeCommand` → `vscode.diff`），改动在 diff 里逐块摊开 | 全屏面板里 Enter **再进一页**才看到某一处改动（`crates/platform/src/app/git/mod.rs:915-934` 切到 `GitView::Hunks`；`crates/platform/src/services/source_control/git.rs:751-820` 画这一页），Esc 才回来（`:892-907`） | 不同 | 每工作日 3–10 次 | 把「一处一处的改动」摊在文件行下面，去掉中间那一页 |
| 5 | 行内「暂存这一处」快捷入口 | diff 编辑器行号槽右侧的 `+` 按钮（`vscode-main/extensions/git/package.json:2877-2883` `diffEditor/gutter/hunk` → `git.diff.stageHunk`） | 行号槽只有**彩色标记**，没有按钮（`crates/platform/src/editor/gutter.rs:109-125` `lines_with_git`；`crates/platform/src/frame.rs:372-382`） | 缺失 | 每工作日 2–8 次 | 在 gutter 里给已改动行加 `+` 按钮 |
| 6 | 文件状态标识 | 字母 M/A/D/R/T/U/I/C/`!`，**每种状态不同颜色**（`vscode-main/extensions/git/src/repository.ts:59-92` `getStatusLetter`，`:119-152` `getStatusColor`），删除的文件名**划线**（`:249-260`），字母作为行尾徽章（`scmViewPane.ts:779-782`） | 面板里是**中文词**「改了/新增/未纳入/删除/冲突」（`crates/workspace/src/git.rs:30-51` `GitEntry::label()`，用在 `crates/platform/src/services/source_control/git.rs:855-861`），颜色**只按暂存与否两分**（`git.rs:850-854`），删除的文件不划线 | 不同 | 每工作日常见 | 统一改用 git 字母，颜色按状态取，删除加划线 |
| 7 | 资源管理器脏标记 | 彩色字母 + hover 提示状态名（`vscode-main/extensions/git/src/repository.ts:245-247,270-277` `decorations.tooltip` = "Modified" 等；`scmViewPane.ts:716` `data-tooltip`） | **有字母**（`crates/workspace/src/git.rs:317-328` `letter_of`：M/A/D/R/C/`??`→U/冲突→!）但**只有一种颜色**（`crates/platform/src/ui/workbench_chrome.rs:1759-1766` 用 `side_bar_detail_foreground`），且**没有 hover 提示**——全仓库没有 tooltip 机制 | 不同 | 每工作日几十次 | 先加最小 hover 能力，角标按状态上色 |
| 11 | 提交信息框 | **常驻**在面板顶部，是编辑器控件、随内容长高；placeholder 写明快捷键「Message (Ctrl+Enter to commit)」；`scm.acceptInput` 绑定 `Ctrl+Enter`（`vscode-main/src/vs/workbench/contrib/scm/browser/scmInput.ts:484-505`；`scm.contribution.ts:426-452`）；标题栏有 ✓ Commit 按钮（`vscode-main/extensions/git/package.json:1924-1929`） | 按 `C` **弹一个单行模态框**（`crates/platform/src/app/git/mod.rs:1031-1039` 打开、`:1855-1900` 按键、`:1871-1875` Enter 提交）；**没有 Ctrl+Enter**，框是单行不能换行 | 不同 | 每工作日 2–6 次 | 做成侧边栏常驻控件（多行 + Ctrl+Enter + 标题栏 ✓ 按钮） |
| 13 | 没有可提交内容时 | 模态问「There are no staged changes to commit. Would you like to stage all your changes and commit them directly?」（`vscode-main/extensions/git/src/commands.ts:2458-2462`）；空说明时弹「Please provide a commit message」（`:2623-2628`） | 空说明只在状态栏写「提交说明不能是空的」（`crates/platform/src/app/git/mod.rs:1995-1998`）；暂存区为空时直接跑 `git commit`，失败后在状态栏显示原始错误（`:2025-2031`） | 缺失 | 每工作日 0–2 次 | 暂存区为空时弹模态问「要全部暂存并提交吗」 |
| 14 | 分支与远端入口 / ahead-behind | 状态栏**可点**的分支项 + 同步指示器，有 ahead/behind 计数（`vscode-main/extensions/git/src/statusbar.ts:240-285`；`repository.ts:3340-3358` `syncLabel`） | 状态栏只写纯文本「分支 {name}」，**不可点**（`crates/platform/src/app/chrome.rs:258-261`；`crates/platform/src/ui/workbench_chrome.rs:2264-2267` `Hit` 枚举只有 `Bell`）；**没有 ahead/behind**（`crates/workspace/src/git.rs:963-973` 的 git 格式串只取 `%(HEAD)|%(refname)|%(upstream:short)`） | 缺失 | 每工作日 3–8 次 | 状态栏加分支按钮 + 同步指示器（含 ahead/behind） |
| 15 | 点文件看差异 | 开 **diff 编辑器**（`vscode-main/extensions/git/src/repository.ts:496-499` `command: 'vscode.diff'`） | 点文件**打开原文件**（不是差异视图）（`crates/platform/src/app/chrome.rs:619-625`），**删除的文件点了没反应**（`:619-621` `state == "D"` → `SideBarAction::None`）；差异只在全屏面板右侧以纯文本 unified diff 呈现（`crates/platform/src/services/source_control/git.rs:1010-1048`） | 不同 | 每工作日 3–10 次 | 侧边栏文件行改为打开 diff 视图；删除的文件也给出 diff |
| 16 | 面板形态 | SCM 是**侧边栏视图**，与编辑器并存（`vscode-main/src/vs/workbench/contrib/scm/browser/scm.contribution.ts:68` 注册为 view） | 侧边栏也有一个「源代码管理」（`crates/platform/src/ui/workbench_chrome.rs:63,76`），但**另有一个覆盖整个窗口的全屏面板**（`crates/platform/src/services/source_control/git.rs:499-501`；`crates/platform/src/frame.rs:793-802`），Ctrl+Shift+G 打开，会遮住编辑器 | **多余** | 每工作日 2–6 次 | 让全屏面板与侧边栏共用一套键位，或把全屏面板降级为侧边栏的展开页 |
| 10 | 未跟踪文件 | 独立的「Untracked Changes」分组，行内按钮是 `git.stage`+`git.clean`（`vscode-main/extensions/git/package.json:2416-2428`） | 混在「更改」组里，标签「未纳入」（`crates/workspace/src/git.rs:37`），无丢弃按钮 | 不同 | 每工作日 1–3 次 | 分出「未跟踪」分组并给两个行内按钮 |
| 18 | 空状态 / 未初始化的仓库 | 空文案「No source control providers registered.」；命令面板有「Initialize Repository」（`vscode-main/extensions/git/package.json:96-99` `git.init`） | 有改动时显示「没有改动」（`crates/platform/src/services/source_control/git.rs:563-567`；侧边栏 `crates/platform/src/app/chrome.rs:594-598`）；没有仓库时给「打开文件夹 / 克隆」两个按钮（`crates/platform/src/app/chrome.rs:651-667`），**没有「初始化仓库」** | 缺失 | 每工作日 0–1 次 | 加「初始化仓库」动作 |
| 12 | 提交说明历史 | SCM 输入框用 ↑↓ 翻旧说明（`vscode-main/src/vs/workbench/contrib/scm/browser/scmInput.ts:450-453`） | **有，而且更强**：按仓库存 20 条、持久化到磁盘、↑↓ 翻（`crates/platform/src/workbench/commit_messages.rs:37-68`；`crates/platform/src/app/git/mod.rs:1891-1892,1961-1976`） | 相同 | — | 已对齐，且比 VS Code 强 |
| 19 | 分组上的数量徽章 | 组标题右侧计数徽章（`vscode-main/src/vs/workbench/contrib/scm/browser/scmViewPane.ts:566`） | 组标题右侧写数字（`crates/platform/src/app/chrome.rs:611`） | 相同 | — | 已对齐 |
| 20 | 活动栏上的改动数角标 | 仓库行的计数徽章（`vscode-main/src/vs/workbench/contrib/scm/browser/scmRepositoryRenderer.ts:181-185`） | 活动栏图标上的数字 = 改动文件数（`crates/platform/src/app/chrome.rs:200-205`） | 相同 | — | 已对齐 |

> **三处「静默失真」**：#8 未暂存的那半看不见、#9 冲突文件被算成已暂存、
> #17 保存文件后侧边栏不刷新——三处都不会报错，只会让人以为自己做对了，
> 且都直接导致错误提交。

### 2.6 编辑器内交互（补全 / hover / 多光标 / 滚动 / 视觉）

**差距不在「有没有」，而在触发时机和呈现层。** 功能零件基本齐了，但同一串
用户动作走出的可见结果序列不一样。

| # | 动作/场景 | VS Code 的行为 | 我们的行为 | 性质 | 频次 | 补法建议 |
|---|---|---|---|---|---|---|
| 1 | **打字时自动弹出补全列表** | 打完字光标右移即触发 quick suggest，延迟 `quickSuggestionsDelay`=10ms（`vscode-main/src/vs/editor/contrib/suggest/browser/suggestModel.ts:395-398,460-528`；`vscode-main/src/vs/editor/common/config/editorOptions.ts:3962-3966`） | 只有服务器在 `completionProvider.triggerCharacters` 里声明过的字符才弹（`.`/`:`），其余字母一律不弹；否则要按 Ctrl+Space（`crates/platform/src/app/language/mod.rs:2682-2695,1140-1143`） | 缺失 | **100–500 次/天** | 加一条「光标右移且行内有词 → 请求 completion(Invoked)」的快速建议通道，10ms 去抖 |
| 9 | hover 出现的延迟 | 默认 300ms，拆成 150ms+150ms 两段等待以免抖动（`vscode-main/src/vs/editor/common/config/editorOptions.ts:2455-2462,2478-2483`；`vscode-main/src/vs/editor/contrib/hover/browser/hoverOperation.ts:94-104`） | 指针静止满 **500ms** 才问服务器，且只在 100ms 的泵里检查（`crates/platform/src/app/window_events.rs:1780-1792,391-395`） | 不同 | 20–100 次/天 | 降到 300ms，并把「指针是否移动」作为事件源而非靠泵轮询 |
| 10 | hover 内容的呈现 | 走 markdown 渲染器，代码块/列表/链接都渲染（`vscode-main/src/vs/editor/contrib/hover/browser/markdownHoverParticipant.ts:502-511`） | 纯文本单色块，**markdown 源码原样露出**（`crates/platform/src/frame.rs:1598-1628`；`crates/platform/src/lib.rs:2173-2190`；测试断言原样保留代码围栏 `crates/platform/src/app/tests/editor.rs:398-407`） | 不同 | 20–100 次/天 | 复用已有的 `pulldown_cmark`（`crates/ui/src/document_preview.rs:10` 已在用） |
| 11 | hover 里的动作链接 | hover 底部有动作容器，放「跳转到定义」「查找引用」等可点链接（`vscode-main/src/vs/editor/contrib/hover/browser/markdownHoverParticipant.ts:312-317`） | hover 只是一段字符串，没有链接、没有可点动作（`crates/platform/src/frame.rs:1598-1628`） | 缺失 | 10–40 次/天 | hover 面板底部加一排动作按钮 |
| 19 | 编辑器右侧滚动条 | 有竖滚动条，默认 `'auto'`（需要时才现形），宽 14px（`vscode-main/src/vs/editor/common/config/editorOptions.ts:4360-4369,4379-4388`） | 正文里**没有滚动条**，只有小地图（`crates/platform/src/frame.rs:394-403`；`editor_view.rs`、`window_events.rs`、`editing.rs` 单文件重查均无命中） | 缺失 | 20–80 次/天 | 加一条 auto 显隐的竖滚动条（宽 14，hover 才实心） |
| 24 | Home / End | Home 先到**首个非空白字符**，再按一次才到列 0（`vscode-main/src/vs/editor/common/cursor/cursorMoveCommands.ts:58-72`；`vscode-main/src/vs/editor/browser/coreCommands.ts:1005-1015`） | Home 直接到列 0，不认缩进（`crates/platform/src/editor/editor_view.rs:542-554,527-539`） | 不同 | 20–60 次/天 | 改成「首个非空白 ↔ 列 0」两态切换 |
| 26 | 缩进参考线 | 层级按模型的 `indentSize` 画，并把光标所在的**活动缩进层单独高亮**（`vscode-main/src/vs/editor/browser/viewParts/indentGuides/indentGuides.ts:200-225,193-198,214-219`） | 每 **4 个空格**一级（写死的 `INDENT_STEP = 4`），所有参考线同色，活动层不突出（`crates/platform/src/editor/editor_view.rs:29-30,928-962`） | 不同 | 几百次/天 | 缩进步长跟随 tabSize，并高亮光标所在的那层 |
| 16 | 光标形状（选区为空时） | `cursorStyle` 六种可选（默认 `line`），选区非空时加 `has-selection` 类切形状（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6452-6455`；`vscode-main/src/vs/editor/browser/viewParts/viewCursors/viewCursors.ts:286-312`；`viewCursors.css:22-40`） | 恒定一条 2px 竖线，无形状设置，选区非空时也不变（`crates/platform/src/editor/editor_view.rs:26-27,1077-1101`） | 不同 | 每天都看着 | 至少实现「选区非空 → 方块」这一档，再加 `cursorStyle` 设置项 |
| 3 | 接受补全的按键分工 | Enter 接受（受 `acceptSuggestionOnEnter` 控制）、Tab 接受、Shift+Tab 切换插入/替换（`vscode-main/src/vs/editor/contrib/suggest/browser/suggestController.ts:854-856,887-904`；`vscode-main/src/vs/editor/common/config/editorOptions.ts:602-610`） | Enter 与 Tab 都直接接受该条目，无插入/替换模式切换（`crates/platform/src/app/language/mod.rs:1110-1113`） | 不同 | 10–40 次/天 | 命中 `textEdit` 时用其 range 替换，Tab 在插入/替换间切换 |
| 4 | 补全列表每一行的呈现 | `<icon><label><signature><qualifier> | <type><readmore>`：kind 图标、detail 独立右列、匹配字符高亮、deprecated 删除线（`vscode-main/src/vs/editor/contrib/suggest/browser/suggestWidgetRenderer.ts:67,172,202,205-208,213-217`） | 每行只有 label 纯文本 + 右对齐 detail，无 kind 图标、无匹配高亮（`crates/platform/src/editor/completion.rs:626-660`） | 不同 | 几十次/天 | 在 `CompletionItem` 上补 kind 字段并画图标，把命中的字符加亮 |
| 5 | 补全列表底部的状态条 | 底部状态条显示 Insert/Replace/Select/Show More 等当前可用动作（`vscode-main/src/vs/editor/contrib/suggest/browser/suggestWidgetStatus.ts:39,62-81`；`suggestController.ts:860-876,934-940,1025-1037`） | 列表没有状态条，只有顶端一条 1px 边框（`crates/platform/src/editor/completion.rs:603-609`） | 缺失 | 10–30 次/天 | 底部加一行动作提示 |
| 6 | 列表项排序依据 | fuzzy 得分 → 与光标的距离 → 服务器原序（`vscode-main/src/vs/editor/contrib/suggest/browser/completionModel.ts:244-260`） | fuzzy 得分 → `sortText` → 服务器原序，**没有「离光标更近者优先」**（`crates/platform/src/editor/completion.rs:567-576`） | 不同 | 50–200 次/天 | 补一维「候选与光标的字符距离」作为同分次级键 |
| 7 | commit character | 只认**条目自己**声明的 `commitCharacters`；条目没声明就没有任何提交字符（`vscode-main/src/vs/editor/contrib/suggest/browser/suggestCommitCharacters.ts:38-53`） | 条目自己有就用自己的，没有则回落到**列表级**的 `allCommitCharacters`（`crates/platform/src/editor/completion.rs:341-352`；`crates/platform/src/app/language/mod.rs:556-563`） | 不同 | 5–20 次/天 | 提交字符只看条目自己；列表级字符需显式开启 |
| 17 | 次级光标的颜色 | 主/次光标用不同颜色（`editorMultiCursorPrimaryForeground`/`SecondaryForeground`）（`vscode-main/src/vs/editor/browser/viewParts/viewCursors/viewCursors.ts:15-18`） | 所有光标同色同宽（`crates/platform/src/editor/editor_view.rs:1086-1100`） | 不同 | 用多光标时每次都碰 | 给非主光标单独取色 |
| 20 | 滚动越过最后一行 | 默认开 `scrollBeyondLastLine=true`，末行之后还能滚将近一屏（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6865-6867,3089`） | 夹紧在最后一行，末行之后没有余量（`crates/ui/src/view.rs:28-32`；`crates/platform/src/editor/editor_view.rs:316-319`） | 不同 | 10–30 次/天 | 把 `first_line` 上界放宽到 `line_count - visible_lines + 约一屏` |
| 22 | 滚轮一次滚多少 | 按像素增量 × `mouseWheelScrollSensitivity`（默认 1）滚动，灵敏度是公开设置（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6665-6668`；`vscode-main/src/vs/base/browser/ui/scrollbar/scrollableElement.ts:490`） | 固定折算成 **3 行**（`MouseScrollDelta::LineDelta(_, y) => y * 3.0`），无灵敏度设置（`crates/platform/src/app/settings/mod.rs:1564-1572`；`crates/platform/src/app/editing.rs:1305-1314`） | 不同 | 30–100 次/天 | 加 `mouseWheelScrollSensitivity`，按行高而非固定 3 行折算 |
| 27 | 空白字符渲染 | 默认 `'selection'`：只在选中的文字里显示空白点（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6835-6837`） | 没有空白字符渲染（`crates/platform/src/editor/editor_view.rs:941` 只有量空格宽度那一句） | 缺失 | 5–20 次/天 | 加 `renderWhitespace` 设置，默认 `selection` |
| 28 | 光标闪烁样式 | `cursorBlinking` 五种（`blink`/`smooth`/`phase`/`expand`/`solid`），默认 `blink`，间隔 500ms（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6432-6435,242-245`） | 硬编码：`(epoch.elapsed().ms() % 1000) >= 500` 即隐藏，无设置项（`crates/platform/src/app/window_events.rs:428-433`） | 不同 | 要换样式才察觉 | 加 `cursorBlinking` 设置，至少支持 `solid` 与 `blink` |
| 30 | 匹配括号 | 默认 `matchBrackets='always'`：当前行上任意一对括号都被标出，且画底色 **+ 边框框**（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6653-6657`；`vscode-main/src/vs/editor/common/core/editorColorRegistry.ts:57-58`） | 只在光标紧邻括号时才标（测试断言「不在括号旁就找不到」，`crates/platform/src/app/tests/editor.rs:665-683`），且只画底色不画边框（`crates/platform/src/editor/editor_view.rs:811-836`） | 不同 | 10–40 次/天 | 按 `'always'` 语义在整行里找配对，并补边框框 |
| 21 | Ctrl+滚轮缩放 | 默认**关闭**（`editor.mouseWheelZoom`=false），只有开了才响应（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6670-6671`；`vscode-main/src/vs/editor/browser/controller/mouseHandler.ts:158-172`） | **无条件生效**，正文上 Ctrl+滚轮直接改字号（`crates/platform/src/app/window_events.rs:708-730,837-854`） | **多余** | 偶尔误触 | 改成受设置项控制（默认与 VS Code 一致为关） |
| 2 | Esc 关掉列表后 Ctrl+Space 召回 | Esc 取消建议，`Ctrl+Space` 重新触发（`vscode-main/src/vs/editor/contrib/suggest/browser/suggestController.ts:796-830`） | Esc 丢弃列表并吞掉按键，Ctrl+Space 走 `request_completion(Invoked)` 重新问服务器（`crates/platform/src/app/language/mod.rs:1094-1097,1140-1143`） | 相同 | — | 已对齐 |
| 8 | 片段占位符 Tab 行走 | 由 SnippetController2 驱动 | `SnippetSession` 把同号占位符合成一组，Tab 前进/Shift+Tab 后退，填完恢复缩进（`crates/platform/src/editor/completion.rs:119-154,191-202`；`crates/platform/src/app/language/mod.rs:998-1023`） | 相同 | — | 已对齐 |
| 12 | 指针移出正文后 hover 消失 | 监听 `onMouseLeave` 立即隐藏（`vscode-main/src/vs/editor/contrib/hover/browser/contentHoverController.ts:109`） | 指针不在文字上就清掉 hover（`crates/platform/src/app/window_events.rs:416-424`） | 相同 | — | 已对齐 |
| 13 | Alt+点击加光标 / Ctrl+点击跳转定义 | `editor.multiCursorModifier` 默认 `'altKey'`（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6682-6685,3775-3780`） | 完全一致：Alt 加光标、Ctrl 跳定义（`crates/platform/src/app/editing.rs:987-990`） | 相同 | — | 已对齐（`crates/platform/src/editor/editor_view.rs:377-378` 的注释写反了，顺手改） |
| 14 | Esc 取消多光标 | 有多选区时 Esc 走 `removeSecondaryCursors`，只剩主光标（`vscode-main/src/vs/editor/browser/coreCommands.ts:1802-1821`） | Esc 取消选区与列选框，回到一个光标（`crates/platform/src/app/window_events.rs:1311-1316`） | 相同 | — | 已对齐 |
| 15 | Ctrl+U 回到上次光标 | `cursorUndo` 绑 Ctrl+Cmd+U（`vscode-main/src/vs/editor/contrib/cursorUndo/browser/cursorUndo.ts:128-140`） | `editor.cursorUndo` = `ctrl+u`（`crates/platform/src/workbench/commands.rs:1073-1081`） | 相同 | — | 已对齐 |
| 18 | 行内提示（inlay hint） | 默认开（`editor.inlayHints.enabled`='on'），有独立开关（`vscode-main/src/vs/editor/common/config/editorOptions.ts:3438,3442-3472`） | 有：向服务器要 `textDocument/inlayHint` 并解析绘制（`crates/platform/src/services/language/language_services.rs:41-92,94-113`；`crates/platform/src/editor/editor_view.rs:1183`） | 相同 | — | 已对齐，只差一个开关 |
| 23 | 平滑滚动 | 默认关（`smoothScrolling=false`）（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6950-6951`） | 也没有动画，直接跳（`crates/platform/src/app/editing.rs:1295-1298`） | 相同 | — | 已对齐 |
| 25 | 当前行高亮 | `renderLineHighlight` 默认 `'line'`，整行高亮（`vscode-main/src/vs/editor/common/config/editorOptions.ts:6812-6824`） | 有，整行一条淡底色（`crates/platform/src/editor/editor_view.rs:657-658,703-724`） | 相同 | — | 已对齐 |
| 29 | 当前行的行号 | 用 `editorLineNumber.activeForeground` 变色，不加粗（`vscode-main/src/vs/editor/common/core/editorColorRegistry.ts`） | 同样是变色不加粗（`crates/platform/src/editor/gutter.rs:202-208`） | 相同 | — | 已对齐 |

### 2.7 浮层 / 焦点 / Esc 层级（横切面）

**差距集中在焦点这一侧，不在浮层这一侧。** 浮层的开/关、Esc 关最上层、点外部关浮层
这些我们基本都有且行为接近；真正缺的是「这个浮层是从哪儿来的、关掉后回哪儿去」。

| # | 动作/场景 | VS Code 的行为 | 我们的行为 | 性质 | 频次 | 补法建议 |
|---|---|---|---|---|---|---|
| 3 | **对比视图（磁盘 vs 缓冲区）开着时按普通字符键** | 浮层内的输入框/视图吃掉按键，底层不接收 | `Modal::Compare` 在表里（`crates/platform/src/app/modal.rs:167-169`），但键盘闸门**只处理 Esc**（`crates/platform/src/app/window_events.rs:973-980`），其余键一路落到 `the_key_goes_to_the_text`（`:1199-1200`），而该函数**不检查** `a_modal_is_open()` → **字符被打进背后的文档** | 不同 | 每月 1–5 次 | 在 `the_key_goes_to_the_text` 开头加 `if self.a_modal_is_open() { return; }` |
| 8 | **浮层/面板关闭后焦点回到哪** | 记住来源并**还原到同一个元素**：quick input 记 `previousFocusElement` 并 `.focus()`（`vscode-main/src/vs/platform/quickinput/browser/quickInputController.ts:939-950`）；右键菜单记 `focusToReturn = getActiveElement()`（`vscode-main/src/vs/platform/contextview/browser/contextMenuHandler.ts:27,51`），`onHide` 时还原（`:146-159`） | `Overlay` 有 `restore_focus` 字段与 `OverlayEvent::RestoreFocus`（`crates/ui-kit/src/overlay.rs:59,205-207`），但 platform **从不设置**它（`crates/platform/src/app/window_events.rs:26-32,93-97,126-130` 建 overlay 时都留 `None`）；`FocusManager`/`push_scope`/`pop_scope`（`crates/ui-kit/src/focus.rs:148-189`）在整个 `crates/platform` 里**零引用**。实际「恢复」只是 `the_keyboard()` 的粗粒度推断（`crates/platform/src/app/window_events.rs:1682-1697`） | 缺失 | **每天 20–50 次** | 把 `FocusManager` 接进 platform：开浮层 `push_scope` 记焦点，关时 `pop_scope` 还原 |
| 13 | 模态浮层打开时底层能否收键盘 | 结构性阻断：quick input 打开时底层 `container.inert = true`（`vscode-main/src/vs/platform/quickinput/browser/quickInputController.ts:920-922`）；右键菜单渲染时插透明挡板挡鼠标（`vscode-main/src/vs/platform/contextview/browser/contextMenuHandler.ts:74`） | 指针层有 `Blocked(modal)`（`crates/ui-kit/src/overlay.rs:267-274`），但键盘层靠**顺序逐个询问**（`crates/platform/src/app/window_events.rs:888-897`）而非统一闸门 | 不同 | 每天 0–1 次 | 加统一闸门 `if self.a_modal_is_open() { return; }` |
| 1 | 浮层层级模型 | context view 是**单槽替换**：`show()` 若已有可见视图先 `hide`（`vscode-main/src/vs/base/browser/ui/contextview/contextview.ts:479-485`），服务只存一个 `openContextView`（`vscode-main/src/vs/platform/contextview/browser/contextViewService.ts:14,53-63`）；quick input 是**另一套独立 overlay**（`quickInputController.ts:920-922` 给底加 `inert`） | 两套并行系统：`the_modal()` 是一张**硬编码扁平优先级表**，28 个 Modal 类型按固定顺序取第一个非空（`crates/platform/src/app/modal.rs:112-201`），另有独立的 `OverlayManager`（`crates/ui-kit/src/overlay.rs:99-103`）只管 Esc 与指针 | 不同 | 每天 5–15 次 | 把 `the_modal()` 换成真正的栈（push/pop + 父指针），与 `OverlayManager` 合并 |
| 2 | 未保存提示框开着时的焦点环 | 模态打开时底层编辑器失去焦点，浮层自己是焦点 | `Prompt` **不在** `Modal` 枚举里（`crates/platform/src/app/modal.rs:16-77` 无 `Prompt` 变体），`the_modal()` 返回 `None` → `a_modal_is_open()` 为假 → `workbench_focus_bounds` 仍把焦点环画在提示框**后面的编辑器**上（`crates/platform/src/app/window_events.rs:1682-1697`） | 不同 | 每天 0–1 次 | 给 `Modal` 加 `Prompt` 变体并纳入 `the_modal()` |
| 4 | quick pick 列表里按 Esc | 分层：列表**有选中**时 Esc 只清选中并 `stopPropagation`（`vscode-main/src/vs/base/browser/ui/list/listWidget.ts:426-434`），没有选中才冒泡到关闭整个控件（`vscode-main/src/vs/workbench/browser/actions/quickAccessActions.ts:31-40`） | 命令面板 Esc 直接 `PaletteCommand::Close`（`crates/platform/src/ui/command_ui.rs:387`），快速打开 Esc 直接 `Command::Close`（`:1295`）；面板也不支持多选（`:935-941`） | 不同 | 每天 0–3 次 | 给面板加「已选中项」层，Esc 先清选中再关 |
| 5 | 命令面板与快速打开是不是同一个控件 | **同一个** quick access 控件：命令面板 = `quickAccess.show(PREFIX)`（`vscode-main/src/vs/workbench/contrib/quickaccess/browser/commandsQuickAccess.ts:289`），即在同一个框里加 `>` 前缀 | **两个独立面板**：`search_state.palette` 与 `search_state.quick_open` 是两个字段（`crates/platform/src/app/core/mod.rs:1120-1121`），且快速打开自己还有 `>` 模式（`crates/platform/src/app/search/mod.rs:608-624`） | **多余** | 每天 2–6 次 | 合并成一个控件，用 `>` 前缀切模式 |
| 9 | 焦点环与 hover 怎么区分 | 焦点是**被聚焦控件**上的 1px 边框 `focusBorder`（`vscode-main/src/vs/platform/theme/common/colors/baseColors.ts:37-39`）；列表用**不同 token** 区分「键盘焦点」（`listFocusBackground`/`listFocusOutline`，`vscode-main/src/vs/platform/theme/common/colors/listColors.ts:17-27`）与「鼠标悬停」（`listInactiveFocusBackground`/`listHoverBackground`，`:57-67`） | 焦点环是**一块区域矩形**（tab_bar / sidebar / bottom_panel），模态打开时直接不画（`crates/platform/src/app/window_events.rs:1682-1697`）；菜单里键盘游标与鼠标 hover 共用同一个 `selected` 下标（`crates/platform/src/app/editing.rs:612-627`；`crates/ui-kit/src/menu_state.rs:120-155`），视觉上无法区分 | 不同 | 每天 30–100 次 | 区分 `keyboard_cursor` 与 `hover_index` 两个状态，绘制时用两套 token |
| 10 | 菜单打开后的键盘键集 | 菜单继承 `ActionBar`（`vscode-main/src/vs/base/browser/ui/menu/menu.ts:106`），支持 ↑↓、**Home/End** 首尾、**Tab** 移到下一项（不跳出菜单）、Esc 取消（`vscode-main/src/vs/base/browser/ui/actionbar/actionbar.ts:156-174`）；子菜单用 **→/Enter** 打开，关闭子菜单时焦点回父菜单（`menu.ts:820-823,843-845`） | 只处理 Esc/↑/↓/Enter，其余键被 `_ =>` 吞掉（`crates/platform/src/app/editing.rs:612-627`）；无 Home/End、无 Tab、无左右键子菜单（全仓无 submenu 实现） | 缺失 | 每天 2–5 次 | 补 Home/End/Tab，并给菜单加子菜单状态 |
| 11 | Tab 在浮层里往哪走 | 查找框：Tab → 切到「区分大小写」开关（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:905-913,945-955`）；quick pick 列表：Tab → 移到列表项内下一个可聚焦元素（`vscode-main/src/vs/base/browser/ui/list/listWidget.ts:627-676`）；菜单：Tab → 下一项 | 查找栏 Tab = `find.toggle_field()`，在查找/替换两个字段间切换（`crates/platform/src/app/search/mod.rs:181`）；命令面板、快速打开、菜单**都没有 Tab 分支**（`crates/platform/src/ui/command_ui.rs:386-415,1288-1312`；`crates/platform/src/app/editing.rs:612-627`），Tab 被静默吞掉；`crates/ui-kit` 全库无 `NamedKey::Tab` 处理 | 不同 | 每天 5–15 次 | 查找栏 Tab 改成切到「区分大小写」开关；面板/菜单补 Tab |
| 12 | 窗口失去焦点时浮层还在不在 | quick input 失焦即隐藏（`vscode-main/src/vs/platform/quickinput/browser/quickInputController.ts:373-378`；`focusTracker` 实现在 `vscode-main/src/vs/base/browser/dom.ts:1440-1510`）；右键菜单同样在窗口 blur 时隐藏（`vscode-main/src/vs/platform/contextview/browser/contextMenuHandler.ts:107`） | `UiEvent::FocusLost` 只释放指针捕获，**不关任何浮层**（`crates/platform/src/ui/runtime.rs:44-47`；`crates/platform/src/app/window_events.rs:448-450`） | 缺失 | 每天 0–2 次 | `FocusLost` 时关掉所有 transient 浮层 |
| 6 | 查找框里按 Esc | 直接关闭查找组件并把焦点交回编辑器：`CloseFindWidgetCommand` 绑 Escape（`vscode-main/src/vs/editor/contrib/find/browser/findController.ts:1071-1081`）→ `closeFindWidget()` → `this._editor.focus()`（`:246-252`）；查找输入框自身**不拦** Esc（`vscode-main/src/vs/editor/contrib/find/browser/findWidget.ts:893-930`） | Esc 关闭查找栏（`crates/platform/src/app/search/mod.rs:163-166`），`self.find` 置空后 `the_keyboard()` 回到 `Keyboard::Text`（`crates/platform/src/app/modal.rs:239-255`） | 相同 | — | 已对齐。**注意**：VS Code 查找框的 Esc **没有**「先清空再关闭」这一层，是一次关掉——两边一致 |
| 7 | 设置页搜索框里按 Esc | 只清搜索结果，不关页面：`SETTINGS_EDITOR_COMMAND_CLEAR_SEARCH_RESULTS` 绑 Escape 且 `when: CONTEXT_SETTINGS_SEARCH_FOCUS`（`vscode-main/src/vs/workbench/contrib/preferences/browser/preferences.contribution.ts:623-641`） | `page.clear_search()`（`crates/platform/src/app/settings/mod.rs:923-924`） | 相同 | — | 已对齐 |

> **一处死代码**：`FocusManager`、`push_scope`、`pop_scope`（`crates/ui-kit/src/focus.rs:148-189`）
> 与 `Overlay::restore_focus`（`crates/ui-kit/src/overlay.rs:59`）都写好了，
> 却在 `crates/platform` 里**零引用**。差距清单若把这些标为「已补」，
> 建议在清单里区分「有模块」与「已接入」。

---

## 三、优先级重排

### 排序判据

1. **正确性优先**：会做错事、显示错的值、或**静默失真**（不报错、让人以为自己做对了）
   ——这一档与频次无关，放最前。
2. **频次 × 感知强度**：用户一天碰几次 × 看不看得见。碰一次就看见的排前面。
3. **改动成本**：一个切片能做完的优先；一次能消掉一类差异的优先于逐条补。
4. **结构优先于条目**：能一次性让行为归一的改动，优先于在每处各打一个补丁。

### P0 · 正确性（会做错事，先修）

**修复状态：6 条全部已修（2026-12-15），每条都补了单元测试。**
下面这张表记的是**修复前**的证据。

| 编号 | 问题 | 怎么修的 | 修在哪 |
|---|---|---|---|
| P0-1 | **对比视图（磁盘 vs 缓冲区）开着时，打字会写进背后的文档** | 加统一键盘闸门：`the_key_goes_to_the_text` 开头问 `the_text_may_receive_the_key()`，有面板开着时文档不再收键。其余 27 种模态的键本来就在上游被接管，闸门对它们是空操作 | `crates/platform/src/app/modal.rs`（`the_text_may_receive_the_key`）、`crates/platform/src/app/window_events.rs`（闸门） |
| P0-2 | **命令面板回车静默执行看不见的命令** | 给列表加滚动视口：ui-kit 的 `CommandPalette` 增加 `visible_rows` / `first_visible`，`move_cursor` 调 `reveal()` 让窗口跟随光标；平台层只画窗口内的行，高亮用窗口内序号，点击位置换算回全局下标。**外加一道兜底：Enter 拒绝执行窗口外的命令** | `crates/ui-kit/src/command_palette.rs`、`crates/ui-kit/src/picker.rs`（`visible_window`）、`crates/platform/src/ui/command_ui.rs` |
| P0-3 | **查找框里 Ctrl+V 粘贴进文档正文** | 查找栏在命令派发**之前**被问一次（`the_find_bar_takes_the_key_first`），Ctrl+V 由查找栏吃掉，剪贴板文字进查询框。有别的模态同时开着时仍让模态优先 | `crates/platform/src/app/search/mod.rs`、`crates/platform/src/app/window_events.rs` |
| P0-4 | **查找栏的「替换当前」有实现、无入口** | 替换字段里按回车即替换当前匹配（VS Code 的做法，`findController.ts:1164-1173`）。替换后 `FindBar::search` 重跑，光标自然落到下一处，「改一处→看一处→改下一处」的循环接通 | `crates/platform/src/app/search/mod.rs` |
| P0-5 | **`MM` 文件只显示已暂存那一半；冲突文件被算成已暂存** | 数据层把 porcelain 的两个字母读成两半：`MM` → **两条**记录（暂存 + 未暂存）；unmerged（`U`/`AA`/`DD`）→ 独立的冲突记录且 `staged = false`。面板改成三组：暂存的更改 / 更改 / 冲突。`parse_status` 抽成纯函数，不装 git 也能测 | `crates/workspace/src/git.rs`、`crates/platform/src/app/chrome.rs` |
| P0-6 | **保存文件后源代码管理侧边栏不刷新** | 侧边栏改成按「文件的修改时间晚于上次读 git 的时刻」判断是否过期，过期就安静地重读一次（不覆盖保存提示、不切走侧边栏）。每秒最多读一次，时钟偏移的未来时间忽略 | `crates/platform/src/app/git/mod.rs`（`refresh_the_source_control_when_a_file_was_written`，由每帧的 `pump_git_panel_load` 驱动） |

**验证**：`cargo test -p mobius-ui` 166 通过 · `cargo test -p mobius-workspace` 235 通过 ·
`cargo test -p mobius-platform` 1879 通过 1 失败 1 忽略 ·
`cargo clippy -p mobius-ui -p mobius-workspace -p mobius-platform --all-targets` 零警告。

> 那 1 条失败是 `settings_ui::settings::tests::the_search_box_can_be_emptied`：
> 它把设置项数量写死成 36，而另一个并发改动加了两项设置，变成 38。
> 与本次修复无关（本次没有动设置界面），归另一个会话。

| # | 问题 | 证据 | 后果 |
|---|---|---|---|
| 1 | **对比视图（磁盘 vs 缓冲区）开着时，打字会写进背后的文档** | `crates/platform/src/app/modal.rs:167-169`（`Modal::Compare` 在表里）；`crates/platform/src/app/window_events.rs:973-980`（键盘闸门**只处理 Esc**）；`:1199-1200`（`the_key_goes_to_the_text` **不检查** `a_modal_is_open()`） | 外部改文件后打开对比，手滑打字 → **字符被写进用户文件**。这是本次审计里唯一会直接损坏文件的一类 |
| 2 | **命令面板列表只画 10 行，光标却在全部结果里循环** → 回车静默执行一条看不见的命令 | `crates/ui-kit/src/picker.rs:4,21-22`（`MAX_VISIBLE_ROWS = 10`）、`crates/ui-kit/src/command_palette.rs:166-180`（对全部 `matches` 取模循环）、`crates/platform/src/ui/command_ui.rs:580`（`rows.iter().take(VISIBLE)`）、`:325-326`（`selected()` 取原始光标）、`:388-399`（Enter → `choose(selected)` → 执行 `matches[index]`） | 默认注册 173 条命令（`crates/platform/src/workbench/commands.rs:594-613`），空查询即溢出。**按 11 次 ↓ 再回车，会执行一条屏幕上没有任何高亮的命令** |
| 3 | **查找框开着时 Ctrl+V 粘贴进文档正文** | `crates/platform/src/workbench/commands.rs:1065`（`editor.paste` = `ctrl+v`，`When::Always`）；`crates/platform/src/app/window_events.rs:1135`（命令派发）早于 `:1185`（`handle_find_bar_key`）；`crates/platform/src/app/editing.rs:2462-2492`（写进编辑器） | 「复制一个词 → Ctrl+F → Ctrl+V」是标准动作，现在会把词粘进文档而不是查找框 |
| 4 | **查找栏的「替换当前」有实现、无入口** | `crates/platform/src/editor/find.rs:250-261,402`（`replace_current` 存在，唯一调用点是自己的单测）；`app/commands.rs`、`app/window_events.rs`、`workbench/commands.rs`、`app/search/mod.rs`、`ui/search.rs`、`app/editing.rs` 逐文件单路径检索均无命中 | 「改一处 → 看一处 → 再改下一处」这个基本循环断了，只能一次全改或手动改 |
| 5 | **一个文件同时有暂存和未暂存改动时，未暂存的那半在面板里看不见** | `crates/workspace/src/git.rs:263-274`（porcelain 的两个字母被压成一个 `MM` → `M`, staged=true）；`crates/platform/src/app/chrome.rs:602-607`（按 `entry.staged` 二分，只出现在「暂存的更改」） | 用户以为改动已全部暂存 → **错误提交** |
| 6 | **冲突文件被算成「已暂存」，混进暂存分组；保存文件后源代码管理侧边栏不刷新** | `crates/workspace/src/git.rs:263-274`（`UU` → state=`U`, staged=true）、`:42`（只在标签写「冲突」）；`crates/platform/src/app/layout/mod.rs:179-183`、`app/session/mod.rs:678-681`、`app/git/mod.rs:622-628`（只在切页/开工程/自己操作后重读） | 冲突被悄悄提交；保存后侧边栏显示旧状态 → **基于过期信息提交** |

### P1 · 高频体感（每天都在眼前）

| # | 问题 | 证据 | 为什么排这里 |
|---|---|---|---|
| 6 | **查找时不动光标、不选区、不滚动** | `crates/platform/src/editor/find.rs:149-155,200-225`（只更新匹配列表与高亮）；`crates/platform/src/app/core/tests.rs:46-54`（只断言 `current_index` 变化） | VS Code 每敲一个字就跳到并选中匹配（`findModel.ts:234-236,255-265`）。我们的体感是「编辑器在闪，但没把我带过去」。**一处改动覆盖三条**（查找、Enter 下一个、当前匹配高亮） |
| 7 | **补全不自动弹出** | `crates/platform/src/app/language/mod.rs:2682-2695,1140-1143`（只有服务器声明的触发字符才弹） | VS Code 打字就弹（`suggestModel.ts:395-398`，10ms 去抖）。**一天 100–500 次**的期望落空 |
| 8 | **Ctrl+P 与 Ctrl+Shift+P 是两个面板**（整窗铺底那条已于 2026-12-16 修掉） | `crates/platform/src/app/panels.rs:892-913` 与 `app/session/mod.rs:903-908`（两个独立模型） | VS Code 是**一个** quick input widget，前缀只是输入框里的一个字（`quickAccess.ts:214-228`）。这一个结构差异同时造成外观、焦点归属、Esc 层级三类问题，**合并它比逐条修划算** |
| 9 | **命令面板排序把匹配质量放在 MRU 之上** | `crates/ui-kit/src/command_palette.rs:153-162,267-283`（先按 `fuzzy_score`，MRU 只在同分时当次级键） | VS Code 是命中集合内按 MRU 排（`commandsQuickAccess.ts:147-175`）。体感是「常用的命令被一条更字面匹配但没用过的挤下去」 |
| 10 | **设置页数字控件不可键入** | `crates/platform/src/ui/settings_ui.rs:2158-2186`（只读文本框）；`crates/platform/src/app/settings/mod.rs:915-924`（只能 ←/→）、`:1525-1531`（点击无反应）；`settings_ui.rs:1460-1483`（`begin_editing` 只允许 Text/Secret） | 改字号/缩进是设置页最高频动作，现在一次改动要按十次方向键 |
| 11 | **快速打开缺命中高亮、文件图标、描述列只画目录、最近打开不置顶** | **部分完成（2026-12-16）**：文件模式已接 `QuickPickState`，最近打开独立分组且查询时仍置顶，文件名返回 UTF-8 匹配区间并高亮，同名文件用父目录 description 区分；尚缺文件类型图标（`crates/platform/src/ui/command_ui.rs`） | 每天 20–50 次开文件，每次都在眼前。剩余工作已收敛为文件类型图标，不再需要维护第二套过滤/选择状态 |
| 12 | **Git 面板用中文词代替 git 字母，颜色只按「暂存与否」两分；资源管理器角标只有一种颜色** | `crates/workspace/src/git.rs:30-51`（`GitEntry::label()` 返回中文词）；`crates/platform/src/services/source_control/git.rs:850-854`；`crates/platform/src/ui/workbench_chrome.rs:1759-1766` | 资源管理器里用的是正确的 M/A/U/`!` 字母，SCM 面板里却换成中文——**同一处产品自相矛盾**，改动量小但每天被看见几十次 |
| 13 | **浮层关闭后焦点不回到来源处** | `crates/ui-kit/src/focus.rs:148-189`（`FocusManager`/`push_scope`/`pop_scope`）与 `crates/ui-kit/src/overlay.rs:59,205-207`（`Overlay::restore_focus`、`OverlayEvent::RestoreFocus`）**都写好了，但 `crates/platform` 里零引用**；platform 建 overlay 时一律留 `None`（`crates/platform/src/app/window_events.rs:26-32,93-97,126-130`），实际「恢复」只是 `the_keyboard()` 的区域级推断（`:1682-1697`） | **成本最低的一条，建议第一个做**：`FocusManager` 现成可用，开浮层 `push_scope` 记焦点、关时 `pop_scope` 还原。一次改动消掉「关掉浮层后焦点跳回编辑器/侧栏而不是我刚点的地方」这类每天 20–50 次的别扭感 |

### P2 · 行为补齐（VS Code 有明确参照，我们没有）

按面分批，一次一批：

- **查找替换**：查找框做成真输入框——接管 Ctrl+V 与方向键（`crates/platform/src/frame.rs:2143-2206` 是画出来的假光标）；
  补「只在选区中查找」Alt+L；`$1` 反向引用（搜索面板已支持，编辑器查找栏是字面替换）；
  关闭后保留 query 与三个开关（`crates/platform/src/app/search/mod.rs:163-166` 全清零）；
  大小写折叠改成 Unicode（编辑器只折 ASCII、面板折 Unicode，同一产品两套语义）。
- **设置**：`@modified` 前缀、枚举值匹配、结果计数与空结果提示、齿轮菜单（重置/复制 ID/复制 JSON）、
  作用域切换时按 target 重算或补「在别处改过」标记、编号类设置项搬进 i18n。
- **命令面板**：命中字符高亮、分组分隔线、空结果提示、PageUp/PageDown/Ctrl+Home/Ctrl+End、
  行尾齿轮、不可用命令不列出、关面板时还原焦点（`crates/platform/src/app/panels.rs:897` 清了终端焦点但不还原）。
- **快速打开**：`path:line:col` 范围查询（现在 "main.rs:10" 直接空结果）、`:` 模式改成单条摘要 + 实时预览并装饰目标行、
  `@` 模式改用模糊打分并支持 `@:kind`、Ctrl+Enter 后台接受。
- **Git**：丢弃能力（现在整个产品没有 `git clean`）+ 强制模态确认、行内 hover 按钮 + 多选批量、
  行号槽「暂存这一处」按钮、点文件开 diff 视图（现在打开原文件，删除的文件点了没反应）、
  状态栏分支可点 + ahead/behind、提交框常驻 + Ctrl+Enter、暂存区为空时的模态询问、
  「初始化仓库」入口、全屏面板与侧边栏的键位统一。
- **编辑器内**：hover 走 markdown（复用 `crates/ui/src/document_preview.rs:10` 已有的 `pulldown_cmark`）+ 动作链接、
  正文竖滚动条、`scrollBeyondLastLine`、Home 到首个非空白、缩进参考线跟随 tabSize 并高亮活动层、
  光标形状/次级光标取色/光标闪烁样式、匹配括号按 `'always'` 语义、空格渲染、滚轮灵敏度。

### P3 · 结构收敛（让行为归一，而不是每处另写）

- **按价值接入 28 个真零引用模块，而不是把“零引用”当成同一优先级**。统计严格解析
  `use mobius_ui::<模块>` 与分组导入；`measure` 经 `crates/ui/src/lib.rs` 的 item 级再导出接入，
  `text_field` 也已有使用者，均不计入真零引用。两边并行仍意味着同一类交互有两套实现，
  但迁移顺序必须按能否消掉已知差异排序。
- **第一梯队：`focus`、`text_input`、`quick_pick_state`、`list_state`**。它们分别对应焦点还原、
  三个输入面的统一几何与编辑语义、快速选择的分组/描述/MRU，以及浮层列表可见光标。
  **`focus` 先接，`text_input` 紧随其后**；前者先建立控件级归属，后者再统一输入路由。
  **✅ `focus` 已于 2026-12-16 接入**：命令面板、快速打开和查找栏共用每窗口的
  `FocusManager` scope 栈，关闭、执行或点外部时恢复打开前的终端、控制台、资源管理器、
  活动栏、Agent 输入或文档焦点。
  **✅ `text_input` 已于 2026-12-16 接入首个闭环**：三个输入面共用 `TextInputLayout`
  计算裁剪、水平滚动与光标几何；查找栏的 query/replacement 改用 `TextFieldState`，支持
  中间插入、选区替换、Home/End、方向键、按词移动、Delete 与 Ctrl+A，不再是只能在行尾
  追加和退格的“假输入框”。设置页文本框仍留在后续迁移范围。
  **✅ `quick_pick_state` 已于 2026-12-16 接入文件模式**：统一文件过滤、分组、选择与异步
  刷新恢复；最近打开在有查询时仍置顶，匹配区间进入绘制层，description 只显示父目录以
  区分同名文件。`>` 模式继续使用命令面板专用模型；`:` / `@` 保留各自的过滤规则。
  **✅ `list_state` 已于 2026-12-16 接入浮层列表闭环**：`:` 行号和 `@` 符号模式改用稳定
  item identity 的单选列表状态，过滤后保留仍存在的选择、首尾循环，并与文件模式及命令面板
  已有的可见窗口逻辑共同保证高亮项不会落到绘制窗口之外。
- **优先接 `tooltip` / `hover_overlay`**：整条提示通道在运行路径里**完全不存在**
  （全仓库 `tooltip` 仅 2 处命中，都在 `crates/platform/src/app/tests.rs` 的 `tooltip: None` 默认值里）。
  而 ui-kit 侧模型已经齐了——`TooltipLayout` 带箭头与方位（`crates/ui-kit/src/tooltip.rs`）、
  `HoverOverlayState` 带延迟、安全转场与子菜单安全三角（`crates/ui-kit/src/hover_overlay.rs`）。
  Git 角标 hover、命令面板齿轮、查找框说明都依赖它。
  **✅ 已于 2026-12-16 接通**，通道、绘制与第一个使用者（活动栏）都落地了，
  见[第五节](#五提示通道tooltip已接通--2026-12-16)；剩下的是"再接几个使用者"。
- **接 `text_field` / `text_input`**：查找框、设置页文本框、命令面板输入框共用一个真输入框模型，
  一次解决 Ctrl+V、方向键、假光标三类问题。
- **接 `notification` / `toast_stack`**：现在 `crates/platform/src/ui/toast.rs` 自带 `Toast`/`Toasts`/`ToastBox`，
  与 ui-kit 的 `notification`/`toast_stack` 并存。
  **✅ 已于 2026-12-16 接入**：通知去重、可见队列、历史、未读数、超时、勿扰模式、通知中心
  选择与单条删除统一由 `NotificationState` 管理；平台只保留主题绘制和命令按钮适配，角落堆叠与
  命中几何改用 `ToastStackLayout`。
- **接 `context_menu` / `drag_drop` / `accessibility` / `clipboard` / `menu_state` / `badge`**：
  这几处平台已经自己写了一套（见第一节 B 类），接组件层的收益是让同一类行为只有一处定义。
  **✅ 这一组已于 2026-12-16 接入运行路径**：菜单栏、编辑器、Explorer 与标签页右键菜单
  都由 `context_menu` 生成可见/可用条目，再交给 `menu_state` 导航；Explorer 拖放经过
  `DragDropState` 的目标与效果协商；系统剪贴板操作同步 `ClipboardState`；平台无障碍角色
  显式映射到 ui-kit 语义角色；活动栏角标使用 `BadgeLayout`；面包屑截断使用
  `BreadcrumbLayout`；平台具体色槽通过 `ThemeTokens` 暴露语义颜色。
  Explorer 的稳定 identity、过滤、选择/范围锚点与键盘游标由 `TreeState` 持有；标签页旧有的
  `pinned_tabs`、`preview_tabs`、`recent_tabs` 已删除，预览、固定、脏状态与 MRU 以 `TabState`
  为唯一状态源。`tabs::TabStripLayout` 原本就已被编辑器标签条用于绘制、命中、关闭
  和插入位置，初版“零引用”结论在这一项上已过时。平台仍保留文件操作、文档/pane 所有权及
  系统适配，这些是业务组合而不是重复的通用组件。
  Explorer 与标签页菜单原有的本地业务动作枚举也已删除；指针命中与键盘确认统一返回命令 ID，
  平台执行层只负责把命令 ID 分派到文件、标签和会话业务。
- **架构上这条路是通的**：ui-kit 位于 `crates/ui` 之下、只依赖 `text`，
  `platform -> ui -> ui-kit` 已在依赖图里（`docs/ARCHITECTURE.md:29`），
  `crates/ui/src/lib.rs:15` 已经在再导出全部模块。接组件不需要新的依赖方向。
- **暂不接 `dock` / `multi_split` / `virtual_tree`**：前两项会重做现有 `Groups` +
  `split_ratios` 布局，后者需要先明确 Explorer 虚拟化边界，均不是当前差异的最短路径。

### 一条横向结论

**命令面板、快速打开、查找这三面共用同一条「输入 → 浮层 → 焦点」链路，
而差距恰好整整齐齐落在这条链路上**：假输入框、整窗铺底、光标越界、Esc 层级、
焦点不还原、列表不滚动，都是同一条链路的症状。
所以**先修这条链路，比逐个面补更划算**——一次改动能同时消掉三四个面上的差异。

### 对差距清单的三点修正

1. `docs/VSCODE_PARITY_GAPS.md:354` 写「**这份清单里没有剩下的事了**」。
   就本次审的 7 个面而言，共 **158 条**差异条目属于清单查不出来的类型
   （「有实现但行为不等价」或「完全没做」），而清单的判据是功能存在性，
   静态检索本来就查不出这类差异。清单应补一层判据：**同一个动作在两边是不是同一串结果**。
   分面分布：命令面板 21 · 设置 26 · 快速打开 20 · 查找替换 28 · Git 面板 20 ·
   编辑器内交互 30 · 浮层与焦点 13。
2. 清单 `:703` 说「VS Code 是在每个文件下面把几处改动直接摊开，每一处旁边有个按钮」——
   **不准确**。VS Code 的树只到文件一级，改动细节在点文件后打开的 diff 编辑器里摊开
   （`vscode-main/src/vs/workbench/contrib/scm/browser/scmViewPane.ts:531-587,629-717`；
   `vscode-main/extensions/git/package.json:2877-2883`）。两侧都摊开，位置不同。
3. 清单 `:624-645` 记的 8 条命令面板取舍是准确的，但那份记录被写在文末
   「这次是怎么做的」里，读者很容易当成「已知且接受」。实际它们是**行为分叉的清单**，
   不是设计说明——尤其 #3（排序把匹配质量放在 MRU 之上）与 #9（所有跑过的命令都进 MRU）
   这两条，改起来成本很低，收益是每天都感觉得到。

---

## 四、这份审计不能回答什么

- **视觉与手感需要真机走查**。像素级差异（行高、图标基线、焦点环形态、阴影）
  无法从源码判定，只能靠窗口实测。[工作台体验路线图](WORKBENCH_UX_ROADMAP.md)
  已经写明「视觉、焦点与响应速度需要窗口实测」。
- **性能差距没有测**。本审计不写速度结论。
- **窗口级脚本的断言不等于行为等价**。脚本能验证「面板开没开」「颜色对不对」
  「按钮在不在那个坐标」，验证不了「排序规则一样」「Esc 层级一样」。

---

## 五、提示通道（tooltip）已接通 · 2026-12-16

P3 里排第一的那条（"优先接 `tooltip` / `hover_overlay`"）已经做完：
**提示通道在运行路径里从零到有**。这条通道此前整条不存在——
全仓库 `tooltip` 只有 2 处命中，都在 `crates/platform/src/app/layout/tests.rs` 的
`tooltip: None` 默认值里（那是个 LSP `DocumentLink` 的字段，与提示无关）。

### 5.1 通道长什么样

指针位置 → 命中测试 → 延迟 → 气泡 → 收掉，五步各归其位：

| 步 | 归谁 | 落点 |
|---|---|---|
| 命中测试 | 应用层 | `crates/platform/src/app/hover.rs:36` `the_hover_targets` |
| 延迟与意图 | 组件层 `hover_overlay` | `crates/ui-kit/src/hover_overlay.rs` `HoverOverlayState` |
| 气泡摆位 | 组件层 `tooltip` | `crates/ui-kit/src/tooltip.rs` `TooltipLayout` |
| 状态与计时 | 平台层通道 | `crates/platform/src/ui/tooltip.rs:64` `TooltipChannel` |
| 绘制 | 平台层 | `crates/platform/src/ui/tooltip.rs:222` `draw`（画在 `PaintLayer::Overlay` 上） |

通道本身是**每窗口一份**，挂在 `WindowUiState` 里
（`crates/platform/src/ui/runtime.rs:35`）：提示属于那个窗口，
窗口换到前面时提示跟着走。

### 5.2 对齐了 VS Code 的哪几处

- **延迟 500 ms**。VS Code 的 `workbench.hover.delay` 在 Windows/Linux 上默认 500
  （`vscode-main/src/vs/workbench/browser/workbench.contribution.ts:782-789`），
  ui-kit 的 `HoverOverlayConfig::default().show_delay` 恰好也是 0.5 秒
  （`crates/ui-kit/src/hover_overlay.rs:25`）——两边本来就对得上，没有改。
- **摆在哪一边**。VS Code 的活动栏 hover 放在图标右边（侧栏在左时）
  （`vscode-main/src/vs/workbench/browser/parts/activitybar/activitybarPart.ts:276`），
  我们用 `TooltipPlacement::Right`，由 `TooltipLayout` 在放不下时翻到另一边。
- **文案结构**。VS Code 的活动栏标题是 `名字 (快捷键)`，角标说明用 ` - ` 追加
  （`vscode-main/src/vs/workbench/browser/parts/compositebarActions.ts:419-437`），
  角标自己的说法来自各贡献方（SCM 是 "N pending changes"
  `vscode-main/src/vs/workbench/contrib/scm/browser/activity.ts:135`）。
  我们照抄了这个结构：`源代码管理 - 3 个待提交的更改`
  （`crates/platform/src/app/hover.rs:80`）。
- **换目标就重新计时**。VS Code 的 `setupDelayedHover` 在鼠标移出旧目标时取消旧的、
  在新目标上重新开始计时（`vscode-main/src/vs/platform/hover/browser/hoverService.ts:679-684`）；
  我们同样处理，且**"同一处但文案变了"不重新计时**——否则角标数字一变气泡就闪。
- **按键即收**。VS Code 的活动栏 hover 带着 `hideOnKeyDown`
  （`vscode-main/src/vs/workbench/browser/parts/compositebarActions.ts:269-271`），
  按下键就收。我们照做，并且**收掉之后不会自己回来**：要等指针真的动了才重新计时
  （`crates/platform/src/ui/tooltip.rs:128` 的 `close` 与 `:150` 的 `update_at`）。
- **指针出窗即收**。此前仓库里**没有处理 `WindowEvent::CursorLeft`**，
  指针出窗后 `cursor` 停在原处。现在补上了
  （`crates/platform/src/app/window_events.rs:404`），出窗即收。

### 5.3 第一个使用者：活动栏

7 个活动（资源管理器 / 搜索 / 源代码管理 / 调试 / 扩展 / 问题 / AI 助手）的名字，
外加角标上那个数字说的是什么。这是一天里被扫过最多的那排图标。

### 5.4 还差什么

- **只有活动栏接进来了**。命令面板行尾齿轮、查找框说明、Git 面板各行的路径、
  标签页的完整路径都还没接——通道是通的，接一个是一个"一处产出一处目标"的活。
- **键位还没写进提示里**。VS Code 是 `资源管理器 (Ctrl+Shift+E)`；仓库里没有
  每个活动各自的命令 id（`crates/platform/src/workbench/commands.rs` 只有
  `view.activityBar` 这类粗粒度命令），要写得先补命令表。
- **气泡是圆角矩形，没有阴影**。渲染器只有矩形与图片两种图元
  （`crates/render/src/scene.rs:215-281`），没有多边形。
- **模态或整屏面板打开时不出提示**（`crates/platform/src/app/hover.rs:15` 的
  `the_tip_under_the_pointer`）。这是保守做法：VS Code 的 quick input 打开时
  自己的 hover 反而是常驻的
  （`vscode-main/src/vs/platform/quickinput/browser/quickInput.ts:1387` 把
  `hideOnKeyDown` 设成了 false），我们把整个模态期间都关掉了。
- **窗口级验收没跑**。本轮只跑了单元测试（`mobius-platform` 1907 通过 / 0 失败；
  剪贴板那几条在本机飘，与本次改动无关）；气泡的实际长相要等窗口实测。
