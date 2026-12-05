//! The names of the glyphs of the icon font.
//!
//! The icons of the editor are drawn with **Codicons**, a TrueType file whose
//! glyphs are named after the pictures they are: `beaker`, `rocket`, `gear`.
//! This module reads those names out of the file, so that a name can be
//! turned into the character that draws it.
//!
//! That is what lets an **extension bring an icon of its own**: it writes the
//! name of a glyph in its manifest, and the editor draws that glyph. A
//! number would have done the same, but nobody can remember a number, and an
//! extension is written by somebody else.
//!
//! Two tables of the TrueType file are read:
//!
//! * `post` (version 2) says the **name** of every glyph;
//! * `cmap` (format 4) says which **character** each glyph stands for.
//!
//! The file is read once — the first time a name is looked up — and the answer
//! is kept. Nothing here talks to the GPU: this is a question about the font
//! file, and it is answered the same way on every machine.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::ICON_FONT;

/// The name of every glyph of the font, and the character that draws it.
///
/// The names are the ones the font has; a name that is not in the font is
/// not in here, and asking for one gets nothing back.
fn the_glyphs() -> &'static HashMap<String, char> {
    static GLYPHS: OnceLock<HashMap<String, char>> = OnceLock::new();
    GLYPHS.get_or_init(|| {
        let mut glyphs = HashMap::new();
        let (Some(names), Some(characters)) = (
            the_names_of_the_glyphs(ICON_FONT),
            the_characters_of_the_glyphs(ICON_FONT),
        ) else {
            return glyphs;
        };
        for (index, name) in names.into_iter().enumerate() {
            // The name of a glyph is the name of the picture it is; a glyph
            // without one is not an icon anybody can ask for.
            let Some(name) = name else {
                continue;
            };
            let Some(character) = characters.get(&index) else {
                continue;
            };
            glyphs.entry(name).or_insert(*character);
        }
        glyphs
    })
}

/// The character that draws the glyph of that name.
///
/// `None` when the font has no glyph of that name: the caller decides what to
/// do about it, and saying so is better than drawing a glyph that is not the
/// one that was asked for.
pub fn codepoint_of(name: &str) -> Option<char> {
    the_glyphs().get(name).copied()
}

/// How many glyphs the font has.
///
/// It is here so that a test can say that the names of the font were all read:
/// a font that is read half way is a font that is half an icon set.
pub fn how_many_glyphs() -> usize {
    the_glyphs().len()
}

/// The name of every glyph, in the order of the font.
///
/// It is what the settings of the editor can offer: a person who wants to
/// pick an icon has to be able to see the names there are.
pub fn the_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = the_glyphs().keys().map(String::as_str).collect();
    names.sort_unstable();
    names
}

/// The name of every glyph of the font, and `None` for the ones that have no
/// name of their own.
///
/// The index of a name in the list is the index of the glyph in the font: the
/// two tables of the file are put together through it.
fn the_names_of_the_glyphs(font: &[u8]) -> Option<Vec<Option<String>>> {
    let (at, length) = the_table(font, b"post")?;
    // The version of the table has to be the one that keeps the names.
    if u32::from_be_bytes(font.get(at..at + 4)?.try_into().ok()?) != 0x0002_0000 {
        return None;
    }
    let count = u16::from_be_bytes(font.get(at + 32..at + 34)?.try_into().ok()?) as usize;
    let indexes_at = at + 34;
    let names_at = indexes_at + count * 2;
    if names_at > font.len() {
        return None;
    }

    // The names of the glyphs are written after the indexes, one after
    // another, each with its own length in front of it. They end with the
    // table: what is behind it belongs to another one.
    let end = at + length;
    let mut names: Vec<String> = Vec::new();
    let mut at = names_at;
    while at < end {
        let length = *font.get(at)? as usize;
        let name = font.get(at + 1..at + 1 + length)?;
        names.push(String::from_utf8_lossy(name).into_owned());
        at += 1 + length;
    }

    let mut out = Vec::with_capacity(count);
    for index in 0..count {
        let at = indexes_at + index * 2;
        let number = u16::from_be_bytes(font.get(at..at + 2)?.try_into().ok()?) as usize;
        // The first 258 names are the ones of the format itself (`space`,
        // `A`, `B` and the rest). They are not the names of icons, and the
        // font of the editor does not use them.
        out.push(if number >= 258 {
            names.get(number - 258).cloned()
        } else {
            None
        });
    }
    Some(out)
}

/// The character of every glyph of the font, by the number of the glyph.
///
/// A glyph may stand for more than one character; the one in the private use
/// area is the one that is taken, because that is where the icons live.
fn the_characters_of_the_glyphs(font: &[u8]) -> Option<HashMap<usize, char>> {
    let (at, _) = the_table(font, b"cmap")?;
    let count = u16::from_be_bytes(font.get(at + 2..at + 4)?.try_into().ok()?) as usize;
    // The sub table that is read: the one for Windows is the one that is
    // meant for reading, and the others are only taken when there is none.
    let mut chosen: Option<(usize, u8)> = None;
    for index in 0..count {
        let record = at + 4 + index * 8;
        let platform = u16::from_be_bytes(font.get(record..record + 2)?.try_into().ok()?);
        let encoding = u16::from_be_bytes(font.get(record + 2..record + 4)?.try_into().ok()?);
        let offset = u32::from_be_bytes(font.get(record + 4..record + 8)?.try_into().ok()?) as usize;
        let sub = at + offset;
        // Only the format this editor knows how to read is of any use.
        let format = u16::from_be_bytes(font.get(sub..sub + 2)?.try_into().ok()?);
        if format != 4 {
            continue;
        }
        let score = match (platform, encoding) {
            (3, 1) => 3,
            (3, _) => 2,
            (0, _) => 1,
            _ => 0,
        };
        if chosen.as_ref().map(|(_, best)| score > *best).unwrap_or(true) {
            chosen = Some((sub, score));
        }
    }
    let (sub, _) = chosen?;

    // The table of format 4: the characters are in pieces, and each piece
    // says which glyphs it stands for.
    let segments = u16::from_be_bytes(font.get(sub + 6..sub + 8)?.try_into().ok()?) as usize / 2;
    let ends_at = sub + 14;
    let starts_at = ends_at + segments * 2;
    let deltas_at = starts_at + segments * 2;
    let ranges_at = deltas_at + segments * 2;

    let mut characters: HashMap<usize, char> = HashMap::new();
    for segment in 0..segments {
        let end = u16::from_be_bytes(font.get(ends_at + segment * 2..ends_at + segment * 2 + 2)?.try_into().ok()?) as u32;
        let start = u16::from_be_bytes(font.get(starts_at + segment * 2..starts_at + segment * 2 + 2)?.try_into().ok()?) as u32;
        let delta = u16::from_be_bytes(font.get(deltas_at + segment * 2..deltas_at + segment * 2 + 2)?.try_into().ok()?) as i32;
        let range = u16::from_be_bytes(font.get(ranges_at + segment * 2..ranges_at + segment * 2 + 2)?.try_into().ok()?) as usize;
        if start > end {
            continue;
        }
        for code in start..=end {
            if code == 0xFFFF {
                // The last piece is the end of the table, not a character.
                continue;
            }
            let glyph = if range == 0 {
                (code as i32 + delta) as u16 as usize
            } else {
                let at = ranges_at + segment * 2 + range + (code - start) as usize * 2;
                let number = u16::from_be_bytes(font.get(at..at + 2)?.try_into().ok()?) as usize;
                if number == 0 {
                    continue;
                }
                (number as i32 + delta) as u16 as usize
            };
            let character = match char::from_u32(code) {
                Some(character) => character,
                // A piece of the table that is not a character (a range of
                // surrogates, say) is not an icon.
                None => continue,
            };
            let entry = characters.entry(glyph).or_insert(character);
            // A glyph in the private use area is the icon; a character outside
            // of it is something else that happens to point at the same
            // drawing.
            let in_the_area = |one: char| (one as u32) >= 0xE000 && (one as u32) <= 0xF8FF;
            if in_the_area(character) && !in_the_area(*entry) {
                *entry = character;
            }
        }
    }
    Some(characters)
}

/// Where a table of the font file is.
///
/// The tables are named by four bytes, and each of them says where it is.
fn the_table(font: &[u8], tag: &[u8; 4]) -> Option<(usize, usize)> {
    let count = u16::from_be_bytes(font.get(4..6)?.try_into().ok()?) as usize;
    for index in 0..count {
        let at = 12 + index * 16;
        let name = font.get(at..at + 4)?;
        if name != tag {
            continue;
        }
        let offset = u32::from_be_bytes(font.get(at + 8..at + 12)?.try_into().ok()?) as usize;
        let length = u32::from_be_bytes(font.get(at + 12..at + 16)?.try_into().ok()?) as usize;
        return Some((offset, length));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glyph_of_the_font_is_found_by_its_name() {
        // The glyphs the editor itself draws with.
        assert_eq!(codepoint_of("files"), Some('\u{eaf0}'));
        assert_eq!(codepoint_of("search"), Some('\u{ea6d}'));
        assert_eq!(codepoint_of("extensions"), Some('\u{eae6}'));
        assert_eq!(codepoint_of("gear"), Some('\u{eaf8}'));
    }

    #[test]
    fn a_name_that_is_not_in_the_font_is_not_found() {
        assert_eq!(codepoint_of("not-an-icon-at-all"), None);
        assert_eq!(codepoint_of(""), None);
        // The names of the format itself are not icons.
        assert_eq!(codepoint_of("space"), None);
    }

    #[test]
    fn every_glyph_of_the_font_has_a_name() {
        // The font of this editor has 630 icons. A font that is read half way
        // is a font that is half an icon set, and the count is what says so.
        assert_eq!(how_many_glyphs(), 630);
    }

    #[test]
    fn the_names_are_the_ones_of_the_font() {
        let names = the_names();
        assert!(names.contains(&"beaker"), "got {names:?}");
        assert!(names.contains(&"rocket"), "got {names:?}");
        // The names are sorted, so a person who reads them can find one.
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
    }

    #[test]
    fn a_file_that_is_not_a_font_has_no_glyphs() {
        assert!(the_names_of_the_glyphs(b"not a font at all").is_none());
        assert!(the_characters_of_the_glyphs(b"not a font at all").is_none());
    }

    #[test]
    fn debug_the_tables() {
        println!("post: {:?}", the_table(ICON_FONT, b"post"));
        println!("cmap: {:?}", the_table(ICON_FONT, b"cmap"));
        let names = the_names_of_the_glyphs(ICON_FONT);
        let characters = the_characters_of_the_glyphs(ICON_FONT);
        println!("names: {:?}", names.as_ref().map(|v| v.len()));
        println!("chars: {:?}", characters.as_ref().map(|v| v.len()));
        if let (Some(names), Some(characters)) = (names, characters) {
            let mut hits = 0;
            for (index, name) in names.iter().enumerate() {
                if name.is_some() && characters.contains_key(&index) {
                    hits += 1;
                }
            }
            println!("hits: {hits}");
            println!(
                "the keys of the characters: {:?} .. {:?}",
                characters.keys().min(),
                characters.keys().max()
            );
            println!("name 1: {:?}, character 1: {:?}", names[1], characters.get(&1));
            println!("name 630: {:?}, character 630: {:?}", names[630], characters.get(&630));
        }
    }
}
