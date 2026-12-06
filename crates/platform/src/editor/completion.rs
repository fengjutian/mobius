//! The completions the language server offered.
//!
//! The list floats under the caret. It is drawn like the find bar: a block
//! of colour with the text on top of it.

use codeweaver_editor_core::Editor;
use codeweaver_lsp::protocol::CompletionItem;
use codeweaver_render::{FrameScene, Rect, TextFamily, TextStyle};
use codeweaver_text::{Buffer, TextOffset};
use codeweaver_ui::TextMeasurer;
use std::io::Write;
use std::process::{Command, Stdio};

use crate::theme::Palette;

fn expand_vscode_snippet(source: &str) -> anyhow::Result<(String, Vec<SnippetPlaceholder>)> {
    const PARSER: &str = include_str!("../../../../vendor/vscode-snippet/snippetParser.cjs");
    const BRIDGE: &str = r#"
const snippet = new exports.SnippetParser().parse(source);
const text = snippet.toString();
const bytes = end => Buffer.byteLength(text.slice(0, end), 'utf8');
// Every placeholder, by its number: the first one with that number is the
// one the person fills in, and the others are copies of it. The numbers are
// the order they are filled in: 1 is the first, and 0 is the place where the
// caret ends up when there is nothing left.
const seen = new Map();
for (const placeholder of snippet.placeholders) {
    if (seen.has(placeholder.index)) continue;
    const start = snippet.offset(placeholder);
    const value = placeholder.toString();
    seen.set(placeholder.index, [placeholder.index, bytes(start), bytes(start + value.length)]);
}
const placeholders = [...seen.values()].sort((a, b) => a[0] - b[0]);
console.log(JSON.stringify([text, placeholders]));
"#;
    let mut command = Command::new("node");
    command.arg("-")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    use anyhow::Context;
    let mut child = command.spawn().context("无法启动 Node.js snippet 解析器")?;
    let script = format!("const source = {};\n{PARSER}\n{BRIDGE}", serde_json::to_string(source)?);
    let written = child.stdin.take().expect("piped stdin").write_all(script.as_bytes());
    let output = child.wait_with_output()?;
    anyhow::ensure!(output.status.success(), "Node snippet parser exited with {}", output.status);
    written?;
    let (text, placeholders): (String, Vec<(i64, usize, usize)>) =
        serde_json::from_slice(&output.stdout)?;
    Ok((
        text,
        placeholders
            .into_iter()
            .map(|(index, start, end)| SnippetPlaceholder { index, start, end })
            .collect(),
    ))
}

/// One placeholder of a snippet.
///
/// A placeholder is a place in the text that the person fills in: the caret
/// stands in it, and what is typed stands in it instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnippetPlaceholder {
    /// The number of the placeholder.
    ///
    /// The first one is 1. The number 0 is the place where the caret ends up
    /// when there is nothing left to fill in.
    pub index: i64,
    /// Where the placeholder starts, in the bytes of the document.
    pub start: usize,
    /// Where it ends.
    pub end: usize,
}

/// The placeholders of a snippet that is being filled in.
///
/// The tab key walks through them: the caret goes to the next one, the text
/// that is typed stands in it instead, and the placeholders after it move
/// along with the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetSession {
    placeholders: Vec<SnippetPlaceholder>,
    /// Which placeholder the caret is in, counted from the first one.
    current: usize,
}

impl SnippetSession {
    /// Starts a session for the placeholders of a snippet.
    ///
    /// The placeholders are in the bytes of the document. A snippet without
    /// placeholders has no session: there is nothing to walk through.
    pub fn new(placeholders: Vec<SnippetPlaceholder>) -> Option<Self> {
        if placeholders.is_empty() {
            return None;
        }
        // The caret stands in the first place that is to be filled in: the
        // one with the smallest number above zero, or the last one when
        // there is none.
        let current = placeholders
            .iter()
            .position(|placeholder| placeholder.index > 0)
            .unwrap_or(placeholders.len() - 1);
        Some(SnippetSession {
            placeholders,
            current,
        })
    }

    /// The placeholders, in the order they are filled in.
    pub fn placeholders(&self) -> &[SnippetPlaceholder] {
        &self.placeholders
    }

    /// Which placeholder the caret is in, counted from the first one.
    pub fn current(&self) -> usize {
        self.current
    }

    /// The next placeholder: the caret goes there.
    ///
    /// The last one stays the last one: the tab key does not go past the end
    /// of the snippet.
    pub fn next(&mut self) -> Option<(usize, usize)> {
        if self.current + 1 < self.placeholders.len() {
            self.current += 1;
        }
        self.placeholders.get(self.current).map(|p| (p.start, p.end))
    }

    /// The placeholder before this one: the caret goes there.
    pub fn previous(&mut self) -> Option<(usize, usize)> {
        self.current = self.current.saturating_sub(1);
        self.placeholders.get(self.current).map(|p| (p.start, p.end))
    }

    /// Moves the placeholders along with the text that changed.
    ///
    /// The text of the document moves the placeholders: what is typed in one
    /// of them makes the ones after it stand further along.
    ///
    /// The caret says where the text changed, and the delta says how much
    /// longer or shorter the document became.
    pub fn shift(&mut self, caret: usize, delta: isize) {
        for placeholder in &mut self.placeholders {
            if placeholder.start >= caret {
                placeholder.start = moved(placeholder.start, delta);
                placeholder.end = moved(placeholder.end, delta);
            } else if placeholder.end > caret {
                // The caret is inside this placeholder: the text was typed in
                // it, and it ends where the caret is.
                placeholder.end = caret;
            }
        }
    }
}

/// A place in the text after the text has moved.
fn moved(place: usize, delta: isize) -> usize {
    (place as isize + delta).max(0) as usize
}

/// The width of the list.
const WIDTH: f32 = 360.0;
/// The height of one item of the list.
const ITEM_HEIGHT: f32 = 24.0;
/// How many items are shown at once.
const VISIBLE: usize = 10;
/// The padding around the items.
const PADDING: f32 = 6.0;

/// The completions that are on offer, and the one that is picked.
pub struct CompletionPopup {
    items: Vec<CompletionItem>,
    /// Which item is picked, counted from the first one.
    selected: usize,
    /// The byte offset where the word that is being completed starts.
    start: usize,
}

impl CompletionPopup {
    /// Makes a list, or nothing when the server had nothing to offer.
    pub fn new(items: Vec<CompletionItem>, start: usize) -> Option<Self> {
        if items.is_empty() {
            return None;
        }
        // The server says which item is the one that is wanted: that one is
        // picked when the list opens.
        let selected = items
            .iter()
            .position(|item| item.is_preselected())
            .unwrap_or(0);
        Some(CompletionPopup {
            items,
            selected,
            start,
        })
    }

    /// The items of the list.
    pub fn items(&self) -> &[CompletionItem] {
        &self.items
    }

    /// Which item is picked, counted from the first one.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The item that is picked.
    pub fn selected_item(&self) -> Option<&CompletionItem> {
        self.items.get(self.selected)
    }

    /// Puts the whole text about an item into the list.
    ///
    /// The server sends the items of a list with a short text about them, and
    /// the whole text comes when the item is looked at. The item that is
    /// named is the one that is replaced; the list says whether it was there.
    pub fn resolve(&mut self, label: &str, item: CompletionItem) -> bool {
        let Some(entry) = self.items.iter_mut().find(|entry| entry.label == label) else {
            return false;
        };
        *entry = item;
        true
    }

    /// Picks the item after this one, going round to the first one.
    pub fn select_next(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.items.len();
    }

    /// Picks the item before this one, going round to the last one.
    pub fn select_previous(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.items.len() - 1
        } else {
            self.selected - 1
        };
    }

    /// Puts the picked item into the document.
    ///
    /// The word that is being completed is replaced by the text of the item,
    /// and the caret goes after it.
    ///
    /// A snippet is a text with places in it that the person fills in, and
    /// the answer says where those places are: the tab key walks through
    /// them afterwards.
    pub fn apply(&self, editor: &mut Editor) -> anyhow::Result<Option<SnippetSession>> {
        let Some(item) = self.selected_item() else {
            return Ok(None);
        };
        let (start, end, source) = if let Some(edit) = &item.text_edit {
            use codeweaver_lsp::positions::{offset_at, position_at};
            let start = offset_at(editor.buffer(), edit.range.start)
                .ok_or_else(|| anyhow::anyhow!("invalid completion start"))?;
            let end = offset_at(editor.buffer(), edit.range.end)
                .ok_or_else(|| anyhow::anyhow!("invalid completion end"))?;
            anyhow::ensure!(
                start <= end
                    && position_at(editor.buffer(), start) == edit.range.start
                    && position_at(editor.buffer(), end) == edit.range.end,
                "invalid completion range"
            );
            (start, end, edit.new_text.as_str())
        } else {
            (self.start, editor.caret().0, item.insert_text())
        };
        let (text, placeholders) = if item.insert_text_format == Some(2) {
            expand_vscode_snippet(source)?
        } else {
            (source.to_owned(), Vec::new())
        };
        editor.replace_ranges(vec![TextOffset(start)..TextOffset(end)], &text)?;
        // The places of the snippet are in the text of the snippet; they are
        // in the document once the text is put in.
        let placeholders = placeholders
            .into_iter()
            .map(|placeholder| SnippetPlaceholder {
                index: placeholder.index,
                start: start + placeholder.start,
                end: start + placeholder.end,
            })
            .collect::<Vec<_>>();
        // The caret stands in the first place that is to be filled in: the
        // one with the smallest number above zero, or the last one when
        // there is none.
        let first = placeholders
            .iter()
            .position(|placeholder| placeholder.index > 0)
            .or_else(|| placeholders.len().checked_sub(1));
        if let Some(first) = first {
            editor.select_range(
                TextOffset(placeholders[first].start),
                TextOffset(placeholders[first].end),
            );
        }
        Ok(SnippetSession::new(placeholders))
    }
}

/// The offset where the word before the caret starts.
///
/// The word is what a completion replaces: the letters and the digits that
/// are right in front of the caret.
pub fn word_start(buffer: &Buffer, caret: usize) -> usize {
    let line = buffer.line_of_offset(caret);
    let text = buffer.line_text(line);
    let start = buffer.line_range(line).start.0;
    let column = caret.saturating_sub(start).min(text.len());
    let prefix = &text[..column];
    // The word is the run of letters and digits that ends at the caret.
    let word =
        prefix.trim_end_matches(|character: char| character.is_alphanumeric() || character == '_');
    start + word.len()
}

/// The word before the caret.
pub fn word_before(buffer: &Buffer, caret: usize) -> String {
    let start = word_start(buffer, caret);
    buffer.slice(TextOffset(start)..TextOffset(caret))
}

/// Keeps the items that start with what has been typed, in the order the
/// server wants them.
///
/// The list of a server can hold thousands of items, and the ones that do
/// not match the word in front of the caret are of no use.
///
/// The order of the list is the order of the server: it says which item is
/// the one that is wanted with `sortText`, and that order is kept. The items
/// that have no `sortText` keep the place they came in with.
pub fn matching(items: Vec<CompletionItem>, prefix: &str) -> Vec<CompletionItem> {
    let mut items = if prefix.is_empty() {
        items
    } else {
        let prefix = prefix.to_lowercase();
        items
            .into_iter()
            .filter(|item| item.filter_text().to_lowercase().starts_with(&prefix))
            .collect()
    };
    items.sort_by(|left, right| {
        match (left.sort_text.as_deref(), right.sort_text.as_deref()) {
            (Some(left), Some(right)) => left.cmp(right),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    });
    items
}

/// Draws the list under the caret.
pub fn draw(
    scene: &mut FrameScene,
    viewport: Rect,
    body: Rect,
    popup: &CompletionPopup,
    caret: (f32, f32),
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let items = popup.items();
    let shown = items.len().min(VISIBLE);
    let documentation = popup.selected_item().and_then(CompletionItem::documentation_text);
    let detail_height = documentation.map(|_| 70.0).unwrap_or(0.0);
    let height = shown as f32 * ITEM_HEIGHT + PADDING * 2.0 + detail_height;
    let width = WIDTH.min(body.size.width.max(1.0));

    // The list goes under the caret, unless there is no room for it there.
    let below = body.origin.y + caret.1 + ITEM_HEIGHT;
    let y = if below + height <= body.max_y() {
        below
    } else {
        (body.origin.y + caret.1 - height).max(body.origin.y)
    };
    let x = (body.origin.x + caret.0).min(body.max_x() - width);
    let list = Rect::new(x.max(body.origin.x), y, width, height);

    // The ground of the list: the list floats over the document, so it is a
    // block of colour of its own.
    scene.push_overlay_quad(list, theme.window.widget_background, viewport);
    // The line along the top of the list.
    scene.push_overlay_quad(
        Rect::new(list.origin.x, list.origin.y, list.size.width, 1.0),
        theme.window.widget_border,
        viewport,
    );

    // The item that is picked is the one that stands out.
    let first = popup
        .selected()
        .saturating_sub(shown - 1)
        .min(items.len() - 1);
    for (index, item) in items.iter().enumerate().skip(first).take(shown) {
        let row = index - first;
        let y = list.origin.y + PADDING + row as f32 * ITEM_HEIGHT;
        if index == popup.selected() {
            scene.push_overlay_quad(
                Rect::new(list.origin.x, y, list.size.width, ITEM_HEIGHT),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        scene.push_overlay_text(
            item.label.clone(),
            Rect::new(
                list.origin.x + 8.0,
                y + 2.0,
                list.size.width * 0.55,
                ITEM_HEIGHT,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.list_foreground,
                font_size: 14.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
        if let Some(detail) = item.detail.as_ref() {
            let width = measurer.measure(detail, 12.0).width;
            scene.push_overlay_text(
                detail.clone(),
                Rect::new(
                    list.origin.x + list.size.width - width - 8.0,
                    y + 4.0,
                    width + 2.0,
                    18.0,
                ),
                TextStyle {
                    clip: viewport,
                    color: theme.window.description_foreground,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }
    if let Some(documentation) = documentation {
        let y = list.origin.y + PADDING + shown as f32 * ITEM_HEIGHT;
        // The line that separates the list from the text of the item that is
        // picked.
        scene.push_overlay_quad(
            Rect::new(list.origin.x, y, list.size.width, 1.0),
            theme.window.widget_border,
            viewport,
        );
        scene.push_overlay_text(
            documentation.to_owned(),
            Rect::new(list.origin.x + 8.0, y + 7.0, list.size.width - 16.0, 58.0),
            TextStyle {
                clip: list,
                color: theme.window.text_quiet,
                font_size: 12.0,
                line_height: 17.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str) -> CompletionItem {
        CompletionItem {
            label: label.to_owned(),
            detail: None,
            documentation: None,
            kind: None,
            insert_text: None,
            insert_text_format: None,
            text_edit: None,
            sort_text: None,
            filter_text: None,
            commit_characters: None,
            preselect: None,
            additional_text_edits: None,
        }
    }

    #[test]
    fn the_word_in_front_of_the_caret_starts_where_it_should() {
        let buffer = Buffer::new("let value = 1;\n");
        // The caret is after "val".
        assert_eq!(word_start(&buffer, 7), 4);
        assert_eq!(word_before(&buffer, 7), "val");
        // After a space there is no word.
        assert_eq!(word_start(&buffer, 12), 12);
    }

    #[test]
    fn the_whole_text_about_an_item_goes_into_the_list() {
        let mut popup = CompletionPopup::new(vec![item("alpha"), item("beta")], 0).unwrap();
        assert!(
            popup.selected_item().and_then(CompletionItem::documentation_text).is_none(),
            "the list has no text about the item yet"
        );
        let mut resolved = item("alpha");
        resolved.documentation = Some(serde_json::json!("The whole text about alpha."));
        assert!(popup.resolve("alpha", resolved));
        assert!(
            popup.selected_item().and_then(CompletionItem::documentation_text).is_some(),
            "the text about the item is there now"
        );
        // An item that is not in the list is not put into it.
        assert!(!popup.resolve("gamma", item("gamma")));
    }

    #[test]
    fn only_the_items_that_match_are_kept() {        let items = vec![item("alpha"), item("beta"), item("alphabet")];
        let kept = matching(items, "alph");
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].label, "alpha");
        assert_eq!(kept[1].label, "alphabet");
    }

    #[test]
    fn an_empty_prefix_keeps_everything() {
        let items = vec![item("alpha"), item("beta")];
        assert_eq!(matching(items, "").len(), 2);
    }

    #[test]
    fn the_picked_item_goes_into_the_document() {
        let mut editor = Editor::new("let val = 1;\n");
        editor.set_carets(&[TextOffset(7)]);
        let mut popup = CompletionPopup::new(vec![item("value"), item("other")], 4).unwrap();
        popup.select_next();
        assert_eq!(popup.selected(), 1);
        popup.apply(&mut editor).unwrap();
        assert_eq!(editor.text(), "let other = 1;\n");
    }

    /// A snippet with two places in it: the first one is filled in, and the
    /// second one is where the caret goes when the tab key is pressed.
    fn a_session() -> SnippetSession {
        SnippetSession::new(vec![
            SnippetPlaceholder {
                index: 1,
                start: 4,
                end: 7,
            },
            SnippetPlaceholder {
                index: 2,
                start: 10,
                end: 13,
            },
        ])
        .expect("a snippet with places in it has a session")
    }

    #[test]
    fn the_tab_key_walks_through_the_places_of_the_snippet() {
        let mut session = a_session();
        // The caret stands in the first place that is to be filled in.
        assert_eq!(session.current(), 0);
        assert_eq!(session.next(), Some((10, 13)));
        // The last place stays the last place.
        assert_eq!(session.next(), Some((10, 13)));
        assert_eq!(session.previous(), Some((4, 7)));
        assert_eq!(session.previous(), Some((4, 7)));
    }

    #[test]
    fn a_snippet_without_places_has_no_session() {
        assert!(SnippetSession::new(Vec::new()).is_none());
    }

    #[test]
    fn the_places_of_the_snippet_move_with_the_text() {
        let mut session = a_session();
        // The text in front of the places grows by two bytes.
        session.shift(0, 2);
        assert_eq!(session.placeholders()[1].start, 12);
        assert_eq!(session.placeholders()[1].end, 15);
        // The text in front of them grows by one more byte.
        session.shift(0, 1);
        assert_eq!(session.placeholders()[1].start, 13);
        assert_eq!(session.placeholders()[1].end, 16);
        // The caret is inside the first place: what was typed in it ends
        // where the caret is.
        session.shift(8, -2);
        assert_eq!(session.placeholders()[0].start, 7);
        assert_eq!(session.placeholders()[0].end, 8);
        // The place after it moves along with the text.
        assert_eq!(session.placeholders()[1].start, 11);
    }

    #[test]
    #[ignore = "requires Node.js and permission to spawn it from the native test executable"]
    fn accepting_a_snippet_expands_vscode_syntax_and_selects_the_first_placeholder() {
        let item = serde_json::from_value(serde_json::json!({
            "label": "snippet",
            "insertTextFormat": 2,
            "textEdit": {
                "range": {"start": {"line": 0, "character": 1}, "end": {"line": 0, "character": 3}},
                "newText": "前${1|中,英|} $1$0"
            }
        })).unwrap();
        let mut editor = Editor::new("界sn!");
        editor.set_carets(&[TextOffset(5)]);
        let popup = CompletionPopup::new(vec![item], 3).unwrap();
        popup.apply(&mut editor).unwrap();
        assert_eq!(editor.text(), "界前中 中!");
        assert_eq!(editor.selection_ranges(), [TextOffset(6)..TextOffset(9)]);
        editor.undo().unwrap();
        assert_eq!(editor.text(), "界sn!");
    }
}
