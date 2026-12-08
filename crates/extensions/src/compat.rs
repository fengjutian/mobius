//! The rules of the extension API that are frozen.
//!
//! Two things live here, and both of them are **contract**: they say how the
//! editor reads a thing, and the editor does not change the rules without
//! changing the version of the API.
//!
//! * **The version of the API** — [`API_VERSION`] — and the version of the
//!   editor that speaks it, [`EDITOR_VERSION`].
//! * **The version constraint** of an extension: the `engines.codeweaver` of
//!   the manifest is a range, and [`compatibility`] says whether this editor
//!   is inside it.
//! * **The capabilities** an extension may use: [`PERMISSIONS`] is the whole
//!   list, and [`check_permissions`] refuses everything outside it.
//!
//! Nothing here reads a file or starts a process: the rules are read and
//! asked about, so that every one of them can be checked without an editor.

use std::fmt::Display;

/// The version of the extension API this editor speaks.
///
/// This is the version of the **contract**, not of the editor: the editor
/// changes its own version every few weeks, and an extension that says
/// `>=0.10.0` keeps working. The contract version only moves when a rule of
/// the contract moves, and that is a breaking change (see `docs/EXTENSION_API.md`).
///
/// It is `0.4.0` since the manifest learned three things: an extension may
/// bring a **language of its own** (with the grammar that reads it), it may
/// bring a **language server** of its own, and the market may **downgrade**
/// an extension that is installed. Every one of them is a field that is
/// **optional**, so every extension of `0.3.0` still runs the way it did.
pub const API_VERSION: &str = "0.4.0";

/// The version of the editor itself.
///
/// It is the version the `engines.codeweaver` of an extension is held against.
pub const EDITOR_VERSION: &str = env!("CARGO_PKG_VERSION");

/// A version: `major.minor.patch`.
///
/// The shape is the one the manifest asks for: exactly three numbers, no
/// pre-release part and no build part. `1.2.3-rc1` is **not** a version here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    /// The main number.
    pub major: u64,
    /// The middle number.
    pub minor: u64,
    /// The last number.
    pub patch: u64,
}

impl Version {
    /// Reads a version out of text.
    ///
    /// A text that is not `major.minor.patch` is **refused with the reason**:
    /// a version that cannot be read cannot be compared, and saying so is
    /// better than guessing what it was meant to be.
    pub fn parse(text: &str) -> Result<Version, String> {
        let text = text.trim();
        let parts: Vec<&str> = text.split('.').collect();
        if parts.len() != 3 {
            return Err(format!("版本号 {text} 不是「主.次.修订」这样三个数字"));
        }
        let mut numbers = [0u64; 3];
        for (index, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.chars().all(|character| character.is_ascii_digit()) {
                return Err(format!("版本号 {text} 的第 {} 段不是数字", index + 1));
            }
            numbers[index] = part
                .parse::<u64>()
                .map_err(|_| format!("版本号 {text} 的第 {} 段太大了", index + 1))?;
        }
        Ok(Version {
            major: numbers[0],
            minor: numbers[1],
            patch: numbers[2],
        })
    }
}

impl Display for Version {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Reads a version out of text.
pub fn parse_version(text: &str) -> Result<Version, String> {
    Version::parse(text)
}

/// The ways two versions can be held against one another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// `>=`: not older than.
    GreaterOrEqual,
    /// `>`: newer than.
    Greater,
    /// `<=`: not newer than.
    LessOrEqual,
    /// `<`: older than.
    Less,
    /// `=`: exactly this one.
    Equal,
    /// `^`: the same main number, and no older than this.
    Caret,
    /// `~`: the same main and middle number, and no older than this.
    Tilde,
}

impl Op {
    /// The comparison symbols, longest first: a `>=` must not be read as a `>`.
    const SYMBOLS: &'static [(&'static str, Op)] = &[
        (">=", Op::GreaterOrEqual),
        ("<=", Op::LessOrEqual),
        (">", Op::Greater),
        ("<", Op::Less),
        ("=", Op::Equal),
        ("^", Op::Caret),
        ("~", Op::Tilde),
    ];

    /// The symbol the comparison is written with.
    pub fn symbol(self) -> &'static str {
        Op::SYMBOLS
            .iter()
            .find(|(_, op)| *op == self)
            .map(|(symbol, _)| *symbol)
            .unwrap_or("=")
    }

    /// What the comparison says, in the words a person reads.
    pub fn says(self) -> &'static str {
        match self {
            Op::GreaterOrEqual => "大于等于",
            Op::Greater => "大于",
            Op::LessOrEqual => "小于等于",
            Op::Less => "小于",
            Op::Equal => "等于",
            Op::Caret => "同一个主版本（^）",
            Op::Tilde => "同一个次版本（~）",
        }
    }
}

/// One comparison of a version range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparator {
    /// How the two versions are held against one another.
    pub op: Op,
    /// The version the comparison is about.
    pub version: Version,
}

impl Comparator {
    /// The version that ends a `^` range.
    ///
    /// `^1.2.3` ends at `2.0.0`, `^0.2.3` at `0.3.0` and `^0.0.3` at
    /// `0.0.4`: the smaller the number on the left, the more careful the
    /// range is.
    fn the_end_of_a_caret(version: &Version) -> Version {
        if version.major > 0 {
            Version {
                major: version.major + 1,
                minor: 0,
                patch: 0,
            }
        } else if version.minor > 0 {
            Version {
                major: 0,
                minor: version.minor + 1,
                patch: 0,
            }
        } else {
            Version {
                major: 0,
                minor: 0,
                patch: version.patch + 1,
            }
        }
    }

    /// The version that ends a `~` range.
    fn the_end_of_a_tilde(version: &Version) -> Version {
        Version {
            major: version.major,
            minor: version.minor + 1,
            patch: 0,
        }
    }

    /// Whether the version is inside this comparison.
    pub fn matches(&self, version: &Version) -> bool {
        match self.op {
            Op::GreaterOrEqual => version >= &self.version,
            Op::Greater => version > &self.version,
            Op::LessOrEqual => version <= &self.version,
            Op::Less => version < &self.version,
            Op::Equal => version == &self.version,
            Op::Caret => {
                version >= &self.version && version < &Comparator::the_end_of_a_caret(&self.version)
            }
            Op::Tilde => {
                version >= &self.version && version < &Comparator::the_end_of_a_tilde(&self.version)
            }
        }
    }

    /// What is wrong, when the version is not inside this comparison.
    pub fn says_why_not(&self, version: &Version) -> String {
        format!(
            "扩展要 {}{}，编辑器是 {version}",
            self.op.symbol(),
            self.version
        )
    }
}

/// A range of versions: several comparisons that all have to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constraint {
    /// The text the range was read out of.
    pub text: String,
    /// The comparisons of the range.
    pub comparators: Vec<Comparator>,
}

impl Constraint {
    /// Whether the version is inside the range.
    pub fn matches(&self, version: &Version) -> bool {
        self.comparators
            .iter()
            .all(|comparator| comparator.matches(version))
    }

    /// Why the version is not inside the range, when it is not.
    ///
    /// The **first** comparison that does not hold is the one that is said:
    /// one reason is enough, and the first one is the one a person can act on.
    pub fn says_why_not(&self, version: &Version) -> String {
        self.comparators
            .iter()
            .find(|comparator| !comparator.matches(version))
            .map(|comparator| comparator.says_why_not(version))
            .unwrap_or_else(|| format!("编辑器是 {version}"))
    }
}

/// Reads a version range out of text.
///
/// The range is a list of comparisons, separated by spaces or commas, and
/// **all** of them have to hold:
///
/// ```text
/// >=0.10.0
/// >=0.10.0 <0.13.0
/// ^0.12.0, !=0.12.3
/// ```
///
/// The comparisons that are understood are `>=`, `>`, `<=`, `<`, `=`, `^` and
/// `~`. A version without a symbol in front of it means `=`.
pub fn parse_constraint(text: &str) -> Result<Constraint, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("版本约束是空的".to_owned());
    }
    let tokens: Vec<&str> = text
        .split(|character: char| character.is_whitespace() || character == ',')
        .filter(|token| !token.is_empty())
        .collect();
    let mut comparators: Vec<Comparator> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        index += 1;
        // A symbol that stands on its own belongs to the number after it.
        let (op, rest) = if Op::SYMBOLS.iter().any(|(symbol, _)| *symbol == token) {
            let Some(next) = tokens.get(index) else {
                return Err(format!("版本约束 {text} 的 {token} 后面没有版本号"));
            };
            index += 1;
            (
                Op::SYMBOLS
                    .iter()
                    .find(|(symbol, _)| *symbol == token)
                    .map(|(_, op)| *op)
                    .expect("the symbol is one of them"),
                *next,
            )
        } else {
            match Op::SYMBOLS
                .iter()
                .find(|(symbol, _)| token.starts_with(symbol))
            {
                Some((symbol, op)) => (*op, &token[symbol.len()..]),
                None => (Op::Equal, token),
            }
        };
        let version = Version::parse(rest)
            .map_err(|reason| format!("版本约束 {text} 里的版本号不对：{reason}"))?;
        comparators.push(Comparator { op, version });
    }
    if comparators.is_empty() {
        return Err(format!("版本约束 {text} 里没有一条比较"));
    }
    Ok(Constraint {
        text: text.to_owned(),
        comparators,
    })
}

/// Whether an extension may run in this editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compatibility {
    /// The editor is inside the range the extension asks for.
    Compatible,
    /// The editor is outside it, and this is why.
    NotCompatible {
        /// What is wrong, in the words a person reads.
        reason: String,
    },
}

/// Whether the editor is inside the range the extension asks for.
///
/// The editor version is the version of the editor itself; the constraint is
/// the `engines.codeweaver` of the manifest.
///
/// A constraint or a version that cannot be read is an **error**: the answer
/// is not "no", it is "this cannot be told".
pub fn compatibility(constraint: &str, editor_version: &str) -> Result<Compatibility, String> {
    let constraint = parse_constraint(constraint)?;
    let version = Version::parse(editor_version)?;
    if constraint.matches(&version) {
        Ok(Compatibility::Compatible)
    } else {
        Ok(Compatibility::NotCompatible {
            reason: constraint.says_why_not(&version),
        })
    }
}

/// Whether the editor is inside the range the extension asks for.
///
/// See [`compatibility`]: this is the same answer, in a shorter shape.
pub fn is_compatible(constraint: &str, editor_version: &str) -> Result<bool, String> {
    Ok(matches!(
        compatibility(constraint, editor_version)?,
        Compatibility::Compatible
    ))
}

/// One thing an extension may ask the editor for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permission {
    /// The name of the permission.
    pub name: &'static str,
    /// What it means, in the words a person reads.
    pub summary: &'static str,
    /// Whether the editor does this today.
    pub implemented: bool,
    /// The messages of the host protocol it covers.
    ///
    /// A method that is not in the list is **not** something an extension may
    /// use: the editor refuses a message it does not know.
    pub methods: &'static [&'static str],
}

/// Everything an extension may ask the editor for.
///
/// The list is the **contract**: a name that is not in it is not something an
/// extension may ask for, and the editor refuses it. An entry with
/// `implemented: false` is a name that is **reserved** — the contract has
/// the room for it, but the editor does not do it yet, and it says so rather
/// than pretending.
pub const PERMISSIONS: &[Permission] = &[
    Permission {
        name: "contributes.commands",
        summary: "在命令面板里注册命令",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "contributes.views",
        summary: "在侧边栏里注册视图",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "contributes.menus",
        summary: "在视图标题栏里注册菜单项",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "contributes.themes",
        summary: "注册主题",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "contributes.languages",
        summary: "注册语言，可以是编辑器不认识的一门新语言",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "contributes.languageServers",
        summary: "带一个语言服务器来",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "contributes.snippets",
        summary: "注册代码片段",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "contributes.grammars",
        summary: "注册语法",
        implemented: true,
        methods: &[],
    },
    Permission {
        name: "workspace.read",
        summary: "读工作区的文件和根目录",
        implemented: true,
        methods: &["workspace/workspaceFolders", "workspace/readFile"],
    },
    Permission {
        name: "workspace.write",
        summary: "写工作区的文件",
        implemented: true,
        methods: &["workspace/writeFile", "workspace/editFile"],
    },
    Permission {
        name: "editor.read",
        summary: "读当前打开的文件",
        implemented: true,
        methods: &["editor/activeFile"],
    },
    Permission {
        name: "editor.write",
        summary: "改当前打开的文件",
        implemented: true,
        methods: &["editor/replaceSelection", "editor/setSelection"],
    },
    Permission {
        name: "view.write",
        summary: "往自己的视图里放条目",
        implemented: true,
        methods: &["view/setItems"],
    },
    Permission {
        name: "process.spawn",
        summary: "让编辑器起一个进程",
        implemented: true,
        methods: &["process/spawn"],
    },
    Permission {
        name: "network.http",
        summary: "让编辑器替它访问网络",
        implemented: true,
        methods: &["network/http"],
    },
];

/// The permission of that name, when the contract has one.
pub fn permission(name: &str) -> Option<&'static Permission> {
    PERMISSIONS.iter().find(|one| one.name == name)
}

/// The permissions the editor really has.
///
/// These are the ones an extension may actually use.
pub fn implemented_permissions() -> Vec<&'static str> {
    PERMISSIONS
        .iter()
        .filter(|one| one.implemented)
        .map(|one| one.name)
        .collect()
}

/// The permission a message of the host protocol belongs to.
pub fn permission_of_method(method: &str) -> Option<&'static Permission> {
    PERMISSIONS.iter().find(|one| one.methods.contains(&method))
}

/// Refuses everything that is not a permission the editor really has.
///
/// A name that is not in the contract at all and a name that is in it but not
/// implemented are two different mistakes, and they are said apart: the first
/// one is a name nobody knows, the second one is something the editor does
/// not do **yet**.
pub fn check_permissions(requested: &[String]) -> Result<(), String> {
    for name in requested {
        let Some(one) = permission(name) else {
            return Err(format!(
                "扩展要了一个白名单里没有的权限：{name}（编辑器只给这些：{}）",
                implemented_permissions().join("、")
            ));
        };
        if !one.implemented {
            return Err(format!("编辑器还不支持这个权限：{name}（{}）", one.summary));
        }
    }
    Ok(())
}
