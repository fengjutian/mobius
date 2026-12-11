# 扩展 API（冻结契约 v0.4）

这份文件是**契约**，不是愿望清单。

它说三件事：扩展的清单长什么样、扩展能用什么、扩展怎么被装进来和跑起来。
**每一条都能在代码里找到**；凡是今天还没做的，这里都写在「当前未实现」那一节里，
不会写成有的。

写这份文件的时候，规矩只有一条：**只写代码里已经有的**。想加的东西，先去改代码，
再回来改这份文件。

## 代码在哪里

| 文件 | 是什么 |
|---|---|
| `crates/extensions/src/manifest.rs` | 读 `extension.json`：字段、形状、错误 |
| `crates/extensions/src/compat.rs` | 冻结的规则：API 版本、版本范围、权限白名单 |
| `crates/extensions/src/discovery.rs` | 找到扩展：哪些文件夹、谁盖过谁 |
| `crates/extensions/src/install.rs` | 装进去 / 删掉 |
| `crates/extensions/src/package.rs` | 拆 zip 包 |
| `crates/extensions/src/download.rs` | 从 URL 下载 zip 包 |
| `crates/extensions/src/net.rs` | 替扩展发的那一个网络请求 |
| `crates/extensions/src/registry.rs` | 市场：读索引、按 id 装 / 升 / 降 |
| `crates/extensions/src/store.rs` | 记住哪些扩展是关着的、哪些扩展是从哪个市场来的 |
| `crates/extension-host/src/protocol.rs` | 编辑器和 host 之间说的话（JSON-RPC） |
| `crates/extension-host/src/session.rs` | 一个 host 一个扩展：那次对话 |
| `crates/platform/src/services/extensions/extension_services.rs` | 哪些命令属于哪个扩展、哪些能做 |
| `crates/platform/src/services/extensions/extension_services.rs` | 扩展加进来的东西：主题、语言、片段、语法 |
| `crates/platform/src/services/extensions/extension_services.rs` | 扩展起的进程，编辑器攥着句柄 |
| `crates/platform/src/services/extensions/extension_services.rs` | 扩展带来的图标：PNG 和 SVG |
| `crates/platform/src/services/extensions/extension_services.rs` | 网络的回答回到那个 host 那里 |
| `schemas/extension.schema.json` | 清单的 JSON Schema（draft 2020-12） |
| `crates/extensions/tests/freeze.rs` | 把这份契约钉住的检查 |
| `crates/extensions/tests/registry.rs` | 市场的检查 |

---

## 一、版本与兼容

### 两个版本

| 版本 | 是什么 | 现在是 |
|---|---|---|
| **API 版本** | **契约**的版本 | `0.1.0`（`compat::API_VERSION`） |
| **编辑器版本** | 编辑器自己的版本 | `0.12.0`（`compat::EDITOR_VERSION`，取自 workspace 版本） |

这两个不是一回事：

- **编辑器版本**每次发版都会动。扩展用 `engines.codeweaver` 说的是它要给**编辑器**
  哪个版本用。
- **API 版本**只有在**契约**动了的时候才动：字段被删了、字段的意思变了、权限被收走了、
  清单对某件事变严了。契约动一次，API 版本动一次。

### semver 规则

版本号是 `主.次.修订` **三个十进制数字**，就这么多：

- `1.2.3` ✅　`1.2` ❌　`1.2.3.4` ❌　`1.2.3-rc1` ❌　`v1.2.3` ❌

没有预发布号，没有构建号。`crates/extensions/src/compat.rs` 的 `Version::parse` 和
`crates/extensions/src/manifest.rs` 的 `is_a_version` 是同一个规矩：**清单里的 version
和引擎版本号的写法完全一样**，扩展作者不用记两套。

### `engines.codeweaver` 怎么判

`engines.codeweaver` 是**一个版本范围**，由若干条比较组成，用空格或者逗号分开，
**每一条都要成立**。

比较符一共七个：

| 符号 | 意思 | 例子 |
|---|---|---|
| `>=` | 大于等于 | `>=0.10.0` |
| `>` | 大于 | `>0.10.0` |
| `<=` | 小于等于 | `<=0.12.0` |
| `<` | 小于 | `<0.13.0` |
| `=` | 正好是 | `=0.12.0` |
| `^` | 同一个主版本，不比它旧 | `^0.12.0` → `>=0.12.0 <0.13.0` |
| `~` | 同一个次版本，不比它旧 | `~0.12.0` → `>=0.12.0 <0.13.0` |

**版本号前面没有符号，就是「正好是它」**（`0.12.0` 等于 `=0.12.0`）。

`^` 和 `~` 的上界，数字越小越小心：

| 范围 | 覆盖 |
|---|---|
| `^1.2.3` | `1.2.3` ~ `1.99.99` |
| `^0.2.3` | `0.2.3` ~ `0.2.99` |
| `^0.0.3` | 只有 `0.0.3` |
| `~1.2.3` | `1.2.3` ~ `1.2.99` |

判定有两个答案加一种错误：

- **兼容** —— 编辑器在范围里面。
- **不兼容** —— 编辑器不在范围里面，并且说清楚差在哪：
  「扩展要 >=0.13.0，编辑器是 0.12.0」。
- **错误** —— 范围或者版本号本身读不出来。这**不是**「不兼容」，是「说不准」：
  空的范围、`>=abc`、`>=1.2`、编辑器的版本号不是三个数字。

代码：`compat::compatibility`、`compat::is_compatible`、`compat::parse_constraint`。

> **已经接上**：清单被读的时候（`manifest::parse`）就判一次。
> 编辑器不在扩展要的范围里，或者那个范围本身读不出来，**整个清单作废**——
> 扩展装不上，也列不出来，理由里带着差在哪。
> 判定的位置：`crates/extensions/src/manifest.rs`。

### 弃用和破坏性变更怎么走版本号

| 改动 | 例子 | API 版本 |
|---|---|---|
| **只加东西** | 加一个可选字段；加一个**已经实现**的权限；加一种比较符 | **不动** |
| **拿掉东西** | 删一个字段；一个字段从可选变成必填；收走一个权限；清单对某件事变严 | **动** |
| **废弃** | 一个字段要走了，但还读得动 | **不动**，但要在这份文件里写下它什么时候走 |

规矩：

1. **API 版本还是 0.x 的时候，破坏性变更走次版本**：`0.1` → `0.2`。
   过了 1.0 之后走主版本：`1.0` → `2.0`。
2. **废弃不是删除。** 一个要走的字段，在它还在的整个时间里都读得动，
   读到了就当它没写；等真的要删的时候，才算破坏性变更。
3. **每一次 API 版本动，冻结检查都要跟着改**（`crates/extensions/tests/freeze.rs`）。
   冻结检查过不了，就说明契约被偷偷改了。
4. **编辑器版本不动 API 版本。** 编辑器发版是为了修 bug、加功能，不是为了改契约。

### 变更记录

| API 版本 | 什么时候 | 变了什么 |
|---|---|---|
| `0.1.0` | 2026-08 | 第一版冻结：清单字段、能力白名单、生命周期、市场索引格式 |
| `0.2.0` | 2026-09 | 清单**变严**了（破坏性）：`icon` 可以是图片文件；`contributes` 里的 `themes` / `languages` / `snippets` / `grammars` 从「被忽略」变成「被读，形状不对就报错」。同时加了顶层 `permissions`（扩展**声明**权限）、`process/spawn`、`network/http`，host 变成**一个扩展一个进程** |
| `0.3.0` | 2026-12 | 加了顶层 `runtime`（**可选**，默认 `process`）：写 `"wasm"` 的扩展跑成编辑器里的 Wasm 模块，说**同一套** JSON-RPC、过**同一道**权限门，但隔离更紧（只看得到自己的文件夹、没有网络、起不了进程、拿不到环境变量）。加字段是**向后兼容**的，老清单不用改 |
| `0.4.0` | 2026-12 | 加了 `contributes.languages` 的四个字段（`label`、`lineComment`、`blockComment`、`grammar`、`queries`）：扩展现在可以带**一门编辑器不认识的新语言**，语法是扩展文件夹里的一个 **Wasm 模块**。加了 `contributes.languageServers`：扩展可以带一个语言服务器来，编辑器给它起进程。加了市场的**降级**。每一个新字段都是**可选**的，老清单不用改 |

---

## 二、清单（`extension.json`）全字段表

一个扩展是一个文件夹，里面有一个 `extension.json`。清单长这样：

```json
{
  "name": "rust-tools",
  "displayName": "Rust Tools",
  "version": "1.2.0",
  "publisher": "codeweaver",
  "description": "A few commands for Rust projects",
  "engines": { "codeweaver": ">=0.10.0" },
  "main": "./main.js",
  "icon": "beaker",
  "permissions": [ "workspace.read", "editor.write" ],
  "activationEvents": ["onCommand:rust-tools.format"],
  "contributes": {
    "commands": [
      { "command": "rust-tools.format", "title": "格式化 Rust 工程" }
    ],
    "views": {
      "sidebar": [ { "id": "rust-tools.panel", "name": "我的面板" } ]
    },
    "menus": {
      "view/title": [
        { "command": "rust-tools.format", "when": "view == rust-tools.panel" }
      ]
    },
    "themes": [
      { "id": "rust-tools.night", "label": "Rust Tools Night", "path": "./theme.json" }
    ],
    "languages": [
      { "id": "rust", "extensions": [ ".rsx" ] }
    ],
    "snippets": [
      { "language": "rust", "path": "./snippets/rust.json" }
    ],
    "grammars": [
      { "language": "rust", "path": "./queries/rust.scm" }
    ],
    "keybindings": [
      { "key": "ctrl+alt+f", "command": "rust-tools.format" }
    ],
    "configuration": {
      "title": "Rust Tools",
      "properties": {
        "rust-tools.checkOnSave": {
          "type": "boolean",
          "default": true,
          "description": "保存的时候检查"
        }
      }
    },
    "debuggers": [
      { "type": "rust-tools", "label": "Rust Tools", "program": "./adapter.js", "runtime": "node" }
    ],
    "taskDefinitions": [
      {
        "type": "rust-tools",
        "properties": { "program": { "type": "string" } },
        "required": [ "program" ]
      }
    ]
  }
}
```

### 顶层字段

| 字段 | 类型 | 必填 | 是什么意思 | 写错的时候 |
|---|---|---|---|---|
| `name` | 字符串 | **是** | 扩展在发布者里面的名字。只能用小写字母、数字、`-` `_` `.` | 整个清单不用 |
| `version` | 字符串 | **是** | `主.次.修订` 三个数字 | 整个清单不用 |
| `engines.codeweaver` | 字符串 | **是** | 版本范围（见上一节） | 整个清单不用 |
| `displayName` | 字符串 | 否 | 人读的名字。**没有或者是空的就用 `name`** | 当作没写 |
| `publisher` | 字符串 | 否 | 谁写的。**没有的话扩展的 id 就是 `name` 本身** | 当作没写 |
| `description` | 字符串 | 否 | 它是干什么的，给人看的 | 当作没写 |
| `main` | 字符串 | 否 | 扩展的程序，**扩展文件夹里面的相对路径**。绝对路径不行 | 整个清单不用 |
| `runtime` | 字符串 | 否 | 扩展跑在哪里：`"process"`（**默认**，自己的进程）或者 `"wasm"`（编辑器里的模块） | 不是这两个值就整个清单不用 |
| `icon` | 字符串 | 否 | 扩展自己的图标：**图标字体里的字形名**（`"beaker"`），或者**扩展文件夹里的图片文件**（`"./icon.png"`、`"./icon.svg"`，见下） | 不是名字也不是路径就整个清单不用；字形名不认识只是不用这个图标 |
| `permissions` | 字符串数组 | 否 | 扩展**声明**它要什么权限（见第三节） | 名字不在白名单里、或者编辑器还没做，整个清单不用 |
| `activationEvents` | 字符串数组 | 否 | 什么事情叫醒它，比如 `"onCommand:rust-tools.format"`。编辑器**原样交给 host**，不解释里面的意思 | 整个清单不用 |
| `contributes` | 对象 | 否 | 它往编辑器里加什么（见下表） | 整个清单不用 |

### `contributes` 里的东西

| 字段 | 类型 | 必填 | 是什么意思 | 写错的时候 |
|---|---|---|---|---|
| `contributes.commands[].command` | 字符串 | **是** | 命令的 id，一般是「发布者.名字.做什么」 | 整个清单不用 |
| `contributes.commands[].title` | 字符串 | **是** | 命令面板里人读的名字 | 整个清单不用 |
| `contributes.views.sidebar[].id` | 字符串 | **是** | 视图的 id | 整个清单不用 |
| `contributes.views.sidebar[].name` | 字符串 | **是** | 视图上面人读的名字 | 整个清单不用 |
| `contributes.menus["view/title"][].command` | 字符串 | **是** | 这个按钮跑哪条命令 | 整个清单不用 |
| `contributes.menus["view/title"][].when` | 字符串 | **是** | 这个按钮在哪个视图的标题栏上 | 整个清单不用 |
| `contributes.themes[].id` | 字符串 | **是** | 主题的 id，设置文件里用它来点名 | 整个清单不用 |
| `contributes.themes[].label` | 字符串 | **是** | 人读的主题名字 | 整个清单不用 |
| `contributes.themes[].path` | 字符串 | **是** | 主题文件，**扩展文件夹里的相对路径** | 整个清单不用 |
| `contributes.languages[].id` | 字符串 | **是** | 语言的 id。**可以是编辑器不认识的一门新语言**（`rust`、`python`…… 是内置的） | 整个清单不用 |
| `contributes.languages[].extensions` | 字符串数组 | **是** | 哪些文件是这个语言的，带点（`".rsx"`）或者不带点都行 | 整个清单不用 |
| `contributes.languages[].label` | 字符串 | 否 | 人读的名字（没有就用 `id`） | 当作没写 |
| `contributes.languages[].lineComment` | 字符串 | 否 | 行注释的开头（`"//"`） | 当作没写（没有行注释） |
| `contributes.languages[].blockComment` | 字符串数组（两个） | 否 | 块注释的开头和结尾（`["/*", "*/"]`） | 当作没写（没有块注释） |
| `contributes.languages[].grammar` | 字符串 | 否 | **语法的文件**，**扩展文件夹里的相对路径**。是一个 Wasm 模块（`tree-sitter build --wasm` 写的），文件名是语言名 | 当作没写（文字当纯文本读） |
| `contributes.languages[].queries` | 字符串数组 | 否 | **着色的查询文件**，**扩展文件夹里的相对路径**（`.scm`） | 当作没写 |
| `contributes.languageServers[].id` | 字符串 | **是** | 服务器的 id | 整个清单不用 |
| `contributes.languageServers[].languages` | 字符串数组 | **是** | 这个服务器管哪些语言 | 整个清单不用 |
| `contributes.languageServers[].program` | 字符串 | **是** | 服务器的程序，**扩展文件夹里的相对路径** | 整个清单不用 |
| `contributes.languageServers[].label` | 字符串 | 否 | 人读的名字（没有就用 `id`） | 当作没写 |
| `contributes.languageServers[].args` | 字符串数组 | 否 | 起服务器时给它的参数 | 当作没写 |
| `contributes.languageServers[].env` | 表 | 否 | 起服务器时给它的环境变量。**编辑器的环境不给它** | 当作没写 |
| `contributes.snippets[].language` | 字符串 | **是** | 片段是给哪个语言的 | 整个清单不用 |
| `contributes.snippets[].path` | 字符串 | **是** | 片段文件，**扩展文件夹里的相对路径** | 整个清单不用 |
| `contributes.grammars[].language` | 字符串 | **是** | 查询是给哪个语言的 | 整个清单不用 |
| `contributes.grammars[].path` | 字符串 | **是** | 查询文件，**扩展文件夹里的相对路径** | 整个清单不用 |
| `contributes.keybindings[].key` | 字符串 | **是** | 键，写法跟 VS Code 一样（`"ctrl+shift+p"`） | 整个清单不用 |
| `contributes.keybindings[].command` | 字符串 | **是** | 这个键跑哪条命令 | 整个清单不用 |
| `contributes.keybindings[].when` | 字符串 | 否 | 什么时候这个键才跑它的命令（VS Code 的条件写法） | 当作没写 |
| `contributes.configuration.properties.<名字>.type` | 字符串 | 否 | 设置的种类：`boolean`、`string`、`number`、`array`、`object` | 当作没写（当成 `string`） |
| `contributes.configuration.properties.<名字>.default` | 任何 JSON | 否 | 没人说话时它值多少 | 当作没写 |
| `contributes.configuration.properties.<名字>.description` | 字符串 | 否 | 这个设置是干什么的 | 当作没写 |
| `contributes.configuration.properties.<名字>.enum` | 数组 | 否 | 它能取哪几个值 | 当作没写 |
| `contributes.debuggers[].type` | 字符串 | **是** | 调试器的名字，`launch.json` 里的 `"type"` 点名它 | 整个清单不用 |
| `contributes.debuggers[].label` | 字符串 | 否 | 人读的名字（没有就用 `type`） | 当作没写 |
| `contributes.debuggers[].program` | 字符串 | 否 | 适配器的程序，**扩展文件夹里的相对路径** | **没有程序就不算调试器**，说出来 |
| `contributes.debuggers[].runtime` | 字符串 | 否 | 适配器跑在哪个程序里（`node`） | 当作没写 |
| `contributes.debuggers[].runtimeArgs` | 字符串数组 | 否 | 那个程序的参数 | 当作没写 |
| `contributes.debuggers[].initialConfigurations` | 数组 | 否 | 可以写进 `launch.json` 的配置 | 当作没写 |
| `contributes.taskDefinitions[].type` | 字符串 | **是** | 任务类型的名字，`tasks.json` 里的 `"type"` 点名它 | 整个清单不用 |
| `contributes.taskDefinitions[].properties` | 对象 | 否 | 这种任务可以有哪些字段 | 当作没写 |
| `contributes.taskDefinitions[].required` | 字符串数组 | 否 | 这种任务**必须**有的字段 | 当作没写 |

还有几条**容器和菜单的规矩**：

- **侧边栏只有一个容器**：`sidebar`。放进别的容器（比如 `panel`）会让整个清单不用，
  并且把那个容器的名字说出来。
- **菜单只有一个**：`view/title`（视图的标题栏）。放进别的菜单（比如 `editor/context`）
  同样会让整个清单不用，并且把那个菜单的名字说出来。
- **`when` 今天只认一种写法**：`view == 视图的 id`。别的写法（比如 `editorLangId == rust`）
  会让整个清单不用，**而且把原话抄出来给人看**。VS Code 的条件语言大得多，
  假装懂它会把按钮放错地方。
- **贡献点里的路径一律相对扩展文件夹**。绝对路径不行，`../` 爬出文件夹也不行：
  扩展带来的文件是**它自己文件夹里的**那个。

### 四种贡献点，说的不是一回事

| 贡献点 | 它加的是 | 编辑器今天怎么用 |
|---|---|---|
| **主题** `themes` | 一套颜色 | 主题文件是 **VS Code 主题 JSON** 的形状。读进来之后，主题**注册表**里多一个主题，设置页里**能选**，选中立刻生效 |
| **语言** `languages` | 哪些文件是哪个语言 | 两种都算：**关联**（`.rsx` 是 Rust），和**一门新语言**（编辑器不认识的那种）。新语言的语法是扩展文件夹里的一个 **Wasm 模块**（`grammar` 字段），**第一次用到那门语言时**才读它，读的时候在后台线程上；读不出来时那门语言的文字**当纯文本读**，文件照样打开。**和内置语言重名的被拒**，理由说清楚：内置的优先 |
| **片段** `snippets` | 一批代码片段 | 片段文件是 **VS Code 片段 JSON** 的形状（`名字 → { prefix, body, description }`）。片段**并进补全列表**：语言服务器的建议和扩展的片段是**同一个列表**。没有语言服务器的时候，片段自己就是那个列表 |
| **语法** `grammars` | 额外的着色规则 | 查询文件是 **tree-sitter 查询**（`.scm`）。它的 captures **加在**语言自己的查询**后面**：扩展给某种语言多上一点色，不动原来那些颜色 |

### 四种新的贡献点：键位、设置、调试器、任务类型

这四种写的是 VS Code 的形状，但**编辑器怎么用它们**，是这里说的。

**键位 `keybindings`**

- 键的写法跟 VS Code 一样（`"ctrl+shift+p"`），`when` 也是 VS Code 的条件写法；
- 这个键**放在扩展自己的命令上**：命令已经在命令表里了，键也就在那儿；
- **命令已经有键的时候，扩展的键不夺它**——编辑器自己的键不被扩展拿走；
- **人自己写的键最大**：`keybindings.json` 里的键在扩展的键**之后**放上去，
  所以人写的键赢；
- 键读不出来、或者命令不在，**说出来**，不是悄悄丢掉。

**设置 `configuration`**

- 设置出现在**设置页**里自己的一个分类（**扩展**）下面，名字就是清单里的名字；
- `type` 决定它怎么改：`boolean` 是开关，`number` 是数字，`string` 是文本，
  有 `enum` 的是一张**选择的单子**；
- 改它**写进用户的 `settings.json`**，键就是设置的名字；
- `default` 是没人说话时它值多少；
- **种类是编辑器改不了的（`array`、`object`）就说出来**，那个设置**不上页面**——
  改了却没反应的设置比没有更坏；
- **一个设置的名字属于一个扩展**：先来的赢，后来的被说出来。

**调试器 `debuggers`**

- `launch.json` 里的 `"type"` 点名的是**调试器的种类**：带来那种种类的扩展，
  就是它来调试；
- 适配器的程序是**扩展文件夹里的相对路径**；`runtime` 说它跑在哪个程序里
  （`node`），那**适配器是那个程序的第一个参数**；
- **没有 `program` 的调试器不算调试器**：没有东西可以启动，说出来；
- 一种种类**属于一个扩展**：先来的赢；
- 配置里点名的种类**没有扩展带来**，编辑器**说出来**并且不启动；
- `type` **也会发给适配器**（DAP 的 `launch` 请求里有 `type`）。

**任务类型 `taskDefinitions`**

- `tasks.json` 里的 `"type"` 点名的是**任务的种类**；
- 这种任务**可以没有 `command`**：跑它的是扩展，不是编辑器；
- 任务里**不是编辑器自己的字段**（`script` 之类）**交给扩展**：它们是
  扩展要的东西；
- `required` 里的字段**必须有**，少了就说出来——扩展跑不了它；
- 任务的 `command` 说**扩展的哪条命令**来跑它；
- 一种种类**属于一个扩展**：先来的赢。

**和 VS Code 不一样的地方**

- VS Code 用「任务提供者」跑自定义任务（`Tasks.registerTaskProvider`），
  编辑器**还没有那个 API**：这里的做法是**任务里的 `command` 点名扩展的命令**，
  任务自己的字段作为**参数**交给它；
- 扩展的**设置**编辑器自己**改得了**（在设置页里），扩展自己**读不到**
  （还没有 `workspace/configuration` 这个方法）。

### 清单是严格的：错一处，整个清单不用

清单里有一处不对，**整个清单都不用了** —— 不是「能用的部分照用」。编辑器会：

1. 把所有错处**一条一条**列出来（不是只说第一条）；
2. 不把这个扩展当成扩展（`Loaded::manifest` 是空的）。

所以扩展作者改完清单，应该看到的是**一份错处清单**，而不是一句「加载失败」。

### 扩展自己的图标：`icon`

扩展可以带一个**自己的图标**：清单里写一个**字形名**，编辑器画那个字形；
也可以写一个**图片文件**，编辑器把图片画上去。

```json
{ "name": "rust-tools", "icon": "beaker" }
{ "name": "rust-tools", "icon": "./icon.png" }
{ "name": "rust-tools", "icon": "./icon.svg" }
```

- **字形名**是**编辑器图标字体（Codicons）里的名字**：`beaker`、`rocket`、`gear`、
  `symbol-file`…… 一共 630 个。名字就是字体自己的名字，一个字不多一个字不少。
- **图片文件**看**后缀**认：`.png` 和 `.svg` 是图片，**别的都是字形名**。
  图片必须是**扩展文件夹里的相对路径**，绝对路径和 `../` 爬出去都不行。
- 它画在**扩展的视图旁边**（活动栏上）：扩展的视图画的是扩展自己的图标，
  一眼能看出这个视图是谁的。
- **字体里没有这个字形名不是错**：扩展照样是扩展，编辑器**明说**
  「扩展 X 的图标 Y 图标字体里没有」，然后画扩展的图标。
- **PNG 保留自己的颜色**；**SVG 是掩码**：它只说形状，颜色由编辑器给，
  就是活动栏那条线的颜色——深色主题浅色主题都看得见。
- **图片读不出来不是扩展坏了**：编辑器**明说**读不出来的原因，然后画扩展的图标。

图标字体的名字是**字体的文件自己说的**（`codicon.ttf` 的 `post`/`cmap` 表），
不是谁手抄的：字体换了，名字跟着换。

### 不认识的字段怎么办：**忽略**

清单里写了编辑器不认识的东西 —— 顶层的（比如 `"iconPath"`），
或者 `contributes` 里的（比如 `"keybindings"`）—— **一律忽略，不报错**。

这是**故意**的：扩展是给别人写的，写清单的人可能用的是更新版本的编辑器。
忽略不认识的东西，扩展就能在新旧两边都跑起来。

但有两条例外，**不认识的字段不等于随便写**：

- `contributes.views` 里的**容器名**和 `contributes.menus` 里的**菜单名**：不认识就是错
  （只有 `sidebar` 和 `view/title` 这两个）。
- `contributes` 里**每一个已知的贡献点**（`commands`、`views`、`menus`、`themes`、
  `languages`、`snippets`、`grammars`）：**形状不对就是错**，而且把错在哪说出来。
  这一条是 **v0.2 变严的地方**：以前这些是被忽略的。

### 清单的 JSON Schema

`schemas/extension.schema.json`（draft 2020-12）说的是同一套规矩，可以直接给编辑器用。
它和 `manifest.rs` 的差别只有一处：它**多要求**几个空白字符串不算合法
（`manifest.rs` 是把空字符串当「没写」）。以 `manifest.rs` 为准。

---

## 三、扩展能用什么（能力白名单）

### 能注册什么

| 能注册的 | 状态 | 说明 |
|---|---|---|
| **命令** | ✅ 已经实现 | `contributes.commands`。命令面板里会出现，分组是扩展的名字 |
| **侧边栏视图** | ✅ 已经实现 | `contributes.views.sidebar`。**扩展必须有 `main`**，没有的话视图不放出来（放出来也是空的） |
| **视图标题栏的按钮** | ✅ 已经实现 | `contributes.menus["view/title"]`。按钮只能跑**这个扩展自己的**命令、挂**这个扩展自己的**视图，否则被拒并说清楚 |
| **自己的图标** | ✅ 已经实现 | 顶层 `icon`：图标字体里的**字形名**，或者扩展文件夹里的 **PNG / SVG**。画在扩展的视图旁边（活动栏上） |
| **主题** | ✅ 已经实现 | `contributes.themes`。主题是 VS Code 主题 JSON 的形状；读进来之后设置页里能选，选中立刻生效 |
| **语言** | ✅ 已经实现 | `contributes.languages`。**关联**：哪些文件是哪个语言。编辑器不认识的语言**可以带一门新语言来**（连语法一起） |
| **语言服务器** | ✅ 已经实现 | `contributes.languageServers`。编辑器给它起进程、跟它说协议的话 |
| **代码片段** | ✅ 已经实现 | `contributes.snippets`。VS Code 片段 JSON 的形状；并进补全列表，和语言服务器的建议是同一个列表 |
| **语法** | ✅ 已经实现 | `contributes.grammars`。tree-sitter 查询；captures **加在**语言自己的查询**后面**。**带一门新语言**用 `contributes.languages[].grammar` |
| 键位 | ❌ **不在契约里** | 清单里没有这个字段，写了也被忽略 |
| 设置项 | ❌ **不在契约里** | 同上 |

### 能碰什么

| 能碰的 | 状态 | 说的是什么 |
|---|---|---|
| **读工作区** | ✅ 已经实现 | `workspace/workspaceFolders`（工作区的根目录）、`workspace/readFile`（读一个文件） |
| **写工作区** | ✅ 已经实现 | `workspace/writeFile`（写一个文件）、`workspace/editFile`（改一个**没有打开**的文件） |
| **读当前打开的文件** | ✅ 已经实现 | `editor/activeFile` |
| **改当前打开的文件** | ✅ 已经实现 | `editor/replaceSelection`（换掉选中的部分）、`editor/setSelection`（挪光标） |
| **往自己的视图里放条目** | ✅ 已经实现 | `view/setItems`（一次调用换掉整个视图的内容，不是往里加） |
| **起进程** | ✅ 已经实现 | `process/spawn`。**编辑器起进程**，编辑器**攥着句柄**：进程是使用者要看住、要能停的东西 |
| **访问网络** | ✅ 已经实现 | `network/http`。**编辑器发请求**，在**自己的一条线程**上；窗口不等网络 |

### 编辑器发给扩展的通知

有几件事是**编辑器告诉扩展**的，扩展没有问，也不需要回答：

| 通知 | 什么时候 | 带什么 | 发给谁 |
|---|---|---|---|
| `save/willSave` | 文档**写盘之前** | `uri`、`path`、`text`（**将要写下去的文本**）、`reason`（`save`） | 声明了 `workspace.read` 或 `workspace.write` 的**进程**扩展 |
| `save/didSave` | 文档**写盘之后** | `uri`、`path` | 同上 |

两条都是**通知**（没有 `id`，没有回答）：保存不等扩展。Wasm 模块收不到它们——模块的对话是
一次一问，没有地方放一条它没问过的通知——编辑器不发，也不假装发过。

**扩展不能靠这两条改保存的文本**：`willSave` 是「要保存了」，不是「让你改」。
要改文件的扩展跑一条自己的命令，用 `workspace/editFile` 或 `editor/replaceSelection` 改，
改完的文件等下一次保存。

### 权限名

白名单里的名字（`compat::PERMISSIONS`）：

| 权限 | 状态 | 覆盖的协议消息 |
|---|---|---|
| `contributes.commands` | ✅ | — |
| `contributes.views` | ✅ | — |
| `contributes.menus` | ✅ | — |
| `contributes.themes` | ✅ | — |
| `contributes.languages` | ✅ | — |
| `contributes.languageServers` | ✅ | — |
| `contributes.snippets` | ✅ | — |
| `contributes.grammars` | ✅ | — |
| `workspace.read` | ✅ | `workspace/workspaceFolders`、`workspace/readFile` |
| `workspace.write` | ✅ | `workspace/writeFile`、`workspace/editFile` |
| `editor.read` | ✅ | `editor/activeFile` |
| `editor.write` | ✅ | `editor/replaceSelection`、`editor/setSelection` |
| `view.write` | ✅ | `view/setItems` |
| `process.spawn` | ✅ | `process/spawn` |
| `network.http` | ✅ | `network/http` |

**白名单是边界，扩展的 `permissions` 是请求。** 两句话都要当真：
- **白名单**说的是**编辑器允许什么**。白名单里没有的名字 → 拒；
  白名单里有但**还没实现**的名字 → 也拒（"编辑器还不支持"）。
- **扩展的 `permissions`** 说的是**这个扩展要什么**。清单里没有写、
  或者写了白名单里没有的名字 → **整个清单不用**，并且把错处说出来。

运行时真正把关的地方是**权限名**：一个扩展的消息落在哪个权限上，
那个权限**必须在这个扩展的 `permissions` 里**，否则编辑器**回绝**并说清楚：

```text
扩展 one 没有要 process.spawn 这个权限（让编辑器起一个进程）
```

为什么能这么严：**一个扩展一个 host 进程**。编辑器知道每一个问题来自哪个扩展，
所以「这个扩展准不准起进程」是有答案的。

代码：`compat::check_permissions`、`compat::permission_of_method`，
运行期的门在 `platform/src/app/extensions/mod.rs` 的 `the_answer_of_the_host`。

### Wasm 扩展

Wasm 扩展和进程扩展说**同一套 JSON-RPC**（见上文「说话的方式完全一样」），宿主实现在
`crates/extension-host/src/wasm.rs`，没有第二套 ABI。

仓库里曾经带一份 Zed 的 WASM/WIT SDK（`crates/zed-extension-api`），但从未有编辑器
crate 依赖它，已经删除。将来要给 Rust 扩展作者提供 SDK，应当从这份契约生成，而不是
再引入一份与它并行的定义。

---

## 四、生命周期与隔离边界

### 五个阶段

| 阶段 | 今天是什么样 | 代码 |
|---|---|---|
| **发现** | 扫两个文件夹：用户的（`%APPDATA%\CodeWeaver\extensions`）和工程的（`<根>\.codeweaver\extensions`）。**先读到的那个赢**，后读到的同名扩展被跳过，并且说清楚是哪两份 | `discovery.rs` 的 `discover` |
| **激活** | 编辑器**给每个扩展起一个自己的 host 进程**（`initialize` 里只说这一个扩展）；跑一条命令之前，先请 host 加载这个扩展（`activate`，带着 id、文件夹、程序） | `platform` 的 `specs_of`、`loaded_of`、`session.rs` 的 `HostSession::start` |
| **运行** | 编辑器请 host 跑一条命令（`executeCommand`，带着命令 id 和参数）。host 想要改编辑器的东西，就反过来问编辑器 | `protocol.rs` |
| **停用** | 扩展可以导出 `deactivate()`。编辑器在**关窗口**与**重启 host** 之前，先请 host 停掉每一个**加载过的**扩展（`deactivate`，带着 id、文件夹、程序），**等它回答**之后才停 host。扩展没有 `deactivate` 也行：host 会说它没有可停的东西 | `protocol.rs` 的 `DEACTIVATE`、`session.rs` 的 `shutdown` |
| **卸载** | 把扩展的文件夹删掉。**只删用户目录里的**：工程里的扩展是使用者自己的源码，删了是惊吓，编辑器会拒绝，并且告诉他「关掉就行」 | `install.rs` 的 `uninstall` |

还有一条：**没有 `main` 的扩展起不来**。它的命令会出现在命令面板里，
但按下去会说清楚为什么跑不了，不会什么都不做。

### 一个扩展一个进程

**host 是按扩展起的，不是按编辑器起的。** 一个扩展一个 host 进程：

- **崩了不牵连别人**：一个扩展的 host 崩了，别的扩展照跑。
- **编辑器知道每个问题来自谁**：host 问编辑器一件事，编辑器知道这是哪个扩展问的，
  所以「这个扩展准不准起进程」这种问题**有答案**（见第三节的权限）。
- **host 说的 `initialize` 里只有它那一个扩展**：一个 host 只管一个扩展，
  它不该知道别的扩展的事。

代价是**进程多**：装了十个扩展就有十个 host 进程。这是隔离的价钱。

### 进程和网络，编辑器替扩展做

`process/spawn` 和 `network/http` 这两件事，**是编辑器做的，不是扩展做的**。

- **进程**：编辑器起它，**攥着句柄**，并且告诉扩展进程的号。进程是使用者
  要看得见、要能停的东西，编辑器是那个攥着它的人。进程的标准输入输出**接到空处**，
  免得它抢编辑器的终端。进程**结束了，编辑器就把它收回来**：句柄不留在一个
  已经不在了的进程身上，日志里会说一句「扩展 X 的进程结束了」。
- **网络**：编辑器发请求，在**自己的一条线程**上。窗口**不等网络**——
  慢的地址不该把编辑器冻住。回答到了再写回给那个 host。

这两件事都要扩展**声明**了对应的权限（`process.spawn` / `network.http`）才做。

### `deactivate`：扩展自己收尾

```js
let timer = 0;

export function activate(context) {
  timer = setInterval(() => context.log("still here"), 1000);
  context.registerCommand("one.go", async () => "ran");
}

export function deactivate() {
  clearInterval(timer);
}
```

编辑器**要停 host 的时候**（关窗口、或者在扩展页把某个扩展关掉导致 host 重启），
先给每一个**加载过的**扩展发一条 `deactivate`，**等它回答**，然后才停 host。
扩展要放下的东西——一个自己起的后台进程、一个打开着的文件——只有它自己能放。

三条规矩：

1. **停不下来是要说的**：`deactivate` 抛错了、或者宿主没有回答，编辑器把这件事
   写进日志（`扩展 X 没有停下来：……`）。停不下来的扩展可能还攥着东西。
2. **等待是有头的**：整个收尾最多等 **1.2 秒**，宿主不回答就走——不能让窗口
   卡在一个不说话的宿主上。
3. **没有 `deactivate` 不是错**：宿主会说它没有可停的东西（`deactivated: false`），
   扩展照常停掉。

**编辑器不等宿主回答就杀它**这件事已经没有了：以前 `shutdown` 一发出去，
300 毫秒后进程就被杀掉，扩展连收尾的机会都没有。现在是先等回答，再关输入，
再等它自己退出，最后才杀。

### 隔离边界

**编辑器不跑扩展的代码。** 编辑器做的是：

1. 读清单；
2. 找文件夹、装包、删包；
3. **起一个 host 程序**（`CODEWEAVER_EXTENSION_HOST` 环境变量写着它是哪个程序），
   跟它说 JSON-RPC，一行一条消息，走的是那个进程的输入和输出。

扩展的代码跑在 **host 那个进程里**，跟编辑器是**两个进程**：

- host 崩了，崩的是它自己，编辑器只是看见 host 没了；
- 编辑器**不把**扩展的代码读进自己的地址空间；
- 扩展**不能**直接碰文件系统：读和写都得**问**编辑器（`workspace/readFile`、
  `workspace/writeFile`、`workspace/editFile`），由编辑器决定给不给、给什么。
  协议里没有让扩展自己打开文件的办法。

**隔离的粒度是扩展，不是 host**（v0.2 改的）：**一个扩展一个 host 进程**。

- 一个扩展崩了，**别的扩展照跑**；
- 编辑器知道每一个问题来自哪个扩展，所以**权限**是有意义的：
  「这个扩展准不准起进程」这个问题有答案；
- host 的 `initialize` 里**只有它那一个扩展**：一个 host 不该知道别的扩展的事。

代价是进程多：装了十个扩展就有十个 host 进程。

**进程和网络是编辑器替扩展做的**，不是扩展自己做的：

- `process/spawn`：编辑器起进程、**攥着句柄**，并且把进程的号告诉扩展。
- `network/http`：编辑器发请求，在**自己的一条线程**上；窗口**不等网络**。

这两件事都要扩展**声明**了对应的权限才做（见第三节）。

### Wasm 扩展（v0.3 新增）

一个扩展也可以**不是程序，而是一个模块**：清单里写 `"runtime": "wasm"`，
`main` 指向一个 `.wasm` 文件。

```json
{
  "name": "rust-tools",
  "version": "1.2.0",
  "engines": { "codeweaver": ">=0.12.0" },
  "runtime": "wasm",
  "main": "./main.wasm"
}
```

**没写 `runtime` 就是 `process`**：老的扩展什么都不用改。写了别的值整个清单不用，
并且把错处说出来。

**说话的方式完全一样。** Wasm 模块通过 WASI 的输入输出说**同一套 JSON-RPC**，
一行一条消息，方法名、参数、答案、权限都跟进程扩展一模一样。所以：

- 扩展作者只需要把程序编译成 `.wasm`，协议不用重新学；
- 权限门是**同一道**：一条消息落在哪个权限上，那个权限必须在扩展的
  `permissions` 里，否则编辑器回绝并说清楚。

**隔离边界不一样，而且更紧**：

| | 进程扩展 | Wasm 扩展 |
|---|---|---|
| 跑在哪 | 自己的进程 | 编辑器进程里的 wasmtime 实例 |
| 能看见的文件 | **一个也没有**，读文件要问编辑器 | **只有它自己的文件夹** |
| 环境变量 | 继承编辑器进程的（**包括人的密钥**） | **只有一个** `CODEWEAVER_EXTENSION_ID` |
| 网络 | 走 `network/http`，编辑器代发 | **没有**：WASI preview1 没有 socket |
| 起进程 | 走 `process/spawn`，编辑器代起 | **不能** |
| 崩了 | 崩的是它自己的进程，编辑器照跑 | 崩的是模块，编辑器照跑 |

也就是说，**Wasm 扩展拿不到编辑器进程的环境**，也就拿不到人机器上的密钥；
它能碰的文件只有自己的文件夹，别的路径（`..`、绝对路径）被沙箱拒绝。

**怎么写**：模块要有 `_start` 导出，从标准输入**按行**读 JSON-RPC，
往标准输出**按行**写 JSON-RPC。宿主一次只发一条没被回答的消息，所以按行读
就是精确的。

**模块停不下来的时候**：编辑器**不会**等它。它先问模块停下，等一个**有界**的
时间；模块不答，编辑器就当它不在了，并且把这件事说出来。

**模块能花多少**（v0.4）：模块跑在编辑器的沙箱里，编辑器说得出它的两条上限。

- **CPU 额度**：模块整个运行期间可以花掉的 CPU，单位是 fuel。额度用完了，
  模块就被停掉，并且被告知「CPU 额度用完了」。它是**总额**，不是每秒的：
  模块跑多久就是多久，所以一个长驻的模块最终会走到额度尽头。默认 10¹²。
- **内存**：模块**一个**线性内存的上限，默认 64 MB。要更多时 `memory.grow`
  会被**拒绝**（返回 -1），但**模块不会因此死掉**——它按 WebAssembly 的规矩
  继续跑，只是拿不到那点内存，编辑器会把这事告诉使用者。

两条上限都能在「设置 → 扩展」里改，但**只能调严**：那是编辑器的天花板，
设置里的数字不会让编辑器比它被造出来时更大方。环境变量
`CODEWEAVER_WASM_CPU_BUDGET` 与 `CODEWEAVER_WASM_MEMORY_MB` 也一样，只能调严。

**还没做的**（v0.4）：

- **没有 Wasm 的包管理**：`.wasm` 文件得自己准备好放进扩展文件夹，市场里的
  zip 包流程一样能用。

---

## 五、扩展市场（最小闭环）

### 索引长什么样

一个市场是**一个文件**（JSON）：

```json
{
  "extensions": [
    {
      "id": "codeweaver.rust-tools",
      "publisher": "codeweaver",
      "name": "rust-tools",
      "version": "1.2.0",
      "displayName": "Rust Tools",
      "description": "A few commands for Rust projects",
      "downloadUrl": "https://example.org/rust-tools-1.2.0.zip",
      "publisherDisplayName": "CodeWeaver",
      "categories": ["programming", "rust"]
    }
  ]
}
```

### 两种来源

| 来源 | 怎么认 | 怎么读 |
|---|---|---|
| **本地文件** | 路径不是 `http://` 开头也不是 `https://` 开头 | `registry::load_from_file` |
| **HTTP(S) 地址** | 以 `http://` 或者 `https://` 开头 | `registry::load_from_url` |

`registry::load` 自己分：给了地址就走网络，给了别的就是文件。
下载用的是仓库里那个 `http_client`（跟 `download.rs` 一样），最多读 8 MiB。

### 索引条目怎么读（宽容）

**一条坏数据不能毁掉整个索引。**

| 字段 | 必填 | 不对的时候 |
|---|---|---|
| `id` | **是** | **跳过这一条**，记下原因 |
| `version` | **是** | **跳过这一条**，记下原因 |
| `downloadUrl` | **是** | **跳过这一条**，记下原因 |
| `publisher` | 否 | 留空，记下原因，**这一条还是要** |
| `name` | 否 | 留空（用 id 里 `.` 后面的那段） |
| `displayName` | 否 | 留空 |
| `description` | 否 | 留空 |
| `publisherDisplayName` | 否 | 留空 |
| `categories` | 否 | 留空 |

还有两条：

- **`id` 要是能当文件夹名字的**（不能带斜杠、冒号、Windows 留给自己用的名字…）。
  不能的条目跳过，记下原因。id 是安装时文件夹的名字，所以**不信**。
- **`downloadUrl` 必须是 HTTP 或者 HTTPS 的地址**。不是的条目跳过。

### 重复 id 的规矩：**第一个赢**

一个索引里同一个 id 写了**两遍**，那是索引自己也不确定。规矩是：

> **用第一份**，后面那几份**跳过**，并且记下原因（"写了两遍：用了第一份"）。

跟扩展发现那儿的规矩是一样的：**先读到的赢**。

### 装扩展

```
install_from_registry(市场地址, 扩展 id, 扩展目录, 已装的扩展, 设置文件)
```

1. 读索引；
2. 按 id 找条目 —— **没有就说**「市场 X 里没有扩展 Y」；
3. 下载 zip、拆开、装进扩展目录（走的是平常那条路：`download.rs` → `package.rs`）；
4. **装好了才**把「这个扩展是从哪个市场来的」写进设置文件。

第 4 步在第 3 步**之后**，是这个顺序的重要理由：

> **下载失败不留下任何东西** —— 既没有装了一半的扩展，
> 也没有一条「它是从哪儿来的」的记录。

如果第 3 步成功了、第 4 步写不进去，编辑器会**明说**：
「扩展 X 已经装好了，但它的来源记不下来：…」。

### 升级已装的扩展

```
upgrade_from_registry(市场地址, 扩展 id, 扩展目录, 已装的那一个, 设置文件)
```

市场里的版本**比装着的更新**的时候，那一条在市场框里写的是**「可升级」**，
并且把两个版本都写出来（`1.0.0 → 2.0.0`）。回车就是升。

规矩有三条，每一条都是**明说的**：

1. **只有更新的版本才升。** 市场里是同一个版本、或者更旧的版本，
   都**不升**，并且说清楚（「市场里的 X 是 1.0.0，装着的已经是 1.0.0：没有更新的可以升」）。
   更旧的那个版本是**降级**，是另一件事（见下面那一节）。
2. **新的版本先到，旧的后走。** 包先下载、先解到旧版本**旁边**
   （同一个磁盘上的临时文件夹），**新的到位了**才把旧的挪开。
   下载失败、包坏了 —— **装着的那个扩展原封不动**。
   新的挪不进去的时候，旧的**放回原来的地方**。
3. **只升用户目录里的扩展。** 工程里的扩展（`.codeweaver/extensions`）
   是使用者自己的源码，编辑器**不覆盖它**，并且说清楚为什么。

升好了之后：宿主**重启**（新的版本要重新加载），扩展目录里的文件夹还是原来那个。

### 降级已装的扩展

```
downgrade_from_registry(市场地址, 扩展 id, 扩展目录, 已装的那一个, 设置文件)
```

市场里的版本**比装着的更旧**的时候，那一条在市场框里写的是**「可降级」**，
并且把两个版本都写出来（`2.0.0 → 1.0.0`）。回车就是降。

规矩和升级是**同一条路**，只是方向反过来：

1. **只有更旧的版本才降。** 市场里是同一个版本、或者更新的版本，
   都**不降**，并且说清楚（「市场里的 X 是 2.0.0，装着的已经是 1.0.0：没有更旧的可以降」）。
   市场里更新的那个版本是**升级**，不是降级。
2. **要降的那个版本先到，装着的后走。** 和升级一样：包先下载、先解到
   装着的那个扩展**旁边**（同一个磁盘上的临时文件夹），**要降的到位了**
   才把装着的挪开。下载失败、包坏了 —— **装着的那个扩展原封不动**；
   挪不进去的时候，装着的**放回原来的地方**。
3. **只降用户目录里的扩展。** 工程里的扩展（`.codeweaver/extensions`）
   是使用者自己的源码，编辑器**不覆盖它**，并且说清楚为什么。

**降级永远是使用者自己按下的那一下**：市场框里写着「可降级」，回车才降，
**没有自动降级**。状态栏上写的是往哪边走
（「正在从市场 X 把扩展 Y 从 2.0.0 降回 1.0.0…」），
降好了之后说的是「扩展 Y 从市场 X 降好了：…」。
降级好了以后，宿主**重启**，扩展目录里的文件夹还是原来那个。

### 来源记在哪儿

设置的同一个文件（`%APPDATA%\CodeWeaver\extensions.json`）现在多了一项：

```json
{
  "disabled": ["codeweaver.rust-tools"],
  "sources": { "codeweaver.rust-tools": "https://example.org/index.json" }
}
```

- `sources` 是**扩展 id → 市场地址**；
- **没写进去的扩展不是从市场来的**：它是自己放进去的，或者是工程里的；
- 没有 `sources` 这一项的老文件**照样读**（那时候的扩展都是自己放进去的）。

可以问的问题：

- `Store::source_of(id)` —— 这个扩展是从哪个市场来的？
- `Store::markets()` —— 已装的扩展来自**哪些**市场（同一个市场只说一次）？

**扩展被卸掉的时候，它的那一条来源记录也一起没**（`store::forget_source`）。
扩展不在了还留着它，市场里就挂着一个并不存在的名字。
读不出来的设置文件**不会被写盖**：那里的开关是使用者的东西，写坏了要使用者自己看。

**市场里的扩展能按分类筛**。索引里的 `categories` 会被读进来，市场浏览界面里
**Tab 在“所有分类”和每一个分类之间轮着换**，列表只留那个分类里的扩展；
框上面写着现在是哪个分类，打字筛选和分类筛选是叠在一起的。

---

## 六、当前未实现（这一节是契约的一部分）

**下面这些今天没有做。写扩展的人不要指望它们。**

**这一节现在是空的**：这里曾经列着五件事，它们都已经做了，所以这一节下面
没有表格。五件事各自在下面那一节里说了它们是什么样子：

| 曾经列在这里的事 | 现在在哪一节 |
|---|---|
| 降级已装的扩展 | 五、扩展市场 |
| 扩展起语言服务器 | 二、清单（贡献点）/ 三、扩展能用什么 |
| 扩展带一门新语言 | 二、清单（贡献点）/ 三、扩展能用什么 |
| 扩展带一个新语法 | 二、清单（贡献点）/ 三、扩展能用什么 |
| Wasm 模块的 CPU 与内存限额 | 四、生命周期与隔离边界 |

规矩只有一条：**只写代码里已经有的**。想加的东西，先去改代码，
再回来改这份文件——所以这一节空了，是因为代码里有了，不是因为忘了写。

---

## 七、冻结检查

`crates/extensions/tests/freeze.rs` 把这份契约钉住：

- API 版本号就是 `0.4.0`；
- 清单的三个必填字段缺了，报的错**一字不改**地钉住；
- 不认识的字段是**忽略**，钉住；
- 图标是**字形名或者图片路径**，读进来；不是名字也不是路径的，报的错**一字不改**地钉住；
- 版本范围的判定：兼容 / 不兼容 / 非法版本号，钉住具体值；
- 权限白名单的名字和顺序、以及「实现了哪些」，钉住；
- 白名单外的权限被拒，钉住；**每一个白名单里的权限编辑器都做了**，钉住。

改契约之前，先改这份检查——它会告诉你哪里对不上了。
