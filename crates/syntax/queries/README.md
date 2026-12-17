# 语法高亮的查询

查询有两个来源。

**语法包自带的。** `tree-sitter-css`、`tree-sitter-bash`、`tree-sitter-xml`、
`tree-sitter-toml-ng`、`tree-sitter-yaml`、`tree-sitter-html` 这些包把
`queries/highlights.scm` 一起发出来，Rust 侧就是 `tree_sitter_css::HIGHLIGHTS_QUERY`
这样的常量。查询跟着语法一起升版，节点名对得上，不用拷文件。

**nvim-treesitter 的。** 下面这些文件是原样收在这里的：

| 文件 | 来源 |
|---|---|
| `rust.scm` | `tree-sitter-rust` |
| `python.scm` | `tree-sitter-python` |
| `javascript.scm` | `tree-sitter-javascript` |
| `typescript.scm` | `tree-sitter-typescript`（拼在 JavaScript 之后） |
| `json.scm` | `tree-sitter-json` |
| `c.scm` | `tree-sitter-c` |
| `cpp.scm` | `tree-sitter-cpp`（拼在 C 之后） |
| `go.scm` | `tree-sitter-go` |

它们来自 [nvim-treesitter](https://github.com/nvim-treesitter/nvim-treesitter)
的 `queries/highlights.scm`，MIT 许可，随各个 tree-sitter 语法包一起发布。

原样收在这里，是因为 tree-sitter 的查询语言没有 nvim 的 `; inherits:` 指令：
TypeScript 和 C++ 的查询只写自己特有的部分，剩下的在 JavaScript 和 C 的查询里，
要拼起来才能用（见 `src/packages.rs`）。

## 查询怎么写

capture 的名字是 nvim-treesitter 那一套：`@keyword`、`@function.method`、
`@type.builtin`。编辑器只认点号前的那一段（`src/highlight.rs` 的
`HighlightKind::from_capture`），认不出的 capture 不染色——所以抄 nvim 的
查询最省事，别自己另起一套名字。

TypeScript 和 C++ 的查询是拼起来的：TypeScript 知道 JavaScript 知道的
一切，还多知道一点。

## 升级语法包时

跟着语法包走的查询，升级语法包就跟着升。收在这里的那几个，把新的
`highlights.scm` 复制过来即可。

查询能不能用在语法上，由 `syntax` crate 里的测试
`every_language_has_queries_that_fit_its_grammar` 把关：它把每一门语言
的查询都编一遍，编不过就红。
