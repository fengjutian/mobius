# 与 VS Code 的交互细节对齐审计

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

**零引用 39 个**：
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

对这 39 个零引用模块逐个做**二次核实**（按行为关键词而不是类型名——类型名对不上
不代表功能缺失），结论分成两类。**这一点修正了「各处自己另写一套」的笼统说法：
实际是两类并存。**

### A 类：平台压根没有这个概念——组件层是「未来件」

| ui-kit 模块 | platform 运行路径命中 | 说明 |
|---|---|---|
| `tooltip` / `hover_overlay` | **0** | 全仓库 `tooltip` 仅 2 处命中，都在 `app/tests.rs` 的 `tooltip: None` 默认值里。运行时没有任何提示气泡 |
| `animation` | **0** | 没有动画/缓动 |
| `dock` `grid` `virtual_tree` `multi_split` | **0** | 这些布局概念在平台侧不存在 |
| `tab_state` `tree_state` `list_state` `table_state` `quick_pick_state` | **0** | 平台用别的方式管理这些状态 |
| `toolbar` | 5 处，全是 `accessibility.rs` 里的角色枚举与一条注释 | 没有工具栏控件 |
| `progress` | 3 处 | 无进度条控件 |

**`tooltip` 整条线缺失最值得注意**：VS Code 里 tooltip 是高频反馈通道（悬停看
文档、悬停看 Git 角标说明、悬停看截断内容），我们这一层是空的。

### B 类：平台自己另写了一套——绕开了组件层

| 能力 | 平台自己的实现 | ui-kit 里被绕开的模块 |
|---|---|---|
| 右键菜单 | `app/window_events.rs` 的 `press_editor_context_menu` / `press_tab_context_menu` / `sync_context_menu_overlays` | `context_menu` |
| 拖放 | 38 处命中，分布在 `app/explorer/mod.rs`、`services/terminal/`、`ui/workbench_chrome.rs` | `drag_drop` |
| 消息通知 | `ui/toast.rs` 自有 `Toast` / `Toasts` / `ToastBox` | `notification` / `toast_stack` |
| 无障碍 | `crates/platform/src/accessibility.rs`（62 处命中） | `accessibility` |
| 剪贴板 | `services/clipboard.rs`（104 处命中） | `clipboard` |
| Git 角标 | `ui/workbench_chrome.rs` 41 处自绘 | `badge` |
| 菜单 | `ui/menu_ui.rs`（71 KB）+ 自有 `MenuState` | `menu_state` |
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

## 三、优先级重排

> 待填。

---

## 四、这份审计不能回答什么

- **视觉与手感需要真机走查**。像素级差异（行高、图标基线、焦点环形态、阴影）
  无法从源码判定，只能靠窗口实测。[工作台体验路线图](WORKBENCH_UX_ROADMAP.md)
  已经写明「视觉、焦点与响应速度需要窗口实测」。
- **性能差距没有测**。本审计不写速度结论。
- **窗口级脚本的断言不等于行为等价**。脚本能验证「面板开没开」「颜色对不对」
  「按钮在不在那个坐标」，验证不了「排序规则一样」「Esc 层级一样」。
