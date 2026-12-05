# 扩展 API（冻结契约 v0.1）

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
| `crates/extensions/src/registry.rs` | 市场：读索引、按 id 装 |
| `crates/extensions/src/store.rs` | 记住哪些扩展是关着的、哪些扩展是从哪个市场来的 |
| `crates/extension-host/src/protocol.rs` | 编辑器和 host 之间说的话（JSON-RPC） |
| `crates/platform/src/services/extension_host.rs` | 哪些命令属于哪个扩展、哪些能做 |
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
| `0.1.0` | 现在 | 第一版冻结：清单字段、能力白名单、生命周期、市场索引格式 |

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
    }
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
| `icon` | 字符串 | 否 | 扩展自己的图标：**图标字体里的字形名**，比如 `"beaker"`（见下） | 不是名字就整个清单不用；名字不认识只是不用这个图标 |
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

还有几条**容器和菜单的规矩**：

- **侧边栏只有一个容器**：`sidebar`。放进别的容器（比如 `panel`）会让整个清单不用，
  并且把那个容器的名字说出来。
- **菜单只有一个**：`view/title`（视图的标题栏）。放进别的菜单（比如 `editor/context`）
  同样会让整个清单不用，并且把那个菜单的名字说出来。
- **`when` 今天只认一种写法**：`view == 视图的 id`。别的写法（比如 `editorLangId == rust`）
  会让整个清单不用，**而且把原话抄出来给人看**。VS Code 的条件语言大得多，
  假装懂它会把按钮放错地方。

### 清单是严格的：错一处，整个清单不用

清单里有一处不对，**整个清单都不用了** —— 不是「能用的部分照用」。编辑器会：

1. 把所有错处**一条一条**列出来（不是只说第一条）；
2. 不把这个扩展当成扩展（`Loaded::manifest` 是空的）。

所以扩展作者改完清单，应该看到的是**一份错处清单**，而不是一句「加载失败」。

### 扩展自己的图标：`icon`

扩展可以带一个**自己的图标**：清单里写一个**字形名**，编辑器画那个字形。

```json
{ "name": "rust-tools", "icon": "beaker" }
```

- 字形名是**编辑器图标字体（Codicons）里的名字**：`beaker`、`rocket`、`gear`、
  `symbol-file`…… 一共 630 个。名字就是字体自己的名字，一个字不多一个字不少。
- 它画在**扩展的视图旁边**（活动栏上）：扩展的视图画的是扩展自己的图标，
  一眼能看出这个视图是谁的。
- **字体里没有这个名字不是错**：扩展照样是扩展，编辑器**明说**
  「扩展 X 的图标 Y 图标字体里没有」，然后画扩展的图标。
- **写图片路径（`"./icon.png"`）现在还不支持** —— 见第六节。
  写了这样一个路径，编辑器**不认识它**，会画扩展的图标。

图标字体的名字是**字体的文件自己说的**（`codicon.ttf` 的 `post`/`cmap` 表），
不是谁手抄的：字体换了，名字跟着换。

### 不认识的字段怎么办：**忽略**

清单里写了编辑器不认识的东西 —— 顶层的（比如 `"iconPath"`），
或者 `contributes` 里的（比如 `"grammars"`）—— **一律忽略，不报错**。

这是**故意**的：扩展是给别人写的，写清单的人可能用的是更新版本的编辑器。
忽略不认识的东西，扩展就能在新旧两边都跑起来。

但有两条例外，**不认识的字段不等于随便写**：

- `contributes.views` 里的**容器名**和 `contributes.menus` 里的**菜单名**：不认识就是错
  （只有 `sidebar` 和 `view/title` 这两个）。
- `contributes.commands` / `views` / `menus` **里面每一项的字段名**：不认识的就是错。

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
| **自己的图标** | ✅ 已经实现 | 顶层 `icon`：图标字体里的**字形名**。画在扩展的视图旁边（活动栏上） |
| 主题 | ❌ **未实现** | `contributes.themes` 被忽略，没有效果 |
| 语言 | ❌ **未实现** | `contributes.languages` 被忽略，没有效果 |
| 代码片段 | ❌ **未实现** | `contributes.snippets` 被忽略，没有效果 |
| 语法 | ❌ **未实现** | `contributes.grammars` 被忽略，没有效果 |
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
| **起进程** | ❌ **未实现** | 协议里没有这个方法。编辑器不会替扩展起任何进程 |
| **访问网络** | ❌ **未实现** | 协议里没有这个方法。编辑器不会替扩展发任何请求 |

### 权限名

白名单里的名字（`compat::PERMISSIONS`）：

| 权限 | 状态 | 覆盖的协议消息 |
|---|---|---|
| `contributes.commands` | ✅ | — |
| `contributes.views` | ✅ | — |
| `contributes.menus` | ✅ | — |
| `workspace.read` | ✅ | `workspace/workspaceFolders`、`workspace/readFile` |
| `workspace.write` | ✅ | `workspace/writeFile`、`workspace/editFile` |
| `editor.read` | ✅ | `editor/activeFile` |
| `editor.write` | ✅ | `editor/replaceSelection`、`editor/setSelection` |
| `view.write` | ✅ | `view/setItems` |
| `contributes.themes` | ❌ 预留 | — |
| `contributes.languages` | ❌ 预留 | — |
| `contributes.snippets` | ❌ 预留 | — |
| `contributes.grammars` | ❌ 预留 | — |
| `process.spawn` | ❌ 预留 | — |
| `network.http` | ❌ 预留 | — |

**白名单是边界，不是请求。** 扩展**不能声明**权限：清单里**没有** `permissions` 字段。
白名单说的是**编辑器允许什么**，越界的东西编辑器直接不答应：

- 白名单里**没有**的名字 → 拒（"白名单里没有的权限"）；
- 白名单里有、但**还没实现**的名字 → 也拒（"编辑器还不支持"）。

代码：`compat::check_permissions`、`compat::permission_of_method`。

> 运行时真正把关的地方是**消息名**：编辑器只回答它认识的消息
> （`platform/src/services/extension_host.rs` 的 `answer_of`），别的消息一律拒。

### 别的扩展（`crates/zed-extension-api`）

仓库里还有 `crates/zed-extension-api`——那是一套 **WASM/WIT** 的 API，给用 Rust 写
WASM 组件的扩展作者用，跟这份契约**不是一回事**。

**它今天没有接进编辑器**：仓库里没有任何一个编辑器 crate 依赖它。本文件说的
是**清单扩展**这一套（`extension.json` + JSON-RPC 的 host），那一套**不在 v0.1 契约里**。

---

## 四、生命周期与隔离边界

### 五个阶段

| 阶段 | 今天是什么样 | 代码 |
|---|---|---|
| **发现** | 扫两个文件夹：用户的（`%APPDATA%\CodeWeaver\extensions`）和工程的（`<根>\.codeweaver\extensions`）。**先读到的那个赢**，后读到的同名扩展被跳过，并且说清楚是哪两份 | `discovery.rs` 的 `discover` |
| **激活** | 编辑器把**开着而且有 `main`** 的扩展告诉 host（`initialize`）；跑一条命令之前，先请 host 加载这个扩展（`activate`，带着 id、文件夹、程序） | `platform` 的 `specs_of`、`loaded_of` |
| **运行** | 编辑器请 host 跑一条命令（`executeCommand`，带着命令 id 和参数）。host 想要改编辑器的东西，就反过来问编辑器 | `protocol.rs` |
| **停用** | 扩展可以导出 `deactivate()`。编辑器在**关窗口**与**重启 host** 之前，先请 host 停掉每一个**加载过的**扩展（`deactivate`，带着 id、文件夹、程序），**等它回答**之后才停 host。扩展没有 `deactivate` 也行：host 会说它没有可停的东西 | `protocol.rs` 的 `DEACTIVATE`、`session.rs` 的 `shutdown` |
| **卸载** | 把扩展的文件夹删掉。**只删用户目录里的**：工程里的扩展是使用者自己的源码，删了是惊吓，编辑器会拒绝，并且告诉他「关掉就行」 | `install.rs` 的 `uninstall` |

还有一条：**没有 `main` 的扩展起不来**。它的命令会出现在命令面板里，
但按下去会说清楚为什么跑不了，不会什么都不做。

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
- 扩展**不能**让编辑器替它起进程、替它访问网络（协议里没有这两个方法）。

**但是**：隔离的粒度是 **host**，不是扩展。一个 host 装很多个扩展，
所以**一个扩展崩了会带走这个 host 上的别的扩展**，编辑器能做的只是重开 host。

扩展**不能**直接碰文件系统：读和写都得**问**编辑器（`workspace/readFile`、
`workspace/writeFile`、`workspace/editFile`），由编辑器决定给不给、给什么。
协议里没有让扩展自己打开文件的办法。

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
   **这个编辑器不做降级。**
2. **新的版本先到，旧的后走。** 包先下载、先解到旧版本**旁边**
   （同一个磁盘上的临时文件夹），**新的到位了**才把旧的挪开。
   下载失败、包坏了 —— **装着的那个扩展原封不动**。
   新的挪不进去的时候，旧的**放回原来的地方**。
3. **只升用户目录里的扩展。** 工程里的扩展（`.codeweaver/extensions`）
   是使用者自己的源码，编辑器**不覆盖它**，并且说清楚为什么。

升好了之后：宿主**重启**（新的版本要重新加载），扩展目录里的文件夹还是原来那个。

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

| # | 没做的 | 今天是什么样 |
|---|---|---|
| 1 | **注册主题 / 语言 / 片段 / 语法** | 清单里写了就被忽略，没有效果 |
| 2 | **扩展声明权限** | 清单里没有 `permissions` 字段。白名单是编辑器的边界，不是扩展的请求 |
| 3 | **起进程** | 协议里没有这个方法 |
| 4 | **访问网络** | 协议里没有这个方法 |
| 5 | **每个扩展一个进程** | 隔离的粒度是 host。一个扩展崩了会带走同一个 host 上的别的扩展 |
| 6 | **图标文件（PNG / SVG）** | `icon` 现在只认**图标字体里的字形名**。写图片路径（`"./icon.png"`）不会被画出来，编辑器画扩展的图标 |
| 7 | **降级已装的扩展** | 升级只往新的走。市场里的版本不比装着的新的，就**不升** |
| 8 | **语言服务器、调试适配器** | 这两样不在 v0.1 契约里。仓库里的 `crates/zed-extension-api`（WASM/WIT）是另一套，而且**没有接进编辑器** |

---

## 七、冻结检查

`crates/extensions/tests/freeze.rs` 把这份契约钉住：

- API 版本号就是 `0.1.0`；
- 清单的三个必填字段缺了，报的错**一字不改**地钉住；
- 不认识的字段是**忽略**，钉住；
- 图标是**字形名**，读进来；不是名字的，报的错**一字不改**地钉住；
- 版本范围的判定：兼容 / 不兼容 / 非法版本号，钉住具体值；
- 权限白名单的名字和顺序、以及「实现了哪些」，钉住；
- 白名单外的权限被拒、还没实现的权限被拒，钉住。

改契约之前，先改这份检查——它会告诉你哪里对不上了。
