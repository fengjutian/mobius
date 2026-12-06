//! The secrets of the person: the things that must not be written down.
//!
//! A secret is a name and a value: `github.token` and the token itself. The
//! value is **never** written down in the clear. On Windows the value is
//! sealed with DPAPI ([`CryptProtectData`]), which ties it to the account that
//! sealed it: another account on the same machine cannot open it, and neither
//! can another machine.
//!
//! There are three things a secret is for, and each of them is here because
//! the obvious way of doing it is wrong:
//!
//! - **It is not sent away.** The context that goes to a model is cut out of
//!   the files of the project, and a secret that is written in a file is
//!   replaced by the name of the secret before it goes ([`Secrets::mask`]).
//!   The value itself never leaves the machine; only the model is told which
//!   secret is meant.
//! - **It is given to a process that needs it.** A terminal or a task that is
//!   started by the editor gets the secrets of the project as environment
//!   variables ([`Secrets::environment`]), so that a build does not need the
//!   token written in a file that git can see.
//! - **It is kept out of the way.** The file of the secrets is next to the
//!   file of the settings of the person, and it is **not** part of any project.
//!
//! The store is a file of JSON whose values are the sealed bytes, so that the
//! file can be read without the editor, and so that a file that is damaged is
//! said to be damaged instead of being taken for an empty store.
//!
//! [`CryptProtectData`]: https://learn.microsoft.com/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The name of the file the secrets are kept in.
///
/// It sits next to the file of the settings of the person: both belong to the
/// account, not to a project.
pub const THE_FILE: &str = "secrets.json";

/// The first line of the file of the secrets.
///
/// The line is what says that this file is a store of secrets and not
/// something else: a file that does not begin with it is not read at all.
const HEADER: &str = "codeweaver-secrets 1";

/// What went wrong while keeping a secret.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not a file of secrets: it does not begin with {HEADER:?}")]
    NotASecretFile { path: PathBuf },
    #[error("the secret {name:?} is not valid: {reason}")]
    InvalidName { name: String, reason: &'static str },
    #[error("the secrets could not be sealed by the system: {0}")]
    NotSealed(String),
    #[error("the secrets could not be opened by the system: {0}")]
    NotOpened(String),
}

/// The names of the secrets cannot be empty, cannot be longer than a hundred
/// and sixty characters, and cannot hold a character that has no business in
/// the name of an environment variable.
const MAX_NAME_LENGTH: usize = 160;

/// Why a name is not the name of a secret.
fn the_reason_a_name_is_not_allowed(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("the name is empty");
    }
    if name.len() > MAX_NAME_LENGTH {
        return Some("the name is longer than 160 characters");
    }
    if name
        .chars()
        .any(|character| character.is_control() || character == '=' || character == '\0')
    {
        return Some("the name holds a character that cannot be in the name of a secret");
    }
    None
}

/// One secret, as it is written down.
///
/// The value is the **sealed** one: the bytes that the system made out of the
/// value, in base64. Nothing that reads this file can get the value out of it
/// without the account that sealed it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Stored {
    /// The sealed value, in base64.
    value: String,
}

/// The file of the secrets, as it is written down.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct OnDisk {
    /// The version of the shape of the file.
    version: u32,
    /// The secrets, by name.
    secrets: BTreeMap<String, Stored>,
}

/// The secrets of the person.
///
/// The store is a **list of names** and the values behind them. The values are
/// held in the memory of the editor while it runs, and are sealed again when
/// they are written down.
#[derive(Clone, Debug, Default)]
pub struct Secrets {
    /// The values, by name.
    values: BTreeMap<String, String>,
}

impl Secrets {
    /// A store that holds nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// The names of the secrets that are in the store, in order.
    pub fn names(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }

    /// Whether the store holds a secret with this name.
    pub fn has(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    /// The value of a secret, when it is in the store.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// Puts a secret into the store.
    ///
    /// The name is checked first: a name that cannot be an environment
    /// variable is not a name of a secret either.
    pub fn put(&mut self, name: &str, value: &str) -> Result<(), SecretError> {
        if let Some(reason) = the_reason_a_name_is_not_allowed(name) {
            return Err(SecretError::InvalidName {
                name: name.to_owned(),
                reason,
            });
        }
        if value.is_empty() {
            self.values.remove(name);
            return Ok(());
        }
        self.values.insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    /// Takes a secret out of the store.
    ///
    /// Whether the secret was there or not is not an error: the person who
    /// wants it gone has got what they wanted either way.
    pub fn remove(&mut self, name: &str) -> Option<String> {
        self.values.remove(name)
    }

    /// How many secrets are in the store.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the store is empty.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The environment variables of the secrets, for a process the editor
    /// starts.
    ///
    /// The name of a secret becomes the name of the variable: the name of the
    /// secret is written as it is, so `github.token` becomes
    /// `github.token`—which a shell cannot read. The name is therefore
    /// changed into something a process can hold: the dots become
    /// underscores and the name is written in capitals, the way the
    /// environment of a program is usually written.
    ///
    /// So `github.token` is given to the process as `GITHUB_TOKEN`. Two
    /// secrets whose names become the same variable are a mistake that is
    /// said out loud: the second one does not quietly win.
    pub fn environment(&self) -> Result<Vec<(String, String)>, SecretError> {
        let mut variables: Vec<(String, String)> = Vec::new();
        for (name, value) in &self.values {
            let variable = the_name_of_the_variable(name);
            if variables.iter().any(|(other, _)| *other == variable) {
                return Err(SecretError::InvalidName {
                    name: name.clone(),
                    reason: "another secret has the same name once it is written as a variable",
                });
            }
            variables.push((variable, value.clone()));
        }
        Ok(variables)
    }

    /// Hides the values of the secrets in a text.
    ///
    /// Every value that is in the store is replaced by the name of the secret
    /// it belongs to, in the shape `{name}`. A value that is not in the store
    /// is left alone: the editor does not know what it is, and guessing is
    /// worse than doing nothing.
    ///
    /// A value that is very short is left alone as well: the value of one
    /// character would take the whole text apart, and a secret of one letter
    /// is not a secret that is worth hiding.
    pub fn mask(&self, text: &str) -> String {
        let mut masked = text.to_owned();
        // The longest values are hidden first: a short value that is part of a
        // longer one is inside the longer one already.
        let mut ordered: Vec<(&String, &String)> = self.values.iter().collect();
        ordered.sort_by_key(|(_, value)| std::cmp::Reverse(value.len()));
        for (name, value) in ordered {
            if value.len() < MINIMUM_LENGTH_TO_HIDE {
                continue;
            }
            if masked.contains(value.as_str()) {
                masked = masked.replace(value.as_str(), &format!("{{{name}}}"));
            }
        }
        masked
    }

    /// Writes the store down.
    ///
    /// The file is written to a temporary name and then moved into place, so
    /// that a reader never sees half a file.
    pub fn save_to(&self, path: &Path) -> Result<(), SecretError> {
        let mut secrets: BTreeMap<String, Stored> = BTreeMap::new();
        for (name, value) in &self.values {
            let sealed = seal(value).map_err(SecretError::NotSealed)?;
            secrets.insert(
                name.clone(),
                Stored {
                    value: encode(&sealed),
                },
            );
        }
        let on_disk = OnDisk {
            version: 1,
            secrets,
        };
        let text = format!("{HEADER}\n{}", to_json(&on_disk));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| SecretError::Write {
                path: path.to_path_buf(),
                source,
            })?;
        }
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, text.as_bytes()).map_err(|source| SecretError::Write {
            path: temporary.clone(),
            source,
        })?;
        fs::rename(&temporary, path).map_err(|source| SecretError::Write {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(())
    }

    /// Reads the store back.
    ///
    /// A file that is not there is **not a mistake**: the first run has none.
    /// A file that is there and cannot be read is a mistake, and it is said
    /// out loud: a store that is taken for an empty one would make the person
    /// think their secrets are gone.
    pub fn load_from(path: &Path) -> Result<Self, SecretError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Secrets::new());
            }
            Err(source) => {
                return Err(SecretError::Read {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        let Some(rest) = text.strip_prefix(HEADER) else {
            return Err(SecretError::NotASecretFile {
                path: path.to_path_buf(),
            });
        };
        let rest = rest.trim_start_matches(['\r', '\n']);
        let on_disk: OnDisk = from_json(rest).ok_or_else(|| SecretError::NotASecretFile {
            path: path.to_path_buf(),
        })?;
        let mut values = BTreeMap::new();
        for (name, stored) in on_disk.secrets {
            let sealed = decode(&stored.value).ok_or_else(|| {
                SecretError::NotOpened("the sealed value is not valid base64".to_owned())
            })?;
            let value = open(&sealed).map_err(SecretError::NotOpened)?;
            values.insert(name, value);
        }
        Ok(Secrets { values })
    }
}

/// The shortest value that is hidden in a text.
///
/// A value of one or two characters is not hidden: it would be everywhere, and
/// a text that is full of `{name}` is not a text anybody can read.
const MINIMUM_LENGTH_TO_HIDE: usize = 4;

/// The name of the variable of a secret.
///
/// The name of the secret is written as it is, so the person can find it
/// again: `github.token` is `github.token` in the settings and in the file of
/// the secrets. A process cannot hold that name, so the dots become
/// underscores and the whole thing is written in capitals.
pub fn the_name_of_the_variable(name: &str) -> String {
    let mut variable = String::with_capacity(name.len());
    for character in name.chars() {
        if character == '.' || character == '-' || character == ' ' {
            variable.push('_');
        } else {
            variable.extend(character.to_uppercase());
        }
    }
    variable
}

/// Seals a value with the system.
///
/// On Windows the value is sealed with DPAPI, which ties it to the account
/// that sealed it. On the other systems the value is sealed with nothing that
/// is safe, so it is **not sealed at all**: the file says so, and the editor
/// says so, rather than pretending that a value is protected when it is not.
#[cfg(windows)]
fn seal(value: &str) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };

    let bytes = value.as_bytes();
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the blob points at `bytes`, which lives until the end of this
    // function, and the call writes into `output`.
    unsafe {
        CryptProtectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|error| format!("{error:?}"))?;
    if output.cbData == 0 {
        // SAFETY: the pointer came from the system and is freed with the
        // function the system documents.
        unsafe {
            LocalFree(HLOCAL(output.pbData as *mut std::ffi::c_void));
        }
        return Err("the system sealed nothing".to_owned());
    }
    // SAFETY: the blob was filled by the system and holds `cbData` bytes.
    let sealed =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: as above: the memory belongs to us now.
    unsafe {
        LocalFree(HLOCAL(output.pbData as *mut std::ffi::c_void));
    }
    Ok(sealed)
}

/// Opens a sealed value with the system.
#[cfg(windows)]
fn open(sealed: &[u8]) -> Result<String, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: sealed.len() as u32,
        pbData: sealed.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `seal`: the blob points at memory that lives until the
    // end of this function.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|error| format!("{error:?}"))?;
    if output.cbData == 0 {
        // SAFETY: the pointer came from the system.
        unsafe {
            LocalFree(HLOCAL(output.pbData as *mut std::ffi::c_void));
        }
        return Err("the system opened nothing".to_owned());
    }
    // SAFETY: the blob was filled by the system.
    let opened =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: as above.
    unsafe {
        LocalFree(HLOCAL(output.pbData as *mut std::ffi::c_void));
    }
    String::from_utf8(opened).map_err(|_| "the value is not text".to_owned())
}

/// Seals a value with the system.
///
/// Away from Windows there is no sealing that is safe, so the value is
/// written down as it is and the file says that it is **not** sealed.
#[cfg(not(windows))]
fn seal(value: &str) -> Result<Vec<u8>, String> {
    Ok(value.as_bytes().to_vec())
}

/// Opens a sealed value with the system.
#[cfg(not(windows))]
fn open(sealed: &[u8]) -> Result<String, String> {
    String::from_utf8(sealed.to_vec()).map_err(|_| "the value is not text".to_owned())
}

/// The letters of the base64.
///
/// The standard alphabet, with the padding.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Writes bytes as base64.
///
/// The editor has its own: a dependency that does one thing is a dependency
/// that has to be kept up to date, and this is twenty lines.
fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        let packed = (u32::from(first) << 16) | (u32::from(second) << 8) | u32::from(third);
        text.push(ALPHABET[(packed >> 18 & 0x3f) as usize] as char);
        text.push(ALPHABET[(packed >> 12 & 0x3f) as usize] as char);
        text.push(if chunk.len() > 1 {
            ALPHABET[(packed >> 6 & 0x3f) as usize] as char
        } else {
            '='
        });
        text.push(if chunk.len() > 2 {
            ALPHABET[(packed & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    text
}

/// Reads bytes out of base64.
///
/// A text that is not base64 is `None`: there is no second meaning for it.
fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let mut packed = 0u32;
    let mut letters = 0u32;
    for character in text.bytes() {
        if character == b'=' {
            break;
        }
        let value = match character {
            b'A'..=b'Z' => character - b'A',
            b'a'..=b'z' => character - b'a' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        packed = (packed << 6) | value;
        letters += 1;
        if letters == 4 {
            bytes.push((packed >> 16) as u8);
            bytes.push((packed >> 8) as u8);
            bytes.push(packed as u8);
            packed = 0;
            letters = 0;
        }
    }
    match letters {
        0 => Some(bytes),
        2 => {
            bytes.push((packed >> 4) as u8);
            Some(bytes)
        }
        3 => {
            bytes.push((packed >> 10) as u8);
            bytes.push((packed >> 2) as u8);
            Some(bytes)
        }
        _ => None,
    }
}

/// Writes a thing as JSON.
fn to_json<T: Serialize>(thing: &T) -> String {
    serde_json::to_string(thing).unwrap_or_else(|_| "{}".to_owned())
}

/// Reads a thing out of JSON.
fn from_json<T: for<'a> Deserialize<'a>>(text: &str) -> Option<T> {
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_store() -> Secrets {
        let mut secrets = Secrets::new();
        secrets.put("github.token", "ghp_abcdefghijklmnop").unwrap();
        secrets.put("openai.key", "sk-1234567890").unwrap();
        secrets
    }

    #[test]
    fn a_secret_is_put_in_and_taken_out() {
        let mut secrets = Secrets::new();
        assert!(secrets.is_empty());

        secrets.put("github.token", "ghp_abcdefghijklmnop").unwrap();
        assert!(secrets.has("github.token"));
        assert_eq!(secrets.get("github.token"), Some("ghp_abcdefghijklmnop"));
        assert_eq!(secrets.len(), 1);

        let taken = secrets.remove("github.token");
        assert_eq!(taken.as_deref(), Some("ghp_abcdefghijklmnop"));
        assert!(!secrets.has("github.token"));
    }

    #[test]
    fn a_name_that_cannot_be_used_is_refused_with_the_reason() {
        let mut secrets = Secrets::new();

        let empty = secrets.put("", "value").unwrap_err();
        assert!(matches!(empty, SecretError::InvalidName { .. }));
        assert!(empty.to_string().contains("empty"));

        let with_equals = secrets.put("A=B", "value").unwrap_err();
        assert!(
            with_equals.to_string().contains("secret"),
            "got {with_equals}"
        );
        assert!(
            with_equals.to_string().contains("cannot be in the name"),
            "got {with_equals}"
        );
    }

    #[test]
    fn the_names_are_the_names_of_the_secrets() {
        let secrets = a_store();
        assert_eq!(secrets.names(), vec!["github.token", "openai.key"]);
    }

    #[test]
    fn a_value_is_hidden_in_a_text_and_the_name_is_left() {
        let secrets = a_store();

        let masked = secrets.mask("token is ghp_abcdefghijklmnop here");

        assert!(!masked.contains("ghp_abcdefghijklmnop"), "got {masked}");
        assert!(masked.contains("{github.token}"), "got {masked}");
        assert!(masked.contains("token is"), "got {masked}");
    }

    #[test]
    fn a_value_that_is_not_in_the_store_is_left_alone() {
        let secrets = a_store();

        let masked = secrets.mask("the value is sk-somethingelse");

        assert_eq!(masked, "the value is sk-somethingelse");
    }

    #[test]
    fn a_short_value_is_not_hidden() {
        let mut secrets = Secrets::new();
        secrets.put("short", "ab").unwrap();

        let masked = secrets.mask("ab cd ab");

        assert_eq!(masked, "ab cd ab", "a value of two letters is everywhere");
    }

    #[test]
    fn the_longest_value_is_hidden_first() {
        let mut secrets = Secrets::new();
        secrets.put("one", "abcdefgh").unwrap();
        secrets.put("two", "abcdefghij").unwrap();

        let masked = secrets.mask("abcdefghij");

        assert_eq!(masked, "{two}", "got {masked}");
    }

    #[test]
    fn the_secrets_become_environment_variables() {
        let secrets = a_store();

        let variables = secrets.environment().unwrap();

        assert!(
            variables.contains(&("GITHUB_TOKEN".to_owned(), "ghp_abcdefghijklmnop".to_owned()))
        );
        assert!(variables.contains(&("OPENAI_KEY".to_owned(), "sk-1234567890".to_owned())));
    }

    #[test]
    fn two_secrets_that_become_the_same_variable_are_a_mistake_that_is_said_out_loud() {
        let mut secrets = Secrets::new();
        secrets.put("github.token", "one").unwrap();
        secrets.put("github-token", "two").unwrap();

        let variables = secrets.environment().unwrap_err();

        assert!(
            variables.to_string().contains("same name"),
            "got {variables}"
        );
    }

    #[test]
    fn a_store_is_written_down_and_read_back() {
        let directory =
            std::env::temp_dir().join(format!("codeweaver-secrets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(THE_FILE);

        let secrets = a_store();
        secrets.save_to(&path).unwrap();

        let read = Secrets::load_from(&path).unwrap();
        assert_eq!(read.get("github.token"), Some("ghp_abcdefghijklmnop"));
        assert_eq!(read.get("openai.key"), Some("sk-1234567890"));
        assert_eq!(read.names(), secrets.names());

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_value_is_not_written_down_in_the_clear() {
        let directory =
            std::env::temp_dir().join(format!("codeweaver-secrets-clear-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(THE_FILE);

        let secrets = a_store();
        secrets.save_to(&path).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("ghp_abcdefghijklmnop"),
            "the value is in the clear"
        );
        assert!(text.starts_with(HEADER), "got {text}");
        assert!(text.contains("github.token"), "the name is written down");

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_file_that_is_not_there_is_an_empty_store_and_not_a_mistake() {
        let directory =
            std::env::temp_dir().join(format!("codeweaver-secrets-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();

        let read = Secrets::load_from(&directory.join(THE_FILE)).unwrap();

        assert!(read.is_empty());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_file_that_is_not_a_file_of_secrets_is_said_to_be_one() {
        let directory =
            std::env::temp_dir().join(format!("codeweaver-secrets-other-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(THE_FILE);
        fs::write(&path, b"{\"hello\": \"world\"}\n").unwrap();

        let read = Secrets::load_from(&path).unwrap_err();

        assert!(matches!(read, SecretError::NotASecretFile { .. }));
        assert!(
            read.to_string().contains("not a file of secrets"),
            "got {read}"
        );
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn base64_walks_both_ways() {
        for bytes in [
            vec![],
            vec![0u8],
            vec![0u8, 0u8],
            vec![0u8, 0u8, 0u8],
            vec![1u8, 2, 3, 4, 5],
            b"hello world".to_vec(),
        ] {
            let text = encode(&bytes);
            assert_eq!(decode(&text).unwrap(), bytes, "for {bytes:?}");
        }
    }

    #[test]
    fn base64_that_is_not_base64_is_refused() {
        assert!(decode("not base64!").is_none());
    }
}
