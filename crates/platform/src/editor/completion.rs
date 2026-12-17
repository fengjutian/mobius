//! The completions the language server offered.
//!
//! The list floats under the caret. It is drawn like the find bar: a block
//! of colour with the text on top of it.

use mobius_editor_core::Editor;
use mobius_lsp::protocol::CompletionItem;
use mobius_render::{FrameScene, Rect, TextFamily, TextStyle};
use mobius_text::{Buffer, TextEdit, TextOffset};
use mobius_ui::TextMeasurer;
use std::io::Write;
use std::process::{Command, Stdio};

use crate::theme::Palette;
use std::ops::Range;

fn expand_vscode_snippet(source: &str) -> anyhow::Result<(String, Vec<SnippetPlaceholder>)> {
    const PARSER: &str = include_str!("../../../../vendor/vscode-snippet/snippetParser.cjs");
    const BRIDGE: &str = r#"
// The final tabstop is put in when the snippet has places: it is the place
// where the caret ends up when there is nothing left to fill in. VS Code
// does the same (`parse(template, true)`).
const snippet = new exports.SnippetParser().parse(source, true);
const text = snippet.toString();
const bytes = end => Buffer.byteLength(text.slice(0, end), 'utf8');
// Every placeholder, with its number. The places that share a number are
// filled in together: the caret stands in all of them, and what is typed
// stands in all of them too. The numbers are the order they are filled in:
// 1 is the first, and 0 is the place where the caret ends up when there is
// nothing left.
const placeholders = [];
for (const placeholder of snippet.placeholders) {
    const start = snippet.offset(placeholder);
    const value = placeholder.toString();
    placeholders.push([placeholder.index, bytes(start), bytes(start + value.length)]);
}
console.log(JSON.stringify([text, placeholders]));
"#;
    let mut command = Command::new("node");
    command
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    use anyhow::Context;
    let mut child = command.spawn().context("无法启动 Node.js snippet 解析器")?;
    let script = format!(
        "const source = {};\n{PARSER}\n{BRIDGE}",
        serde_json::to_string(source)?
    );
    let written = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(script.as_bytes());
    let output = child.wait_with_output()?;
    anyhow::ensure!(
        output.status.success(),
        "Node snippet parser exited with {}",
        output.status
    );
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
/// stands in it, and what is typed stands in it instead. The places that
/// share a number are filled in together.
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
///
/// The places that share a number are **one** step of the walk: they are all
/// selected at once, so what is typed in one of them stands in all of them.
/// That is what VS Code does with a `$1` that is written twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetSession {
    /// The steps of the walk: the places that share a number are one step.
    groups: Vec<Vec<SnippetPlaceholder>>,
    /// Which step the caret is in, counted from the first one.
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
        // The places that share a number are one step of the walk.
        let mut groups: Vec<Vec<SnippetPlaceholder>> = Vec::new();
        let mut numbers: Vec<i64> = Vec::new();
        for placeholder in placeholders {
            match numbers
                .iter()
                .position(|number| *number == placeholder.index)
            {
                Some(step) => groups[step].push(placeholder),
                None => {
                    numbers.push(placeholder.index);
                    groups.push(vec![placeholder]);
                }
            }
        }
        // The steps are in the order they are filled in: the number says when.
        // The place where the caret ends up when there is nothing left comes
        // last, whatever its number is.
        let mut steps: Vec<(i64, Vec<SnippetPlaceholder>)> =
            numbers.into_iter().zip(groups).collect();
        steps.sort_by_key(|(number, _)| if *number == 0 { i64::MAX } else { *number });
        let groups: Vec<Vec<SnippetPlaceholder>> =
            steps.into_iter().map(|(_, places)| places).collect();
        // The caret stands in the first place that is to be filled in: the
        // one with the smallest number above zero, or the last one when
        // there is none.
        let current = groups
            .iter()
            .position(|places| places[0].index > 0)
            .unwrap_or(groups.len() - 1);
        Some(SnippetSession { groups, current })
    }

    /// How many steps the walk has.
    ///
    /// The places that share a number are one step, so there are fewer steps
    /// than there are places.
    pub fn the_number_of_steps(&self) -> usize {
        self.groups.len()
    }

    /// Which step the caret is in, counted from the first one.
    pub fn current(&self) -> usize {
        self.current
    }

    /// Whether the walk has reached its last step.
    ///
    /// The last step is the place where the caret ends up when there is
    /// nothing left to fill in.
    pub fn is_at_the_end(&self) -> bool {
        self.current + 1 >= self.groups.len()
    }

    /// The places of the step the caret is in, as the ranges they cover.
    pub fn the_places_now(&self) -> Option<Vec<(usize, usize)>> {
        self.groups.get(self.current).map(|places| {
            places
                .iter()
                .map(|place| (place.start, place.end))
                .collect()
        })
    }

    /// The next step: the caret goes there.
    ///
    /// The last step stays the last one: the tab key does not go past the end
    /// of the snippet.
    pub fn next(&mut self) -> Option<Vec<(usize, usize)>> {
        if self.current + 1 < self.groups.len() {
            self.current += 1;
        }
        self.the_places_now()
    }

    /// The step before this one: the caret goes there.
    pub fn previous(&mut self) -> Option<Vec<(usize, usize)>> {
        self.current = self.current.saturating_sub(1);
        self.the_places_now()
    }

    /// Moves the places along with the text that changed.
    ///
    /// The edits are the ones that were made to the text, in the coordinates
    /// of the text before they were made. Every place moves by the edits
    /// that stand before it, and the place that an edit went into grows with
    /// the text that was put there.
    pub fn shift_through(&mut self, edits: &[TextEdit]) {
        for group in &mut self.groups {
            for place in group {
                place.start = moved_through(place.start, edits, true);
                place.end = moved_through(place.end, edits, false);
            }
        }
    }
}

/// Where a place of the text stands after the edits.
///
/// The edits are in the coordinates of the text before they were made. The
/// edits that stand before the place move it; the one that is at the place
/// decides what happens to it. The start of a place stays before the text
/// that was put in at its place, and the end of a place goes after it: that
/// is how a place grows when the text is typed at its edge.
fn moved_through(position: usize, edits: &[TextEdit], is_the_start: bool) -> usize {
    let mut shift = 0isize;
    // The edit that is at the place, when there is one: where it stands, how
    // much text it took away, and how much text it put in.
    let mut covering: Option<(usize, usize, usize)> = None;
    for edit in edits {
        let start = edit.range.start.0;
        let end = edit.range.end.0;
        let removed = end - start;
        let added = edit.replacement.len();
        if end < position || (end == position && removed > 0) {
            // The edit stands before the place: the place moves by it.
            shift += added as isize - removed as isize;
            continue;
        }
        if start > position {
            // The edit stands after the place: it does not move it.
            continue;
        }
        // The edit is at the place.
        if covering.is_none() {
            covering = Some((start, removed, added));
        }
    }
    let Some((start, removed, added)) = covering else {
        return (position as isize + shift).max(0) as usize;
    };
    if removed == 0 {
        // Text was put in at the place: the start of a place stays before it,
        // and the end of a place goes after it.
        return if is_the_start {
            (position as isize + shift).max(0) as usize
        } else {
            (position as isize + shift + added as isize).max(0) as usize
        };
    }
    // The text the place stood in was taken away: the place stands where that
    // text stood.
    (start as isize + shift).max(0) as usize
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
    /// The characters that end an item when they are typed.
    ///
    /// The list says them once for all of its items, and an item may say them
    /// for itself: the ones of the item come first.
    commit_characters: Vec<String>,
}

impl CompletionPopup {
    /// Makes a list, or nothing when the server had nothing to offer.
    pub fn new(items: Vec<CompletionItem>, start: usize) -> Option<Self> {
        Self::with_commit_characters(items, start, Vec::new())
    }

    /// Makes a list whose items all end when the same characters are typed.
    pub fn with_commit_characters(
        items: Vec<CompletionItem>,
        start: usize,
        commit_characters: Vec<String>,
    ) -> Option<Self> {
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
            commit_characters,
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

    /// Whether the character ends the item that is picked.
    ///
    /// A server that says that a dot ends the item means that typing a dot
    /// after the item takes it into the document. The item says which
    /// characters end it; when it says nothing, the list says it for all of
    /// its items.
    pub fn ends_with(&self, character: char) -> bool {
        let own = self
            .selected_item()
            .filter(|item| item.says_the_commit_characters());
        let characters = match own {
            Some(item) => item.commit_characters(),
            None => &self.commit_characters,
        };
        characters
            .iter()
            .any(|commit| commit.chars().any(|one| one == character))
    }

    /// Whether the text ends the item that is picked.
    ///
    /// The last character of the text is the one that matters: the text of
    /// an input method may be a whole word.
    pub fn ends_with_text(&self, text: &str) -> bool {
        text.chars()
            .next_back()
            .is_some_and(|character| self.ends_with(character))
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
    /// An item may change other places of the document as well: this is how
    /// a completion brings an import along with it. Those changes go in
    /// with the text of the item, in one transaction — one action of the
    /// person is one step of the undo history.
    ///
    /// A snippet is a text with places in it that the person fills in, and
    /// the answer says where those places are: the tab key walks through
    /// them afterwards.
    pub fn apply(&self, editor: &mut Editor) -> anyhow::Result<Option<SnippetSession>> {
        let Some(item) = self.selected_item() else {
            return Ok(None);
        };
        let (start, end, source) = if let Some(edit) = &item.text_edit {
            use mobius_lsp::positions::{offset_at, position_at};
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
        let extra = self.the_additional_edits(editor, item, start, end)?;
        put_the_text(
            editor,
            start,
            end,
            source,
            extra,
            item.insert_text_format == Some(2),
        )
    }

    /// The other places of the document that the item changes.
    ///
    /// The ranges of the server are the places of the document as it was
    /// before the item was taken. An edit that reaches into the place of
    /// the item itself is left out: the same text cannot be changed twice.
    fn the_additional_edits(
        &self,
        editor: &Editor,
        item: &CompletionItem,
        start: usize,
        end: usize,
    ) -> anyhow::Result<Vec<(Range<TextOffset>, String)>> {
        use mobius_lsp::positions::{offset_at, position_at};
        let Some(edits) = item.additional_text_edits.as_ref() else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for edit in edits {
            let Some(from) = offset_at(editor.buffer(), edit.range.start) else {
                continue;
            };
            let Some(to) = offset_at(editor.buffer(), edit.range.end) else {
                continue;
            };
            // A range that does not sit on the characters of the document is
            // a range the server got wrong: the change is left out rather
            // than made in the wrong place.
            if from > to
                || position_at(editor.buffer(), from) != edit.range.start
                || position_at(editor.buffer(), to) != edit.range.end
            {
                continue;
            }
            // The place of the item itself is changed by the item.
            if from < end && to > start {
                continue;
            }
            out.push((TextOffset(from)..TextOffset(to), edit.new_text.clone()));
        }
        Ok(out)
    }
}

/// Puts a snippet into the document, and says where the places are.
///
/// The text of the snippet goes in where the range says, the places of the
/// snippet are in the document once the text is in it, and the caret stands
/// in the first place that is to be filled in.
///
/// This is the way a snippet that was asked for by its prefix goes into the
/// document: it is not a completion of a server, and there is no list of
/// completions on the screen when it is put in.
pub fn insert_snippet(
    editor: &mut Editor,
    start: usize,
    end: usize,
    body: &str,
) -> anyhow::Result<Option<SnippetSession>> {
    put_the_text(editor, start, end, body, Vec::new(), true)
}

/// Puts a text into the document, and says where the places of a snippet are.
///
/// The text may be a snippet: then the places in it are filled in with the
/// tab key afterwards. The other places of the document that the text
/// changes come along in `extra`.
fn put_the_text(
    editor: &mut Editor,
    start: usize,
    end: usize,
    source: &str,
    extra: Vec<(Range<TextOffset>, String)>,
    is_a_snippet: bool,
) -> anyhow::Result<Option<SnippetSession>> {
    let (text, placeholders) = if is_a_snippet {
        expand_vscode_snippet(source)?
    } else {
        (source.to_owned(), Vec::new())
    };
    // The caret goes after the text of the item, moved along by the
    // changes that come before it.
    let mut shift = 0isize;
    for (range, new_text) in &extra {
        if range.start.0 < start {
            shift += new_text.len() as isize - (range.end.0 - range.start.0) as isize;
        }
    }
    let caret = (start as isize + shift.max(0) + text.len() as isize).max(0) as usize;
    let mut edits = vec![(TextOffset(start)..TextOffset(end), text.clone())];
    edits.extend(extra);
    editor.replace_edits(edits)?;
    // The caret goes where the text that was put in ends: the text
    // changed, so the place the caret was in is a place in the old text.
    editor.put_the_selection(TextOffset(caret), TextOffset(caret));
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
    let Some(session) = SnippetSession::new(placeholders) else {
        return Ok(None);
    };
    // The caret stands in the first place that is to be filled in. The
    // places that share a number are all selected: what is typed stands
    // in all of them.
    if let Some(places) = session.the_places_now() {
        let ranges: Vec<(TextOffset, TextOffset)> = places
            .iter()
            .map(|(start, end)| (TextOffset(*start), TextOffset(*end)))
            .collect();
        editor.select_ranges(&ranges);
    }
    Ok(Some(session))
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

/// Keeps the items that match what has been typed, in the order they are
/// wanted.
///
/// The list of a server can hold thousands of items, and the ones that do
/// not match the word in front of the caret are of no use. An item matches
/// when the letters that were typed are in it, in the same order — `fb`
/// finds `FooBar` — the way VS Code finds it.
///
/// The word that was typed decides the order: the item that matches it
/// best comes first. The order the server gave is only used when two items
/// match the word equally well, and that is what `sortText` is for.
pub fn matching(items: Vec<CompletionItem>, prefix: &str) -> Vec<CompletionItem> {
    let mut items: Vec<(i32, CompletionItem)> = if prefix.is_empty() {
        items.into_iter().map(|item| (0, item)).collect()
    } else {
        items
            .into_iter()
            .filter_map(|item| {
                let score = mobius_ui::fuzzy::the_score_of(item.filter_text(), prefix)?;
                Some((score, item))
            })
            .collect()
    };
    // The sort is stable: the items that match the word equally well keep
    // the place they came in with.
    items.sort_by(|left, right| {
        right.0.cmp(&left.0).then_with(|| {
            match (left.1.sort_text.as_deref(), right.1.sort_text.as_deref()) {
                (Some(left), Some(right)) => left.cmp(right),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
        })
    });
    items.into_iter().map(|(_, item)| item).collect()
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
    let documentation = popup
        .selected_item()
        .and_then(CompletionItem::documentation_text);
    let detail_height = documentation.map(|_| 70.0).unwrap_or(0.0);
    let height = shown as f32 * ITEM_HEIGHT + PADDING * 2.0 + detail_height;
    let width = WIDTH.min(body.size.width.max(1.0));

    let list = crate::popup_menu_layout::at_caret(body, caret, [width, height], ITEM_HEIGHT);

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
            popup
                .selected_item()
                .and_then(CompletionItem::documentation_text)
                .is_none(),
            "the list has no text about the item yet"
        );
        let mut resolved = item("alpha");
        resolved.documentation = Some(serde_json::json!("The whole text about alpha."));
        assert!(popup.resolve("alpha", resolved));
        assert!(
            popup
                .selected_item()
                .and_then(CompletionItem::documentation_text)
                .is_some(),
            "the text about the item is there now"
        );
        // An item that is not in the list is not put into it.
        assert!(!popup.resolve("gamma", item("gamma")));
    }

    #[test]
    fn only_the_items_that_match_are_kept() {
        let items = vec![item("alpha"), item("beta"), item("alphabet")];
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
    fn the_item_that_matches_the_word_best_comes_first() {
        // `fb` is in `FooBar`, but not in `barFoo`: the letters have to be
        // in the same order.
        let kept = matching(vec![item("barFoo"), item("FooBar")], "fb");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].label, "FooBar");
    }

    #[test]
    fn a_word_that_stands_at_the_front_of_the_text_matches_better_than_one_that_does_not() {
        let kept = matching(vec![item("xFooBar"), item("FooBar")], "fb");
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].label, "FooBar");
    }

    #[test]
    fn the_order_the_server_gave_is_used_when_two_items_match_equally_well() {
        let mut first = item("FooBar");
        first.sort_text = Some("b".to_owned());
        let mut second = item("FooBarTwo");
        second.sort_text = Some("a".to_owned());
        let kept = matching(vec![first, second], "fb");
        assert_eq!(kept[0].label, "FooBarTwo");
    }

    #[test]
    fn the_character_that_ends_an_item_is_the_one_the_item_says() {
        let mut own = item("alpha");
        own.commit_characters = Some(vec![".".to_owned()]);
        let list =
            CompletionPopup::with_commit_characters(vec![own], 0, vec!["(".to_owned()]).unwrap();
        // The item says which characters end it: the ones of the list do
        // not end it.
        assert!(list.ends_with('.'));
        assert!(!list.ends_with('('));

        // An item that says nothing leaves the question to the list.
        let list =
            CompletionPopup::with_commit_characters(vec![item("alpha")], 0, vec!["(".to_owned()])
                .unwrap();
        assert!(list.ends_with('('));
        assert!(!list.ends_with('.'));
    }

    #[test]
    fn an_item_that_brings_an_import_along_changes_the_document_in_one_step() {
        let item: CompletionItem = serde_json::from_value(serde_json::json!({
            "label": "Beta",
            "additionalTextEdits": [
                {
                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                    "newText": "use alpha::Beta;\n"
                }
            ]
        }))
        .unwrap();
        let mut editor = Editor::new("let x = 1;\n");
        editor.set_carets(&[TextOffset(5)]);
        let popup = CompletionPopup::new(vec![item], 4).unwrap();
        popup.apply(&mut editor).unwrap();
        assert_eq!(editor.text(), "use alpha::Beta;\nlet Beta = 1;\n");
        // The caret stands after the text of the item.
        assert_eq!(
            editor.caret().0,
            4 + "use alpha::Beta;\n".len() + "Beta".len()
        );
        // One undo takes both changes back: one action of the person is
        // one step of the undo history.
        editor.undo().unwrap();
        assert_eq!(editor.text(), "let x = 1;\n");
    }

    #[test]
    fn an_edit_that_reaches_into_the_place_of_the_item_is_left_out() {
        let item: CompletionItem = serde_json::from_value(serde_json::json!({
            "label": "Beta",
            "additionalTextEdits": [
                {
                    "range": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 6 } },
                    "newText": "XYZ"
                }
            ]
        }))
        .unwrap();
        let mut editor = Editor::new("let x = 1;\n");
        editor.set_carets(&[TextOffset(5)]);
        let popup = CompletionPopup::new(vec![item], 4).unwrap();
        popup.apply(&mut editor).unwrap();
        // The place of the item is changed by the item: the edit that
        // reaches into it is not made.
        assert_eq!(editor.text(), "let Beta = 1;\n");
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
        assert_eq!(session.the_number_of_steps(), 2);
        assert_eq!(session.next(), Some(vec![(10, 13)]));
        // The last place stays the last place.
        assert_eq!(session.next(), Some(vec![(10, 13)]));
        assert_eq!(session.previous(), Some(vec![(4, 7)]));
        assert_eq!(session.previous(), Some(vec![(4, 7)]));
    }

    #[test]
    fn the_places_that_share_a_number_are_one_step() {
        // A `$1` that is written twice: the two places are filled in
        // together, so what is typed stands in both of them.
        let mut session = SnippetSession::new(vec![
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
            SnippetPlaceholder {
                index: 1,
                start: 20,
                end: 23,
            },
        ])
        .expect("a snippet with places in it has a session");

        assert_eq!(
            session.the_number_of_steps(),
            2,
            "the two `$1` are one step"
        );
        assert_eq!(session.the_places_now(), Some(vec![(4, 7), (20, 23)]));
        // The tab key goes to the next step: the `$2`.
        assert_eq!(session.next(), Some(vec![(10, 13)]));
        // And back to the two places that share the number.
        assert_eq!(session.previous(), Some(vec![(4, 7), (20, 23)]));
    }

    #[test]
    fn the_place_where_the_caret_ends_up_comes_last() {
        // The `$0` is where the caret ends up when there is nothing left to
        // fill in: it comes last, whatever its number is.
        let mut session = SnippetSession::new(vec![
            SnippetPlaceholder {
                index: 0,
                start: 0,
                end: 0,
            },
            SnippetPlaceholder {
                index: 1,
                start: 4,
                end: 7,
            },
        ])
        .expect("a snippet with places in it has a session");

        assert_eq!(session.the_number_of_steps(), 2);
        assert_eq!(session.the_places_now(), Some(vec![(4, 7)]));
        assert_eq!(session.next(), Some(vec![(0, 0)]));
    }

    #[test]
    fn a_snippet_without_places_has_no_session() {
        assert!(SnippetSession::new(Vec::new()).is_none());
    }

    #[test]
    fn the_places_of_the_snippet_move_with_the_text() {
        let mut session = a_session();
        // The text in front of the places grows by two bytes.
        session.shift_through(&[TextEdit::new(TextOffset(0)..TextOffset(0), "ab")]);
        assert_eq!(session.the_places_now(), Some(vec![(6, 9)]));
        // The place after it moves along with the text.
        assert_eq!(session.next(), Some(vec![(12, 15)]));
    }

    #[test]
    fn the_place_that_is_filled_in_grows_with_the_text() {
        let mut session = a_session();
        // What is typed in a place takes the place of the text that stood
        // there.
        session.shift_through(&[TextEdit::new(TextOffset(4)..TextOffset(7), "xy")]);
        assert_eq!(session.the_places_now(), Some(vec![(4, 6)]));
    }

    #[test]
    fn the_place_grows_when_the_text_is_typed_at_its_edge() {
        let mut session = a_session();
        // The text is typed at the front of the place: the place grows with
        // it.
        session.shift_through(&[TextEdit::new(TextOffset(4)..TextOffset(4), "x")]);
        assert_eq!(session.the_places_now(), Some(vec![(4, 8)]));
    }

    #[test]
    fn the_places_that_share_a_number_grow_at_the_same_time() {
        // Two `$1`: what is typed stands in both of them at once.
        let mut session = SnippetSession::new(vec![
            SnippetPlaceholder {
                index: 1,
                start: 4,
                end: 7,
            },
            SnippetPlaceholder {
                index: 1,
                start: 12,
                end: 15,
            },
        ])
        .expect("a snippet with places in it has a session");

        session.shift_through(&[
            TextEdit::new(TextOffset(4)..TextOffset(7), "ab"),
            TextEdit::new(TextOffset(12)..TextOffset(15), "ab"),
        ]);
        assert_eq!(
            session.the_places_now(),
            Some(vec![(4, 6), (11, 13)]),
            "the first place grew shorter, and the second one moved along with it"
        );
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
        }))
        .unwrap();
        let mut editor = Editor::new("界sn!");
        editor.set_carets(&[TextOffset(5)]);
        let popup = CompletionPopup::new(vec![item], 3).unwrap();
        popup.apply(&mut editor).unwrap();
        assert_eq!(editor.text(), "界前中 中!");
        // The two `$1` are picked together: the "中" and the empty place
        // after it.
        assert_eq!(
            editor.selection_ranges(),
            [TextOffset(6)..TextOffset(9), TextOffset(10)..TextOffset(10)]
        );
        editor.undo().unwrap();
        assert_eq!(editor.text(), "界sn!");
    }
}
