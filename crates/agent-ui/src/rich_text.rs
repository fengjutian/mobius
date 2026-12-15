//! Deterministic Markdown blocks used by the native conversation renderer.

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    Code(String, String),
    Quote(Vec<Inline>),
    ListItem(bool, Vec<Inline>),
    Rule,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Inline {
    Text(String),
    Strong(String),
    Emphasis(String),
    Code(String),
    Link {
        label: String,
        target: String,
    },
    File {
        label: String,
        path: String,
        line: Option<usize>,
    },
}

pub fn parse(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        if let Some(language) = line.strip_prefix("```") {
            let mut text = String::new();
            for code in lines.by_ref() {
                if code == "```" {
                    break;
                }
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(code);
            }
            blocks.push(Block::Code(language.trim().to_owned(), text));
        } else if line.trim().is_empty() {
            continue;
        } else if line.trim() == "---" {
            blocks.push(Block::Rule);
        } else if let Some(rest) = line.strip_prefix("### ") {
            blocks.push(Block::Heading(3, parse_inline(rest)));
        } else if let Some(rest) = line.strip_prefix("## ") {
            blocks.push(Block::Heading(2, parse_inline(rest)));
        } else if let Some(rest) = line.strip_prefix("# ") {
            blocks.push(Block::Heading(1, parse_inline(rest)));
        } else if let Some(rest) = line.strip_prefix("> ") {
            blocks.push(Block::Quote(parse_inline(rest)));
        } else if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            blocks.push(Block::ListItem(false, parse_inline(rest)));
        } else if let Some((number, rest)) = line.split_once(". ")
            && number.chars().all(|ch| ch.is_ascii_digit())
        {
            blocks.push(Block::ListItem(true, parse_inline(rest)));
        } else {
            blocks.push(Block::Paragraph(parse_inline(line)));
        }
    }
    blocks
}

pub fn parse_inline(text: &str) -> Vec<Inline> {
    let mut result = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let Some((at, marker)) = next_marker(rest) else {
            result.push(Inline::Text(rest.to_owned()));
            break;
        };
        if at > 0 {
            result.push(Inline::Text(rest[..at].to_owned()));
            rest = &rest[at..];
        }
        if marker == "**"
            && let Some(end) = rest[2..].find("**")
        {
            result.push(Inline::Strong(rest[2..2 + end].to_owned()));
            rest = &rest[end + 4..];
        } else if marker == "`"
            && let Some(end) = rest[1..].find('`')
        {
            result.push(Inline::Code(rest[1..1 + end].to_owned()));
            rest = &rest[2 + end..];
        } else if marker == "["
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close + 2..].find(')')
        {
            let label = &rest[1..close];
            let target = &rest[close + 2..close + 2 + end];
            result.push(link_or_file(label, target));
            rest = &rest[close + end + 3..];
        } else if marker == "*"
            && let Some(end) = rest[1..].find('*')
        {
            result.push(Inline::Emphasis(rest[1..1 + end].to_owned()));
            rest = &rest[2 + end..];
        } else {
            result.push(Inline::Text(marker.to_owned()));
            rest = &rest[marker.len()..];
        }
    }
    result
}

fn next_marker(text: &str) -> Option<(usize, &'static str)> {
    ["**", "`", "[", "*"]
        .into_iter()
        .enumerate()
        .filter_map(|(order, marker)| text.find(marker).map(|at| (at, order, marker)))
        .min_by_key(|(at, order, _)| (*at, *order))
        .map(|(at, _, marker)| (at, marker))
}

fn link_or_file(label: &str, target: &str) -> Inline {
    let candidate = target.strip_prefix("file://").unwrap_or(target);
    let (path, line) = candidate
        .rsplit_once(':')
        .map_or((candidate, None), |(path, line)| (path, line.parse().ok()));
    if target.starts_with("file://") || target.starts_with('/') || target.contains('\\') {
        Inline::File {
            label: label.to_owned(),
            path: path.to_owned(),
            line,
        }
    } else {
        Inline::Link {
            label: label.to_owned(),
            target: target.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markdown_has_semantic_blocks() {
        let blocks = parse("# Title\n- item\n```rust\nfn main() {}\n```");
        assert!(matches!(blocks[0], Block::Heading(1, _)));
        assert!(matches!(blocks[1], Block::ListItem(false, _)));
        assert!(matches!(&blocks[2], Block::Code(language, _) if language == "rust"));
    }
    #[test]
    fn file_locations_survive() {
        let inline = parse_inline("open [main](file:///src/main.rs:12) and **run**");
        assert!(
            inline
                .iter()
                .any(|item| matches!(item, Inline::File { line: Some(12), .. }))
        );
        assert!(inline.iter().any(|item| matches!(item, Inline::Strong(_))));
    }
}
