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

逐模块核对 `crates/platform`、`crates/workbench`、`crates/agent-ui` 的**真实引用**：

**已接入运行路径 16 个**：
`anchored_popup` `command` `command_palette` `focus` `list` `overlay` `picker`
`popup_menu` `scroll_view` `select` `single_line` `split_pane` `tabs` `theme`
`tree` `variable_list`

**未接入 35 个**：
`accessibility` `action` `animation` `badge` `breadcrumb` `button` `clipboard`
`context_menu` `dialog` `dock` `drag_drop` `form` `form_controls` `grid`
`hover_overlay` `interaction` `keybinding_editor` `list_state` `measure`
`menu_state` `multi_split` `notification` `progress` `quick_pick`
`quick_pick_state` `tab_state` `table` `table_state` `text_field` `text_input`
`toast_stack` `toolbar` `tooltip` `tree_state` `virtual_tree`

对这 35 个逐个做**二次核实**（按行为关键词而不是类型名——类型名对不上不代表功能缺失），
结论分成两类。**这一点修正了「各处自己另写一套」的笼统说法：实际是两类并存。**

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

> 待填：命令面板 / 快速打开 / 查找替换 / 设置 / Git 面板 / 编辑器内交互 / 浮层与焦点。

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
