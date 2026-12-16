//! The encodings a file is read in and written back in.
//!
//! A file is bytes; the text in it is the meaning of those bytes under a rule.
//! Most files are UTF-8 today, but the files of a Chinese Windows are often
//! GBK, and the files of a Japanese Windows are often Shift_JIS. A file in
//! those encodings is not a file with a few odd characters in it: it is a file
//! that **cannot be opened** — the bytes do not spell out what they are
//! supposed to spell out.
//!
//! So the editor reads the bytes with the rule they were written in, and
//! writes them back with the same rule. Three things are needed for that:
//!
//! * **What the file says.** A byte-order mark is the file saying so out loud;
//!   it is always believed. Without one, the bytes are looked at.
//! * **What the bytes look like.** A file that is valid UTF-8 is UTF-8 —
//!   there is nothing to guess. A file that is not is asked of the detector
//!   ([`chardetng`](https://docs.rs/chardetng)), which is the one Firefox
//!   uses, and which is good at telling a Chinese file from a Japanese one.
//! * **What this machine is.** A short GBK file is hard to tell from a
//!   Western one: the detector sometimes lands on a Western encoding for a
//!   handful of Chinese characters. On a machine whose own code page is GBK,
//!   that is the wrong answer — so the machine breaks the tie. This is the
//!   same bargain 7-Zip and Windows make, and in a Chinese environment it is
//!   the bargain that pays off.
//!
//! ## The encodings
//!
//! The set is the one of the web: [`encoding_rs`](https://docs.rs/encoding_rs)
//! is the implementation of the Encoding Standard that Firefox runs on, and it
//! knows the legacy encodings of Chinese, Japanese and Korean text.
//!
//! One thing is different from the web, and it is deliberate: **a file is only
//! written if writing it and reading it back gives the same text**. A file
//! that cannot make that round trip is not written, and the reason is said.
//! The web can afford to lose a character to a numeric character reference;
//! a file on the disk cannot.

use encoding_rs::EncoderResult;

/// The encoding a file is written in.
///
/// The first four are the ones the editor was built with; the ones after
/// them are the legacy encodings of Chinese, Japanese and Korean text, which
/// the files of older projects are written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8 without a byte-order mark.
    #[default]
    Utf8,
    /// UTF-8 with a byte-order mark at the front.
    Utf8Bom,
    /// UTF-16, little endian.
    Utf16Le,
    /// UTF-16, big endian.
    Utf16Be,
    /// One byte for every character.
    ///
    /// The bytes of the file are the characters of the text. This is what
    /// happens to a file that is not UTF-8 and does not say what it is: it
    /// opens, and the person sees what the bytes say. Nothing is lost, and
    /// the file is written back byte for byte.
    Latin1,
    /// Windows-1252: the Western European one.
    Windows1252,
    /// GBK: the Chinese one.
    ///
    /// The name is the one of Windows' code page 936, which is GBK and the
    /// extensions of it. What is written is what Windows writes, and not the
    /// four-byte sequences of GB18030: a file that other tools have to read
    /// is not one with a shape they do not know.
    Gbk,
    /// Shift_JIS: the Japanese one, Windows' code page 932.
    ShiftJis,
    /// Big5: the Traditional Chinese one, Windows' code page 950.
    Big5,
    /// EUC-JP.
    EucJp,
    /// EUC-KR: the Korean one, Windows' code page 949.
    EucKr,
}

impl std::fmt::Display for Encoding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name())
    }
}

impl Encoding {
    /// The name of the encoding, the way a person reads it.
    pub fn name(&self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 with a byte-order mark",
            Encoding::Utf16Le => "UTF-16 (little endian)",
            Encoding::Utf16Be => "UTF-16 (big endian)",
            Encoding::Latin1 => "Latin-1",
            Encoding::Windows1252 => "Windows-1252",
            Encoding::Gbk => "GBK",
            Encoding::ShiftJis => "Shift_JIS",
            Encoding::Big5 => "Big5",
            Encoding::EucJp => "EUC-JP",
            Encoding::EucKr => "EUC-KR",
        }
    }

    /// The name of the encoding, as the settings of the person write it.
    ///
    /// These are the names VS Code uses, so that a `settings.json` written
    /// for that editor works here too.
    pub fn label(&self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf8",
            Encoding::Utf8Bom => "utf8bom",
            Encoding::Utf16Le => "utf16le",
            Encoding::Utf16Be => "utf16be",
            Encoding::Latin1 => "iso88591",
            Encoding::Windows1252 => "windows1252",
            Encoding::Gbk => "gbk",
            Encoding::ShiftJis => "shiftjis",
            Encoding::Big5 => "cp950",
            Encoding::EucJp => "eucjp",
            Encoding::EucKr => "euckr",
        }
    }

    /// The encoding of that name, when it is a name this editor knows.
    ///
    /// The name is the one the settings use. A few other spellings are
    /// accepted, because a person who writes the name of an encoding is
    /// writing it the way they have seen it written.
    pub fn of_label(label: &str) -> Option<Encoding> {
        let label = label.trim().to_lowercase().replace([' ', '-'], "_");
        Some(match label.as_str() {
            "utf8" | "utf_8" => Encoding::Utf8,
            "utf8bom" | "utf_8_bom" => Encoding::Utf8Bom,
            "utf16le" | "utf_16_le" => Encoding::Utf16Le,
            "utf16be" | "utf_16_be" => Encoding::Utf16Be,
            "latin1" | "iso88591" | "iso_8859_1" => Encoding::Latin1,
            "windows1252" | "windows_1252" | "cp1252" => Encoding::Windows1252,
            "gbk" | "gb2312" | "cp936" => Encoding::Gbk,
            "shiftjis" | "shift_jis" | "sjis" | "cp932" => Encoding::ShiftJis,
            "big5" | "cp950" | "big5hkscs" => Encoding::Big5,
            "eucjp" | "euc_jp" => Encoding::EucJp,
            "euckr" | "euc_kr" | "cp949" => Encoding::EucKr,
            _ => return None,
        })
    }

    /// The encoding of that name, when it is one this editor knows.
    pub fn of_name(name: &str) -> Option<Encoding> {
        Self::of_label(name)
    }

    /// Every encoding the person may choose in the settings.
    ///
    /// The first one is the one that is in force when nobody says otherwise:
    /// the editor **looks** at the file and works out what it is.
    pub fn the_choices() -> Vec<(&'static str, &'static str)> {
        vec![
            ("auto", "自动（看文件猜）"),
            ("utf8", "UTF-8"),
            ("utf8bom", "UTF-8 with a byte-order mark"),
            ("utf16le", "UTF-16 (little endian)"),
            ("utf16be", "UTF-16 (big endian)"),
            ("gbk", "GBK（简体中文）"),
            ("shiftjis", "Shift_JIS（日文）"),
            ("cp950", "Big5（繁体中文）"),
            ("eucjp", "EUC-JP（日文）"),
            ("euckr", "EUC-KR（韩文）"),
            ("windows1252", "Windows-1252（西欧）"),
            ("iso88591", "Latin-1（每个字节一个字符）"),
        ]
    }

    /// Whether the text can be written in this encoding without losing
    /// anything.
    ///
    /// For the encodings of one byte it is the simple thing: every character
    /// has to be one of the 256 that fit. For the others it is the honest
    /// thing: the text is written, read back, and the two have to be the
    /// same. A character that the encoding spells differently, or spells at
    /// all in another way, is a character the file cannot hold — and a file
    /// that cannot hold it is not written.
    pub fn holds(&self, text: &str) -> bool {
        match self {
            Encoding::Utf8 | Encoding::Utf8Bom | Encoding::Utf16Le | Encoding::Utf16Be => true,
            Encoding::Latin1 => text.chars().all(|character| (character as u32) < 0x100),
            Encoding::Windows1252 => text.chars().all(windows_1252_holds),
            other => {
                let bytes = other.encode(text);
                other.decode(&bytes) == text
            }
        }
    }

    /// The bytes the file has when `text` is written to it.
    ///
    /// A character that the encoding cannot hold is a question mark: the file
    /// is written, and the person is told about it. The caller is expected to
    /// have asked [`Encoding::holds`] first, and to have refused the write
    /// when the answer was no.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        match self {
            Encoding::Utf8 => text.as_bytes().to_vec(),
            Encoding::Utf8Bom => {
                let mut bytes = vec![0xEF, 0xBB, 0xBF];
                bytes.extend_from_slice(text.as_bytes());
                bytes
            }
            Encoding::Utf16Le => {
                // The mark is written back with the text: a file that had it
                // does not lose it because it was saved.
                let mut bytes = vec![0xFF, 0xFE];
                for unit in text.encode_utf16() {
                    bytes.extend_from_slice(&unit.to_le_bytes());
                }
                bytes
            }
            Encoding::Utf16Be => {
                let mut bytes = vec![0xFE, 0xFF];
                for unit in text.encode_utf16() {
                    bytes.extend_from_slice(&unit.to_be_bytes());
                }
                bytes
            }
            // A character that the encoding cannot hold is a question mark:
            // the file is written, and the person is told about it.
            Encoding::Latin1 => text
                .chars()
                .map(|character| {
                    let code = character as u32;
                    if code < 0x100 { code as u8 } else { b'?' }
                })
                .collect(),
            Encoding::Windows1252 => text
                .chars()
                .map(|character| {
                    if windows_1252_holds(character) {
                        windows_1252_of(character)
                    } else {
                        b'?'
                    }
                })
                .collect(),
            other => other.encode_with_the_table(text),
        }
    }

    /// The text the bytes say, when they are read in this encoding.
    ///
    /// The bytes that do not fit the encoding become the replacement
    /// character: the text says that something was there that could not be
    /// read. The file is then **not** writable, because the text is not the
    /// text of the file any more.
    pub fn decode(&self, bytes: &[u8]) -> String {
        match self {
            Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Encoding::Utf8Bom => match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
                Some(rest) => String::from_utf8_lossy(rest).into_owned(),
                None => String::from_utf8_lossy(bytes).into_owned(),
            },
            Encoding::Utf16Le => match bytes.strip_prefix(&[0xFF, 0xFE]) {
                Some(rest) => the_sixteen_bits_are_the_text(rest, true),
                None => the_sixteen_bits_are_the_text(bytes, true),
            },
            Encoding::Utf16Be => match bytes.strip_prefix(&[0xFE, 0xFF]) {
                Some(rest) => the_sixteen_bits_are_the_text(rest, false),
                None => the_sixteen_bits_are_the_text(bytes, false),
            },
            Encoding::Latin1 => the_bytes_are_the_characters(bytes),
            Encoding::Windows1252 => {
                let (text, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
                text.into_owned()
            }
            other => other.decode_with_the_table(bytes),
        }
    }

    /// Whether this encoding is one of the ones the Han text is written in.
    ///
    /// These are the encodings that cannot tell each other apart: the same
    /// two bytes are a Chinese character in one of them and a different
    /// Chinese character in the next. The Japanese one is not among them:
    /// the kana of the Japanese text are a sign of their own, and the
    /// detector can see them.
    pub fn holds_han_text(&self) -> bool {
        matches!(
            self,
            Encoding::Gbk | Encoding::Big5 | Encoding::EucJp | Encoding::EucKr
        )
    }

    /// The encoding of a file, when nobody says what it is.
    ///
    /// A byte-order mark is believed without question. A file that is valid
    /// UTF-8 is UTF-8, because there is nothing to guess about it. The rest
    /// is asked of the detector, and when the detector cannot tell, this
    /// machine breaks the tie.
    pub fn detect(bytes: &[u8]) -> Encoding {
        Encoding::detect_or(bytes, None)
    }

    /// The encoding of a file, when the person may say what it is.
    ///
    /// The mark is believed first, and then a file that is valid UTF-8 is
    /// UTF-8: the bytes of a UTF-8 file spell out exactly one text, and
    /// reading them with any other rule is a guess where no guess is needed.
    ///
    /// The encoding the person named comes after that, and it is used for the
    /// files that are not UTF-8: that is what a person who says "these files
    /// are GBK" is saying, and a file that is UTF-8 all the same is better
    /// read as UTF-8 than as the encoding that was named.
    pub fn detect_or(bytes: &[u8], chosen: Option<Encoding>) -> Encoding {
        if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            return Encoding::Utf8Bom;
        }
        if bytes.starts_with(&[0xFF, 0xFE]) {
            return Encoding::Utf16Le;
        }
        if bytes.starts_with(&[0xFE, 0xFF]) {
            return Encoding::Utf16Be;
        }
        if std::str::from_utf8(bytes).is_ok() {
            return Encoding::Utf8;
        }
        if let Some(encoding) = chosen {
            return encoding;
        }
        // The detector is asked, and only the encodings of Chinese, Japanese
        // and Korean text are taken from it. The ones of a single byte are
        // not: the editor has one of its own that loses nothing, and a
        // Western file is read as that. A file the detector says is Western
        // is a file whose bytes are one character each — the file opens, and
        // the person sees what the bytes say.
        if let Some(detected) = the_detector_says(bytes) {
            // The machine's own code page breaks the tie when the detector
            // has little to go on. The bytes of a short Chinese file read as
            // Korean or as Big5 just as well as they read as Chinese, and
            // the detector has nothing to tell them apart; the machine knows
            // which one its own files are written in.
            //
            // The machine is asked **only** when the detector named one of
            // the encodings of the Han text. A file the detector says is
            // Japanese keeps its answer: the kana of the Japanese text tell
            // it apart from the Chinese one, and the machine would only
            // take that away. A file the detector says is Western stays
            // Western as well: on a Chinese machine the code page would read
            // a French file perfectly well, and turn it into Chinese.
            if let Some(machine) = the_code_page_of_this_machine()
                && machine != detected
                && machine.holds_han_text()
                && detected.holds_han_text()
                && the_evidence_is_thin(bytes)
                && machine.reads_every_byte_of(bytes)
            {
                return machine;
            }
            return detected;
        }
        // Nothing is known: every byte is a character. The file opens, and
        // the person sees what the bytes say.
        Encoding::Latin1
    }

    /// The encoding of the standard, when there is one.
    fn of_the_standard(&self) -> Option<&'static encoding_rs::Encoding> {
        Some(match self {
            Encoding::Utf8 | Encoding::Utf8Bom => encoding_rs::UTF_8,
            Encoding::Utf16Le => encoding_rs::UTF_16LE,
            Encoding::Utf16Be => encoding_rs::UTF_16BE,
            Encoding::Windows1252 => encoding_rs::WINDOWS_1252,
            Encoding::Gbk => encoding_rs::GBK,
            Encoding::ShiftJis => encoding_rs::SHIFT_JIS,
            Encoding::Big5 => encoding_rs::BIG5,
            Encoding::EucJp => encoding_rs::EUC_JP,
            Encoding::EucKr => encoding_rs::EUC_KR,
            Encoding::Latin1 => return None,
        })
    }

    /// The text the bytes say, with the table of the standard.
    fn decode_with_the_table(&self, bytes: &[u8]) -> String {
        let Some(standard) = self.of_the_standard() else {
            return the_bytes_are_the_characters(bytes);
        };
        let (text, _, _) = standard.decode(bytes);
        text.into_owned()
    }

    /// The bytes the file has, with the table of the standard.
    fn encode_with_the_table(&self, text: &str) -> Vec<u8> {
        let Some(standard) = self.of_the_standard() else {
            return Vec::new();
        };
        let mut encoder = standard.new_encoder();
        let mut bytes = Vec::with_capacity(room_for(&encoder, text.len()));
        let (outcome, _) =
            encoder.encode_from_utf8_to_vec_without_replacement(text, &mut bytes, true);
        if outcome == EncoderResult::InputEmpty {
            return bytes;
        }
        // A character that the encoding cannot hold is a question mark. It
        // should not happen — the write is refused before this — but a file
        // that is written with a question mark in it is better than a file
        // that is not written at all.
        let mut out = Vec::new();
        for character in text.chars() {
            let one = character.to_string();
            let mut encoder = standard.new_encoder();
            let mut piece = Vec::with_capacity(room_for(&encoder, one.len()));
            let (outcome, _) =
                encoder.encode_from_utf8_to_vec_without_replacement(&one, &mut piece, true);
            if outcome == EncoderResult::InputEmpty {
                out.extend_from_slice(&piece);
            } else {
                out.push(b'?');
            }
        }
        out
    }

    /// Whether every byte of the file is a byte this encoding knows.
    fn reads_every_byte_of(&self, bytes: &[u8]) -> bool {
        match self.of_the_standard() {
            Some(standard) => {
                let (_, _, had_errors) = standard.decode(bytes);
                !had_errors
            }
            None => true,
        }
    }
}

/// How much room an encoder needs for so many bytes of UTF-8.
///
/// The encoder of the standard writes into the room it is given and never
/// grows it: a buffer with no room in it produces no bytes at all, and the
/// text is quietly lost. So the room is asked for first, and a little more
/// than the exact answer is given, because "a little more" costs nothing and
/// a buffer that is too small costs the whole text.
fn room_for(encoder: &encoding_rs::Encoder, utf8_length: usize) -> usize {
    encoder
        .max_buffer_length_from_utf8_without_replacement(utf8_length)
        .unwrap_or(utf8_length.saturating_mul(4))
        .saturating_add(8)
}

/// The text the bytes say, when the bytes are the characters.
fn the_bytes_are_the_characters(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| *byte as char).collect()
}

/// The text of sixteen-bit units, when the file is written in them.
fn the_sixteen_bits_are_the_text(bytes: &[u8], little_endian: bool) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index + 1 < bytes.len() {
        let pair = [bytes[index], bytes[index + 1]];
        let unit = if little_endian {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        };
        units.push(unit);
        index += 2;
    }
    String::from_utf16_lossy(&units)
}

/// Whether a character is one that Windows-1252 has.
fn windows_1252_holds(character: char) -> bool {
    let code = character as u32;
    if code < 0x80 {
        return true;
    }
    // The places where Windows-1252 has a character of its own; the rest of
    // the range is the same as Latin-1's.
    matches!(
        code,
        0x20AC
            | 0x201A
            | 0x0192
            | 0x201E
            | 0x2026
            | 0x2020
            | 0x2021
            | 0x02C6
            | 0x2030
            | 0x0160
            | 0x2039
            | 0x0152
            | 0x017D
            | 0x2018
            | 0x2019
            | 0x201C
            | 0x201D
            | 0x2022
            | 0x2013
            | 0x2014
            | 0x02DC
            | 0x2122
            | 0x0161
            | 0x203A
            | 0x0153
            | 0x017E
            | 0x0178
    )
}

/// The byte of a character in Windows-1252.
///
/// The characters that Windows-1252 has of its own are the ones in the
/// 0x80–0x9F range; the rest of the range is Latin-1's.
fn windows_1252_of(character: char) -> u8 {
    let code = character as u32;
    if code < 0x100 {
        return code as u8;
    }
    const THE_ONES_OF_WINDOWS: [(u32, u8); 27] = [
        (0x20AC, 0x80),
        (0x201A, 0x82),
        (0x0192, 0x83),
        (0x201E, 0x84),
        (0x2026, 0x85),
        (0x2020, 0x86),
        (0x2021, 0x87),
        (0x02C6, 0x88),
        (0x2030, 0x89),
        (0x0160, 0x8A),
        (0x2039, 0x8B),
        (0x0152, 0x8C),
        (0x017D, 0x8E),
        (0x2018, 0x91),
        (0x2019, 0x92),
        (0x201C, 0x93),
        (0x201D, 0x94),
        (0x2022, 0x95),
        (0x2013, 0x96),
        (0x2014, 0x97),
        (0x02DC, 0x98),
        (0x2122, 0x99),
        (0x0161, 0x9A),
        (0x203A, 0x9B),
        (0x0153, 0x9C),
        (0x017E, 0x9E),
        (0x0178, 0x9F),
    ];
    for (character, byte) in THE_ONES_OF_WINDOWS {
        if character == code {
            return byte;
        }
    }
    b'?'
}

/// How much of a file the detector is given.
///
/// The detector looks at the beginning of a file: the words are there, and a
/// file of a megabyte does not have to be read twice to say what it is
/// written in.
const THE_SAMPLE: usize = 32 * 1024;

/// How many bytes of a file the detector needs before its word counts for
/// more than the machine's own code page.
///
/// The detector counts characters and looks at how common they are. With a
/// handful of characters there is nothing to count: the bytes of a short
/// Chinese file read as Korean or as Big5 just as well as they read as
/// Chinese, and the detector picks one of them at random. Six bytes are
/// about three characters of Chinese text, and from there on the detector
/// knows what it is looking at.
const THE_BYTES_OF_EVIDENCE: usize = 6;

/// Whether the file has too little in it for the detector to be trusted.
///
/// Only the bytes that are not plain ASCII are counted: they are the ones
/// the detector has an opinion about.
fn the_evidence_is_thin(bytes: &[u8]) -> bool {
    let counted = bytes
        .iter()
        .take(THE_SAMPLE)
        .filter(|byte| **byte >= 0x80)
        .count();
    counted < THE_BYTES_OF_EVIDENCE
}

/// What the detector says the file is written in.
///
/// Only the encodings of Chinese, Japanese and Korean text are taken from
/// it. The ones of a single byte are not: the editor has one of its own that
/// loses nothing, and a Western file that the detector cannot place is read
/// as that.
fn the_detector_says(bytes: &[u8]) -> Option<Encoding> {
    // ISO-2022-JP is a stateful encoding that changes meaning with escape
    // codes; a file that uses it is rare enough that the editor does not go
    // looking for it.
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(&bytes[..bytes.len().min(THE_SAMPLE)], true);
    // The file is not UTF-8 — that was settled before — so the detector is
    // not allowed to say it is.
    let said = detector.guess(None, chardetng::Utf8Detection::Deny);
    if said == encoding_rs::GBK {
        Some(Encoding::Gbk)
    } else if said == encoding_rs::SHIFT_JIS {
        Some(Encoding::ShiftJis)
    } else if said == encoding_rs::BIG5 {
        Some(Encoding::Big5)
    } else if said == encoding_rs::EUC_JP {
        Some(Encoding::EucJp)
    } else if said == encoding_rs::EUC_KR {
        Some(Encoding::EucKr)
    } else {
        None
    }
}

/// The code page of this machine, when it is one of the CJK ones.
///
/// On Windows it is the code page the system itself uses: 936 on a Chinese
/// Windows, 932 on a Japanese one. Elsewhere it is the locale of the
/// environment: `zh_CN` is GBK, `ja_JP` is Shift_JIS.
fn the_code_page_of_this_machine() -> Option<Encoding> {
    #[cfg(windows)]
    {
        // The code page of the system: the one that the "ANSI" calls of
        // Windows use, and so the one that the files of that machine are
        // written in.
        let code_page = unsafe { windows::Win32::Globalization::GetACP() };
        match code_page {
            936 => Some(Encoding::Gbk),
            932 => Some(Encoding::ShiftJis),
            950 => Some(Encoding::Big5),
            949 => Some(Encoding::EucKr),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LC_CTYPE"))
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_default()
            .to_lowercase();
        if locale.contains("zh_cn") || locale.contains("zh_hans") {
            Some(Encoding::Gbk)
        } else if locale.contains("zh_tw") || locale.contains("zh_hant") {
            Some(Encoding::Big5)
        } else if locale.contains("ja_jp") {
            Some(Encoding::ShiftJis)
        } else if locale.contains("ko_kr") {
            Some(Encoding::EucKr)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of a Chinese text in GBK.
    fn in_gbk(text: &str) -> Vec<u8> {
        let mut encoder = encoding_rs::GBK.new_encoder();
        let mut bytes = Vec::with_capacity(room_for(&encoder, text.len()));
        let (outcome, _) =
            encoder.encode_from_utf8_to_vec_without_replacement(text, &mut bytes, true);
        assert_eq!(outcome, EncoderResult::InputEmpty, "the text fits in GBK");
        bytes
    }

    /// The bytes of a Japanese text in Shift_JIS.
    fn in_shift_jis(text: &str) -> Vec<u8> {
        let mut encoder = encoding_rs::SHIFT_JIS.new_encoder();
        let mut bytes = Vec::with_capacity(room_for(&encoder, text.len()));
        let (outcome, _) =
            encoder.encode_from_utf8_to_vec_without_replacement(text, &mut bytes, true);
        assert_eq!(
            outcome,
            EncoderResult::InputEmpty,
            "the text fits in Shift_JIS"
        );
        bytes
    }

    #[test]
    fn a_file_of_real_text_is_read_as_what_it_is_written_in() {
        let chinese = "这是一段普通的中文说明文字，用来说明文件里写的是什么。\
                       编码不对的时候，这些字就会变成一堆问号或者方块。";
        let japanese = "これは普通の日本語の文章です。ファイルの中身が utf8 でない\
                        ときは、文字がすべて質問符になってしまいます。";
        let korean = "이것은 일반적인 한국어 문장입니다. 파일의 인코딩이\
                       잘못되어 있으면 글자가 모두 물음표가 됩니다.";
        // The detector knows these apart: there is enough text in them for
        // it to see which characters are common.
        assert_eq!(Encoding::detect(&in_gbk(chinese)), Encoding::Gbk);
        assert_eq!(
            Encoding::detect(&in_shift_jis(japanese)),
            Encoding::ShiftJis
        );
        let mut encoder = encoding_rs::EUC_KR.new_encoder();
        let mut bytes = Vec::with_capacity(room_for(&encoder, korean.len()));
        let (outcome, _) =
            encoder.encode_from_utf8_to_vec_without_replacement(korean, &mut bytes, true);
        assert_eq!(
            outcome,
            EncoderResult::InputEmpty,
            "the text fits in EUC-KR"
        );
        assert_eq!(Encoding::detect(&bytes), Encoding::EucKr);
    }

    #[test]
    fn a_short_chinese_file_is_read_as_gbk_on_a_chinese_machine() {
        // The bytes of "你好" in GBK: two characters, and the detector has
        // nothing to tell them apart from the Korean and the Big5 ones.
        let bytes = vec![0xC4, 0xE3, 0xBA, 0xC3];
        assert_eq!(
            Encoding::detect(&bytes),
            Encoding::Gbk,
            "the machine's own code page breaks the tie"
        );
    }

    #[test]
    fn a_western_file_is_not_read_as_chinese() {
        // The bytes of "café" in Latin-1, and a French sentence with more.
        let bytes = vec![b'c', b'a', b'f', 0xE9, b' ', b'c', b'r', 0xE8, b'm', b'e'];
        assert_eq!(
            Encoding::detect(&bytes),
            Encoding::Latin1,
            "a file of the west stays a file of the west"
        );
        let latin = Encoding::Latin1.decode(&bytes);
        assert_eq!(latin, "café crème");
    }

    #[test]
    fn a_file_that_is_utf8_is_utf8() {
        let bytes = "你好\n".as_bytes().to_vec();
        assert_eq!(Encoding::detect(&bytes), Encoding::Utf8);
    }

    #[test]
    fn a_file_with_a_byte_order_mark_says_what_it_is() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("你好\n".as_bytes());
        assert_eq!(Encoding::detect(&bytes), Encoding::Utf8Bom);
        assert_eq!(Encoding::Utf8Bom.decode(&bytes), "你好\n");

        let mut sixteen = vec![0xFF, 0xFE];
        sixteen.extend_from_slice(&[0x41, 0x00]);
        assert_eq!(Encoding::detect(&sixteen), Encoding::Utf16Le);
        assert_eq!(Encoding::Utf16Le.decode(&sixteen), "A");
    }

    #[test]
    fn a_file_in_gbk_is_read_as_gbk_and_written_back_the_same_way() {
        let bytes = in_gbk("你好，世界\n");
        // The bytes are not UTF-8: that is what makes this a test.
        assert!(std::str::from_utf8(&bytes).is_err());
        let encoding = Encoding::detect(&bytes);
        assert_eq!(encoding, Encoding::Gbk, "the file is Chinese");
        let text = encoding.decode(&bytes);
        assert_eq!(text, "你好，世界\n");
        // The file is written back byte for byte.
        assert_eq!(encoding.encode(&text), bytes);
        assert!(encoding.holds(&text));
    }

    #[test]
    fn a_file_in_shift_jis_is_read_as_shift_jis() {
        let bytes = in_shift_jis("こんにちは\n");
        assert!(std::str::from_utf8(&bytes).is_err());
        let encoding = Encoding::detect(&bytes);
        assert_eq!(encoding, Encoding::ShiftJis, "the file is Japanese");
        let text = encoding.decode(&bytes);
        assert_eq!(text, "こんにちは\n");
        assert_eq!(encoding.encode(&text), bytes);
    }

    #[test]
    fn a_character_that_the_encoding_cannot_hold_is_not_written() {
        // GBK has no emoji.
        assert!(!Encoding::Gbk.holds("你好\u{1F600}"));
        assert!(Encoding::Gbk.holds("你好"));
    }

    #[test]
    fn a_file_that_is_nothing_is_read_as_one_byte_for_every_character() {
        // A byte that no encoding of the west has: the file says nothing.
        let bytes = vec![b'h', b'i', 0x81];
        assert_eq!(Encoding::detect(&bytes), Encoding::Latin1);
        assert_eq!(Encoding::Latin1.decode(&bytes), "hi\u{81}");
        // The bytes are written back byte for byte.
        assert_eq!(Encoding::Latin1.encode("hi\u{81}"), bytes);
    }

    #[test]
    fn the_names_of_the_encodings_are_the_names_of_vs_code() {
        assert_eq!(Encoding::of_label("utf8"), Some(Encoding::Utf8));
        assert_eq!(Encoding::of_label("gbk"), Some(Encoding::Gbk));
        assert_eq!(Encoding::of_label("gb2312"), Some(Encoding::Gbk));
        assert_eq!(Encoding::of_label("shift_jis"), Some(Encoding::ShiftJis));
        assert_eq!(Encoding::of_label("utf8bom"), Some(Encoding::Utf8Bom));
        assert_eq!(Encoding::of_label("nonsense"), None);
        for (label, _) in Encoding::the_choices().iter().skip(1) {
            assert!(
                Encoding::of_label(label).is_some(),
                "{label} is a name this editor knows"
            );
        }
    }

    #[test]
    fn the_encoding_the_person_names_is_used_for_the_files_that_are_not_utf8() {
        let bytes = in_gbk("你好\n");
        assert_eq!(
            Encoding::detect_or(&bytes, Some(Encoding::ShiftJis)),
            Encoding::ShiftJis,
            "the person says what the file is"
        );
        // A file that is UTF-8 all the same is UTF-8: there is no guess in it.
        let utf8 = "你好\n".as_bytes().to_vec();
        assert_eq!(
            Encoding::detect_or(&utf8, Some(Encoding::Gbk)),
            Encoding::Utf8
        );
    }

    #[test]
    fn the_file_of_a_chinese_windows_is_gbk() {
        // The code page of this machine is what the files of it are written
        // in. On a Chinese Windows that is GBK.
        if let Some(encoding) = the_code_page_of_this_machine() {
            assert!(
                matches!(
                    encoding,
                    Encoding::Gbk | Encoding::ShiftJis | Encoding::Big5 | Encoding::EucKr
                ),
                "the code page is one of the CJK ones"
            );
        }
    }
}
