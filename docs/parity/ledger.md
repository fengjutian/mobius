# 一致性台账（parity ledger）

这份台账是「本编辑器与 VS Code 的行为/体验差距」的**唯一状态来源**。原来分散在三处的清单在这里合并成一张表：

- [实现差距清单](../VSCODE_PARITY_GAPS.md)：功能存在性的历史差距（第 0～28 批，已全部关闭）；
- [交互细节对齐审计](../DETAIL_PARITY_AUDIT.md)：同一动作两边结果是否一致（P0 已修，P1/P2/P3 仍有开放项）；
- [工作台体验对比](../WORKBENCH_UX_ROADMAP.md)：需要真窗口走查的验收项。

三份文档继续保留**证据、补法和取舍**，不再单独维护状态；状态只改这张表。

## 状态

| 状态 | 意思 |
|---|---|
| `verified` | 有能失败的最窄检查，且通过；没有开放缺口 |
| `partial` | 一部分已经落地，但缺口列还有没结束的事 |
| `open` | 没做，或者只有审计结论没有实现 |
| `deferred` | 明确暂缓，等前置条件 |
| `n/a` | 对本项目不适用（定位或架构上不需要） |
| `removed` | 产品决定不做 |

## 怎么维护

- 一行一个可验收的缺口或一组同源缺口；编号只增不改。
- 关闭时：把状态改成 `verified`，缺口列写 `—`，检查列填**最窄**的能失败的检查命令
  （通常是 `cargo test -p <包> <过滤器>` 或 `pwsh -File tools/<检查>.ps1`）。
- 「来源」列必须是仓库里存在的文件路径（放反引号里）。
- 改完跑：

  ```powershell
  pwsh -File tools/parity-ledger-check.ps1
  pwsh -File tools/parity-readme-coverage.ps1
  ```

  README 的覆盖率数字由第二个脚本写入，不要手改。

## 工作

<!-- ledger:work -->

| 编号 | 区域 | 状态 | 开放缺口 | 最窄检查 | 来源 |
|---|---|---|---|---|---|
| PAR-001 | 命令面板 | verified | — | `cargo test -p mobius-editor-ui the_picked_command_is_always_on_the_screen` | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-002 | 查找栏 | verified | — | `cargo test -p mobius-platform the_find_bar_takes_the_keys_while_it_is_open` | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-003 | 浮层焦点 | verified | — | `cargo test -p mobius-platform closing_the_command_palette_restores_terminal_focus`; `cargo test -p mobius-platform closing_the_find_bar_restores_agent_input_focus` | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-004 | 查找替换 | open | 查找时不把光标/选区/滚动带到当前匹配；只能看高亮，不能「每敲一个字就跳过去」 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-005 | 编辑器补全 | open | 补全不自动弹出，只有服务器声明的触发字符才弹 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-006 | 命令面板与快速打开 | open | Ctrl+P 与 Ctrl+Shift+P 仍是两个独立面板模型，未统一成一个 quick input | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-007 | 命令面板 | open | 排序把匹配质量放在 MRU 之上，常用命令会被更字面匹配但没用过的挤下去 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-008 | 设置 | open | 数字控件不可键入，改字号/缩进只能按方向键 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-009 | 快速打开 | open | 快速打开仍缺文件类型图标（最近使用置顶、匹配高亮、父目录消歧已完成） | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-010 | 源代码管理 | open | 面板用中文词代替 git 字母，颜色只按暂存与否两分；与资源管理器角标不一致 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-011 | 查找替换（P2） | open | 查找框假光标、Alt+L 只在选区查找、`$1` 反向引用、关闭后保留 query 与开关、大小写折叠 Unicode 化 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-012 | 设置（P2） | open | `@modified` 前缀、枚举值匹配、结果计数与空结果提示、齿轮菜单、作用域重算或「在别处改过」标记、编号类设置进 i18n | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-013 | 命令面板（P2） | open | 命中高亮、分组分隔线、空结果提示、翻页键、行尾齿轮、不可用命令不列出、关闭时还原焦点 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-014 | 快速打开（P2） | open | `path:line:col` 范围查询、`:` 模式摘要与实时预览、`@` 模式模糊打分与 `@:kind`、Ctrl+Enter 后台接受 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-015 | 源代码管理（P2） | open | 丢弃能力与强制确认、行内 hover 按钮与多选批量、行号槽暂存、点文件开 diff、状态栏分支与 ahead/behind、提交框常驻、初始化仓库入口、键位统一 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-016 | 编辑器内（P2） | open | hover 走 markdown 与动作链接、正文竖滚动条、`scrollBeyondLastLine`、Home 到首个非空白、缩进参考线跟随 tabSize、光标样式、括号 `'always'` 语义、空格渲染、滚轮灵敏度 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-017 | 设置页输入框 | open | 设置页文本框尚未迁移到 ui-kit 的 `TextInputLayout`/`TextFieldState` | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-018 | 提示通道 | open | 通道与活动栏已接通，Git 角标、命令面板齿轮、查找框说明等使用者待接 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-019 | 组件收敛 | deferred | `dock` / `multi_split` / `virtual_tree` 暂不接，等布局与虚拟化边界明确 | — | `docs/DETAIL_PARITY_AUDIT.md` |
| PAR-020 | 外壳和视觉 | open | 100% / 125% / 150% 缩放下的行高、图标对齐、文本截断、悬停、选中与键盘焦点窗口走查 | `pwsh -File tools/zoom-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-021 | 键盘与菜单 | open | 键盘走通菜单、树、编辑器与终端；Esc 返回、浮层焦点恢复、快捷键作用域窗口验收 | `pwsh -File tools/command-palette-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-022 | 资源管理器 | open | 筛选树操作、批量改名/移动后的位置与选中状态、外部文件变化反馈窗口验收 | `pwsh -File tools/workspace-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-023 | 标签与分屏 | open | 溢出、同名消歧、跨组拖放、同级面包屑下拉窗口验收 | `pwsh -File tools/split-check.ps1`; `pwsh -File tools/breadcrumbs-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-024 | 搜索 | open | 快速打开符号、输入/返回/确认/取消、搜索结果返回位置的窗口验收 | `pwsh -File tools/search-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-025 | 编辑器输入 | open | 中文 IME、软换行命中、长行横滚、多光标粘贴与撤销粒度的窗口验收 | `pwsh -File tools/window-check.ps1`; `pwsh -File tools/multi-cursor-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-026 | 语言服务 | open | 弹窗抢键、跳转后返回、跨文件改名确认、诊断更新的窗口验收 | `pwsh -File tools/lsp-outline-check.ps1`; `pwsh -File tools/rename-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-027 | Git、终端、任务、调试 | open | 问题跳到源码、差异暂存、断点切换变量再返回编辑器的窗口验收 | `pwsh -File tools/git-check.ps1`; `pwsh -File tools/terminal-check.ps1`; `pwsh -File tools/task-check.ps1`; `pwsh -File tools/debug-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-028 | 保存与恢复 | open | 取消后的焦点、受影响文件定位、同工程多窗口恢复的窗口验收 | `pwsh -File tools/fault-drill-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-029 | 设置、无障碍与扩展 | open | 设置来源、高对比度、读屏桥、保存参与接口的窗口验收；远程工作区与设置同步另行评估 | `pwsh -File tools/settings-check.ps1`; `pwsh -File tools/extension-host-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |
| PAR-030 | Agent | open | 用选区发起任务、审阅改动、处理冲突、回到原位置的窗口验收 | `pwsh -File tools/agent-check.ps1` | `docs/WORKBENCH_UX_ROADMAP.md` |

## 已关闭的历史清单

下面这些清单已没有开放项，保留在原文里作为证据，不再逐条进表：

- [实现差距清单](../VSCODE_PARITY_GAPS.md)：P0、P1、P2 及第 23～28 批全部标记「已补」。
- [交互细节对齐审计](../DETAIL_PARITY_AUDIT.md) 的 P0：6 条正确性问题全部修复并补了单元测试。
- [工作台体验对比](../WORKBENCH_UX_ROADMAP.md) 里已经完成的走查结论（125% DPI、快速打开输入光标、软换行行号等）。
