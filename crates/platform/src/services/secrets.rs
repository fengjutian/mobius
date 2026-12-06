//! The secrets of the person, as the editor uses them.
//!
//! The store itself lives in [`codeweaver_workspace::secrets`]: this module is
//! the wiring — where the file is, when it is read, and who is allowed to see
//! what.
//!
//! Three rules shape the wiring, and each of them exists because the obvious
//! way of doing it leaks:
//!
//! - **The value never goes into a model.** What goes is the *name* of the
//!   secret: the model is told that `{github.token}` is there, not what it
//!   is. The place where that happens is
//!   [`crate::services::context`], and it happens on the way out.
//! - **The value goes to the processes the editor starts.** A terminal or a
//!   task gets the secrets of the person as environment variables, so a build
//!   does not need the token written in a file that git can see.
//! - **The value is not written down in the clear.** The file is sealed with
//!   DPAPI, which ties it to the account that sealed it.

use std::path::{Path, PathBuf};

use codeweaver_workspace::secrets::{SecretError, Secrets};

/// The secrets of the person, as the editor holds them.
///
/// The store is read when the editor starts and written when it changes. A
/// file that cannot be read is said out loud, and the editor carries on with
/// an empty store: a broken file of secrets must not stop the editor from
/// opening.
#[derive(Clone, Debug, Default)]
pub struct SecretStore {
    /// The store itself.
    secrets: Secrets,
    /// The file the store is in, when there is one.
    path: Option<PathBuf>,
    /// What could not be read or written, one line per mistake.
    errors: Vec<String>,
}

impl SecretStore {
    /// Reads the store from the file next to the settings of the person.
    ///
    /// The file of the secrets sits next to the file of the settings: both
    /// belong to the account, and neither belongs to a project.
    pub fn read(settings_path: Option<&Path>) -> Self {
        let path = settings_path.map(|path| {
            path.parent()
                .unwrap_or_else(|| Path::new("."))
                .join(codeweaver_workspace::secrets::THE_FILE)
        });
        let Some(path) = path.clone() else {
            return SecretStore::default();
        };
        match Secrets::load_from(&path) {
            Ok(secrets) => SecretStore {
                secrets,
                path: Some(path),
                errors: Vec::new(),
            },
            Err(error) => SecretStore {
                secrets: Secrets::new(),
                path: Some(path.clone()),
                errors: vec![format!("{} 读不出来：{error}", path.display())],
            },
        }
    }

    /// The names of the secrets that are in the store.
    pub fn names(&self) -> Vec<&str> {
        self.secrets.names()
    }

    /// Whether there is a secret with this name.
    ///
    /// The value itself is asked for with [`SecretStore::get`]: this one says
    /// only whether there is one, which is what a page that shows dots needs.
    #[allow(dead_code)]
    pub fn has(&self, name: &str) -> bool {
        self.secrets.has(name)
    }

    /// The value of a secret.
    ///
    /// Only the code that is **giving** the value somewhere asks for it: the
    /// terminal that is started, and the check that says the value is not in
    /// the clear. Everything else asks for the name.
    #[allow(dead_code)]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.secrets.get(name)
    }

    /// Puts a secret into the store and writes it down.
    ///
    /// The file is written first: a secret that is in the memory of the
    /// editor but not on the disk is gone when the editor closes, and the
    /// person believes it is kept.
    pub fn put(&mut self, name: &str, value: &str) -> Result<(), String> {
        let mut secrets = self.secrets.clone();
        secrets
            .put(name, value)
            .map_err(|error: SecretError| error.to_string())?;
        self.write(&secrets)?;
        self.secrets = secrets;
        Ok(())
    }

    /// Takes a secret out of the store and writes that down.
    pub fn remove(&mut self, name: &str) -> Result<bool, String> {
        let mut secrets = self.secrets.clone();
        let taken = secrets.remove(name);
        self.write(&secrets)?;
        self.secrets = secrets;
        Ok(taken.is_some())
    }

    /// Hides the values of the secrets in a text.
    ///
    /// Every value that is in the store is replaced by the name of the secret
    /// it belongs to. This is what goes on the way out to a model.
    pub fn mask(&self, text: &str) -> String {
        self.secrets.mask(text)
    }

    /// The environment variables of the secrets, for a process.
    pub fn environment(&self) -> Vec<(String, String)> {
        self.secrets.environment().unwrap_or_default()
    }

    /// What could not be read or written, one line per mistake.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// Writes the store down.
    fn write(&mut self, secrets: &Secrets) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return Err("这台机器上没有地方放机密".to_owned());
        };
        match secrets.save_to(&path) {
            Ok(()) => {
                self.errors.clear();
                Ok(())
            }
            Err(error) => {
                let said = format!("{} 写不下去：{error}", path.display());
                self.errors.push(said.clone());
                Err(said)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn a_directory(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "codeweaver-secret-store-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn a_secret_is_put_in_and_written_down() {
        let directory = a_directory("put");
        let settings = directory.join("settings.json");

        let mut store = SecretStore::read(Some(&settings));
        store.put("github.token", "ghp_abcdefghijklmnop").unwrap();

        assert_eq!(store.get("github.token"), Some("ghp_abcdefghijklmnop"));
        assert!(store.has("github.token"));

        // The file is next to the settings of the person.
        let path = directory.join(codeweaver_workspace::secrets::THE_FILE);
        assert!(path.exists(), "the store is written down");
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("ghp_abcdefghijklmnop"),
            "the value is in the clear"
        );

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_store_is_read_back_at_the_next_start() {
        let directory = a_directory("again");
        let settings = directory.join("settings.json");

        let mut store = SecretStore::read(Some(&settings));
        store.put("openai.key", "sk-1234567890").unwrap();

        let again = SecretStore::read(Some(&settings));
        assert_eq!(again.get("openai.key"), Some("sk-1234567890"));

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_secret_is_taken_out_and_the_taking_is_written_down() {
        let directory = a_directory("remove");
        let settings = directory.join("settings.json");

        let mut store = SecretStore::read(Some(&settings));
        store.put("github.token", "ghp_abcdefghijklmnop").unwrap();

        let taken = store.remove("github.token").unwrap();
        assert!(taken);
        assert!(!store.has("github.token"));

        let again = SecretStore::read(Some(&settings));
        assert!(!again.has("github.token"), "the taking was written down");

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_value_is_hidden_on_the_way_out() {
        let directory = a_directory("mask");
        let settings = directory.join("settings.json");

        let mut store = SecretStore::read(Some(&settings));
        store.put("github.token", "ghp_abcdefghijklmnop").unwrap();

        let masked = store.mask("the token is ghp_abcdefghijklmnop");

        assert!(!masked.contains("ghp_abcdefghijklmnop"), "got {masked}");
        assert!(masked.contains("{github.token}"), "got {masked}");

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_secrets_become_environment_variables() {
        let directory = a_directory("env");
        let settings = directory.join("settings.json");

        let mut store = SecretStore::read(Some(&settings));
        store.put("github.token", "ghp_abcdefghijklmnop").unwrap();

        let variables = store.environment();

        assert!(
            variables.contains(&("GITHUB_TOKEN".to_owned(), "ghp_abcdefghijklmnop".to_owned()))
        );

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_said_out_loud_and_the_editor_carries_on() {
        let directory = a_directory("broken");
        let settings = directory.join("settings.json");
        fs::write(
            directory.join(codeweaver_workspace::secrets::THE_FILE),
            b"this is not a file of secrets\n",
        )
        .unwrap();

        let store = SecretStore::read(Some(&settings));

        assert!(store.errors().len() == 1, "got {:?}", store.errors());
        assert!(
            store.errors()[0].contains("读不出来"),
            "got {:?}",
            store.errors()
        );
        assert!(store.get("github.token").is_none());

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_machine_with_nowhere_to_keep_them_says_so() {
        let mut store = SecretStore::read(None);

        let said = store
            .put("github.token", "ghp_abcdefghijklmnop")
            .unwrap_err();

        assert!(said.contains("没有地方放机密"), "got {said}");
    }
}
