# `mobius-editor-ui`

`mobius-editor-ui` 是 Möbius Editor 的无 GPU UI 基础包。它把文本缓冲区转换为视口内的可见行，计算光标、选区、命中测试和滚动所需的几何数据，并提供固定行高列表、树和单行输入框使用的小型状态模型。

这个 crate 通过 [`mobius-text`](../text/src/lib.rs) 读取正文，通过公开包 [`mobius-ui`](../ui-kit/README.md) 复用通用布局组件。`platform` 以 `mobius_ui` 为依赖别名接入编辑器 UI，负责输入和状态编排。`render` 负责字体整形与 GPU 绘制。

```text
platform ──> render
    └──> mobius-editor-ui ──> mobius-text
                          └──> mobius-ui
```

设计理由见 [ADR-0005](../../docs/adr/0005-ui-layer.md)，完整分层约束见 [ARCHITECTURE.md](../../docs/ARCHITECTURE.md)。

## 模块

| 模块 | 职责 | 主要 API |
| --- | --- | --- |
| [`measure`](../ui-kit/src/measure.rs) | 把字体测量能力注入布局层 | `TextMeasurer`、`LineMetrics`、`MonospaceMeasurer` |
| [`layout`](src/layout.rs) | 只排版视口内的文本，处理软换行、折叠、行内提示和装饰行 | `TextLayout`、`VisualLine`、`VisualPosition`、`InlineHint`、`Decoration` |
| [`view`](src/view.rs) | 编辑器滚动状态以及光标、选区几何 | `ViewState`、`caret_shape`、`selection_rects` |
| [`single_line`](../ui-kit/src/single_line.rs) | 让单行输入框水平滚动并保持光标可见 | `SingleLineLayout` |
| [`list`](../ui-kit/src/list.rs) | 固定行高列表的可见区间、滚动和滚动条几何 | `ListViewport`、`Scrollbar` |
| [`popup_menu`](../ui-kit/src/popup_menu.rs) | 计算锚点菜单的边缘定位、行矩形和命中索引 | `PopupMenuLayout` |
| [`tree`](../ui-kit/src/tree.rs) | 用先序深度序列维护树的展开、折叠和可见行 | `TreeRows`、`indent_x` |

crate 根重新导出了正文布局常用类型；列表、树和单行输入框通过各自模块访问。

## 文本布局

布局只为当前视口构建，不遍历完整文档。最小调用需要缓冲区、第一条逻辑行、可容纳的视觉行数、视口宽度、字体参数、折叠行和一个测量器：

```rust
use mobius_text::Buffer;
use mobius_ui::{MonospaceMeasurer, TextLayout};

let buffer = Buffer::new("fn main() {\n    println!(\"hello\");\n}\n");
let mut measurer = MonospaceMeasurer::new(8.0);
let layout = TextLayout::build(
    &buffer,
    0,       // 第一条可见逻辑行
    40,      // 最多生成的视觉行数
    800.0,   // 逻辑像素
    14.0,    // 字号
    20.0,    // 行高
    &[],     // 被折叠隐藏的逻辑行
    &mut measurer,
);

let offset = layout.hit_test(120.0, 40.0);
let point = offset.and_then(|offset| layout.offset_point(offset));
```

生产代码应注入与绘制使用同一套字体整形结果的 `TextMeasurer`。`MonospaceMeasurer` 按字符使用固定宽度，适合单元测试和没有渲染器时的近似布局，不应被当作比例字体的精确测量。

有虚拟内容时使用更具体的构造函数：

- `build_with_hints` 插入 `InlineHint`。提示占用屏幕宽度，但不进入 `Buffer`，点击提示会映射回它锚定的字节偏移。
- `build_with_hints_and_decorations` 还可插入 `Decoration`。装饰独占一条视觉行并把正文下推，但不属于文档；点击装饰行会落到其下方正文行的起点。

软换行边界的同一个字节偏移可能同时是上一视觉行的末尾和下一视觉行的开头。需要保留光标位于哪一侧时，使用 `VisualPosition { offset, affinity }` 和 `point_of`、`hit_position`；只使用 `usize` 偏移的便捷方法默认采用 `WrapAffinity::Upstream`。

## 坐标约定

- 文档位置都是 UTF-8 **字节偏移**，与 `mobius-text` 一致；不要传字符序号或 UTF-16 列。
- `LineMetrics::boundaries` 的长度是文本字节数加一。多字节字符内部的字节共享该字符的起始 x 坐标。
- 所有几何值都是相对当前布局或控件左上角的逻辑像素；窗口原点、DPI 换算和最终裁剪由调用方处理。
- `TextLayout::lines` 是视觉行，不是逻辑行；长逻辑行软换行后会占多项，装饰行也会占一项。
- `hit_test` 会吸附到最近的字符边界；空布局或布局外的文档偏移可能返回 `None`。

## 光标、选区与滚动

`ViewState` 只保存第一条可见逻辑行和水平滚动量。正文的选择状态仍属于 `editor-core`；把选择范围交给 `selection_rects`，即可得到每条视觉行一个矩形。`caret_shape` 返回当前布局中的光标矩形；光标不在已构建视口时返回 `None`。

```rust
use mobius_ui::{ViewState, caret_shape, selection_rects};

let mut view = ViewState::new();
view.ensure_line_visible(25, 40, buffer.line_count());

let caret = caret_shape(&layout, 8);
let selection = selection_rects(&layout, 3..12);
```

修改文本版本、视口尺寸、折叠状态或滚动起点后，调用方应重建布局。仅改变光标或选区时可以复用同一份 `TextLayout`。

## 列表、树和单行输入

固定行高列表先创建 `ListViewport`，再由调用方保存首行索引：

```rust
use mobius_ui::list::ListViewport;

let viewport = ListViewport::new(1_000, 400.0, 20.0);
let first = viewport.scroll(0, 5);
let visible = viewport.visible(first);
let scrollbar = viewport.scrollbar(first, 400.0);
```

`TreeRows` 接收先序遍历的深度序列，`visible()` 返回原始行号，而不是重新编号后的可见行号。折叠父节点不会丢失子节点自己的折叠状态。

`SingleLineLayout::new` 接收已经测量的整行、光标字节偏移和输入框宽度，返回文本原点、完整文本宽度和可见光标位置。它只计算几何，不保存输入内容。

## 扩展原则

向这个 crate 添加能力时保持以下边界：

- 接收纯数据或 `mobius-text` 类型，返回状态或几何结果；不要依赖 `winit`、`wgpu`、`render` 或 `platform`。
- 字体、图标或整形信息通过小型 trait/数据结构注入，不在这里创建渲染资源。
- 不在每帧物化完整文档；按视口读取 `Buffer`，并让调用方按版本和视口条件缓存结果。
- 虚拟内容不得伪装成文档文本；命中测试必须稳定地映射回真实字节偏移。
- 一次布局只决定一次软换行；渲染层按 `VisualLine` 绘制，不能再次换行。

## 验证

在仓库根目录运行：

```powershell
cargo test --manifest-path Cargo.toml -p mobius-editor-ui -p mobius-ui
cargo clippy --manifest-path Cargo.toml -p mobius-editor-ui -p mobius-ui --all-targets -- -D warnings
```

单元测试与实现放在同一模块中，覆盖 UTF-8 边界、软换行亲和性、折叠、虚拟内容、命中测试、滚动范围和几何计算。涉及 `platform` 接线的改动还应运行对应的 `mobius-platform` 测试。
