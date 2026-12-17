// The extensions behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

pub(crate) type BackgroundWake = Option<Arc<dyn Fn() + Send + Sync>>;

pub(crate) fn send_and_wake<T>(
    sender: &std::sync::mpsc::Sender<T>,
    value: T,
    wake: &BackgroundWake,
) {
    let _ = sender.send(value);
    if let Some(wake) = wake {
        wake();
    }
}

impl NativeApplication {
    /// Sets the host of the extensions to use.
    ///
    /// Without this, the host is taken from the environment. Setting it
    /// explicitly lets a caller point the editor at a different host without
    /// touching the process environment.
    pub fn set_extension_host(&mut self, program: extension_host::HostProgram) {
        self.extensions_state.extension_host_program = Some(program);
    }

    /// Starts the host of the extensions.
    ///
    /// **One host per extension.** The host is started when the window runs,
    /// because only then are the extensions known: each host is told which
    /// one extension it serves. A host that cannot be started is **said out
    /// loud** — a command of an extension that has nobody to run it must not
    /// be a command that does nothing.
    pub(crate) fn start_extension_host(&mut self) {
        let Some(program) = self.extensions_state.extension_host_program.clone() else {
            return;
        };
        let specs = extension_host::specs_of(&self.extensions_state.extensions);
        if specs.is_empty() {
            return;
        }
        let mut started = 0;
        let mut wasm_started = 0;
        let limits = self.the_wasm_limits();
        for spec in specs {
            // The extension says which kind of host it wants: a program in a
            // process of its own, or a module that runs inside the editor.
            let is_wasm = self.extensions_state.extensions.iter().any(|installed| {
                installed.manifest.id() == spec.id
                    && installed.manifest.runtime == extensions::Runtime::Wasm
            });
            match extension_host::Host::start_with_limits(
                &program.program,
                &program.args,
                &spec,
                env!("CARGO_PKG_VERSION"),
                is_wasm,
                limits,
            ) {
                Ok(mut session) => {
                    if let Some(wake) = self.background_wake() {
                        session.set_wake(wake);
                    }
                    if is_wasm {
                        wasm_started += 1;
                    }
                    self.extensions_state
                        .extension_hosts
                        .insert(spec.id.clone(), session);
                    started += 1;
                }
                Err(error) => {
                    let said = format!("扩展 {} 的宿主起不来：{error}", spec.id);
                    self.extensions_state.extension_host_problem = Some(said.clone());
                    self.status = Some(said.clone());
                    self.note(&said);
                }
            }
        }
        if started > 0 {
            let mut said = format!(
                "扩展宿主起来了：{}（{started} 个扩展，各一个宿主）",
                program.program
            );
            if wasm_started > 0 {
                said.push_str(&format!("，其中 {wasm_started} 个是编辑器里的 Wasm 模块"));
            }
            self.note(&said);
        }
    }

    /// The limits of the Wasm modules, as the settings of the person say.
    ///
    /// The settings may only make the limits **stricter**: the ceiling of the
    /// editor is the ceiling, and a number in the settings does not make the
    /// editor more generous than it was built to be. A number that is not a
    /// number is not a number at all: the default stands where it stands.
    pub(crate) fn the_wasm_limits(&self) -> extension_host::WasmLimits {
        let defaults = extension_host::WasmLimits::default();
        let cpu = self
            .settings_state
            .user_settings
            .number(settings::WASM_CPU_BUDGET);
        let memory = self
            .settings_state
            .user_settings
            .number(settings::WASM_MEMORY_MB);
        extension_host::WasmLimits {
            cpu_budget: match cpu {
                Some(value) if value >= 1.0 => (value as u64).min(defaults.cpu_budget),
                _ => defaults.cpu_budget,
            },
            memory_bytes: match memory {
                Some(value) if value >= 1.0 => {
                    ((value as u64)
                        .saturating_mul(1024 * 1024)
                        .min(defaults.memory_bytes as u64)) as usize
                }
                _ => defaults.memory_bytes,
            },
        }
    }

    /// Reads the extensions that are installed, and which of them are on.
    ///
    /// Two folders are looked at: the one of the user and the one of the
    /// project. The list is kept, because the side bar shows it and the
    /// switches change it; reading it again on every frame would be a walk of
    /// the disk sixty times a second.
    pub(crate) fn load_extensions(&mut self) {
        let mut folders = Vec::new();
        if let Some(user) = self.the_extension_folder() {
            folders.push(user);
        }
        if let Some(root) = self.the_root_of_the_project() {
            folders.push(extensions::project_folder(&root));
        }
        self.load_extensions_from(folders);
    }

    /// The folder the extensions of the user live in.
    ///
    /// It is the folder of the user, unless a caller names another one: the
    /// checks of this crate write in a folder of their own, and they must not
    /// touch the extensions of the person who runs them.
    pub(crate) fn the_extension_folder(&self) -> Option<PathBuf> {
        self.extensions_state
            .extension_folder
            .clone()
            .or_else(extensions::user_folder)
    }

    /// Reads the extensions of the folders that are given.
    ///
    /// The switches are read first: an extension is on unless the file says
    /// it is off.
    pub(crate) fn load_extensions_from(&mut self, folders: Vec<PathBuf>) {
        let path = self
            .extensions_state
            .extension_store_path
            .clone()
            .or_else(extensions::user_path);
        let mut errors = Vec::new();
        if let Some(path) = path {
            let loaded = extensions::read_store(&path);
            self.extensions_state.extension_store = loaded.store;
            errors.extend(loaded.errors);
            self.extensions_state.extension_store_path = Some(path);
        }
        let discovery =
            extensions::discover(&folders, &self.extensions_state.extension_store.disabled);
        self.extensions_state.extensions = discovery.extensions;
        errors.extend(discovery.errors);
        self.extensions_state.extension_errors = errors;
        self.refresh_extension_contributions();
        self.refresh_extension_commands();
    }

    /// Reads what the extensions add to the editor.
    ///
    /// The themes, the languages, the snippets and the grammars are read
    /// again every time the extensions are: an extension that is taken away
    /// takes what it added with it.
    ///
    /// What could not be read is **said out loud**: a theme that cannot be
    /// used is a theme the person asked for and did not get.
    pub(crate) fn refresh_extension_contributions(&mut self) {
        self.extensions_state.extension_contrib =
            extension_contrib::Contributions::of(&self.extensions_state.extensions);
        // The languages the extensions bring are put into the registry of
        // the languages: that is where a file is recognized by its
        // extension.
        self.register_the_languages_of_the_extensions();
        self.extensions_state.theme_registry = theme::builtin::registry().extended(
            self.extensions_state
                .extension_contrib
                .themes
                .iter()
                .map(|theme| theme.theme.clone())
                .collect(),
        );
        // The theme in force is looked up again: the theme that is in force
        // may be one of the extension's, and the extension may be gone.
        let id = self.settings_state.settings_in_force.color_theme.clone();
        self.theme = self
            .extensions_state
            .theme_registry
            .by_id_or_first(id.as_deref().unwrap_or(""))
            .clone();
        for refusal in self.extensions_state.extension_contrib.refusals.clone() {
            self.note(&refusal);
        }
        self.refresh_the_languages_of_the_panes();
    }

    /// The language of a file.
    ///
    /// The editor knows most languages by itself. A file of a language the
    /// editor does not know may still be in a language: an **extension** can
    /// say which files are in which language, and then the editor takes it.
    ///
    /// What the editor knows comes first: an extension adds files, it does
    /// not take the files of the editor away.
    pub(crate) fn the_language_of(&self, path: &Path) -> Option<LanguageId> {
        mobius_syntax::language_of_path(path)
            .or_else(|| self.extensions_state.extension_contrib.language_of(path))
    }

    /// The queries the extensions add to a language.
    ///
    /// The language is a **handle**: it may be a language an extension
    /// brought, and the queries are named after the language as it is known.
    pub(crate) fn the_queries_of(&self, language: Option<&LanguageId>) -> Vec<String> {
        match language {
            Some(language) => self
                .extensions_state
                .extension_contrib
                .queries_of(language.name()),
            None => Vec::new(),
        }
    }

    /// Gives the highlighter of every pane the language of its file and the
    /// queries of the extensions.
    ///
    /// An extension that says which files are in which language, or that adds
    /// queries to a language, changes what the files that are open look like.
    pub(crate) fn refresh_the_languages_of_the_panes(&mut self) {
        self.give_the_languages_to_the_panes();
    }

    /// Puts the commands of the extensions into the command table.
    ///
    /// The panel of the commands reads that table, so a command of an
    /// extension is in the panel as soon as it is in the table. The commands
    /// that were there before are taken out first: an extension that was
    /// switched off must not keep its commands.
    ///
    /// A command whose id is already taken is **refused out loud**: two
    /// commands with one name are two commands, and only one of them can be
    /// the one the code asks for.
    pub(crate) fn refresh_extension_commands(&mut self) {
        for command in self.extensions_state.extension_commands.drain(..) {
            self.commands.unregister(&command.id);
        }
        let mut accepted = Vec::new();
        let mut refusals = Vec::new();
        for command in extension_host::commands_of(&self.extensions_state.extensions) {
            let entry = commands::Command::new(&command.id, &command.title, &command.extension);
            match self.commands.register(entry) {
                Ok(()) => accepted.push(command),
                Err(said) => refusals.push(said),
            }
        }
        self.extensions_state.extension_commands = accepted;
        // The keys the extensions bind are put on their commands: a key that
        // an extension writes down is a key that runs that command.
        //
        // The keys of the person are put on afterwards: a key that is written
        // down by hand is the key that counts, also on a command of an
        // extension.
        self.put_the_keys_of_the_extensions();
        if let Some(refusal) = refusals.first() {
            self.status = Some(format!("扩展的命令没有进命令表：{refusal}"));
            self.note(refusal);
        }
        self.refresh_extension_views();
    }

    /// Puts the keys the extensions bind on the commands they name.
    ///
    /// Two rules, and both are the way VS Code has it:
    ///
    /// * **A key of an extension does not take a key that is already there.**
    ///   The command of the editor keeps the key it was born with.
    /// * **The key of the person is the one that counts.** The keys that are
    ///   written down by hand are put on after the keys of the extensions, so
    ///   that they win.
    ///
    /// A key that cannot be put on is **named**: the command it names is not
    /// there, or the key itself cannot be read.
    pub(crate) fn put_the_keys_of_the_extensions(&mut self) {
        let bindings: Vec<keybindings::Binding> =
            extension_host::keybindings_of(&self.extensions_state.extensions)
                .into_iter()
                .map(|binding| keybindings::Binding {
                    key: binding.key,
                    command: binding.command,
                    when: binding.when,
                })
                .collect();
        let mut refusals = Vec::new();
        for binding in &bindings {
            // A command that already has a key keeps it: the key of the
            // editor is not taken away by an extension.
            if let Some(command) = self.commands.get(&binding.command)
                && command.keybinding.is_some()
            {
                continue;
            }
            let one = [binding.clone()];
            refusals.extend(keybindings::apply(&mut self.commands, &one));
        }
        // The keys of the person are put on last: they are the ones that are
        // in force.
        refusals.extend(keybindings::apply(
            &mut self.commands,
            &self.settings_state.user_keybindings,
        ));
        for refusal in refusals {
            self.note(&refusal);
        }
    }

    /// Puts the views of the extensions into the side bar.
    ///
    /// A view is a section of the side bar that belongs to an extension: the
    /// extension puts its own rows in it. The list is worked out again every
    /// time, so **an extension that was taken away takes its view with it** —
    /// and the rows of a view that is gone are of no use any more.
    ///
    /// A view that was refused is **said out loud**: a view that is not there
    /// is a view the person cannot get to.
    pub(crate) fn refresh_extension_views(&mut self) {
        let views = extension_host::views_of(&self.extensions_state.extensions);
        self.extensions_state
            .extension_view_items
            .retain(|id, _| views.views.iter().any(|view| &view.id == id));
        self.extensions_state.extension_views = views.views;
        if let Some(refusal) = views.refusals.first() {
            self.status = Some(format!("扩展的视图没有装上：{refusal}"));
            self.note(refusal);
        }
        self.refresh_extension_menu_buttons();
    }

    /// Puts the buttons of the extensions into the title bars of their views.
    ///
    /// A button is a way into a command of the extension. A button that was
    /// refused is **said out loud**: a button that is not there is a command
    /// the person cannot get to.
    pub(crate) fn refresh_extension_menu_buttons(&mut self) {
        let buttons = extension_host::menu_buttons_of(&self.extensions_state.extensions);
        self.extensions_state.extension_menu_buttons = buttons.buttons;
        if let Some(refusal) = buttons.refusals.first() {
            self.status = Some(format!("扩展的菜单项没有装上：{refusal}"));
            self.note(refusal);
        }
    }

    /// The views the extensions added, as sections of the side bar.
    pub(crate) fn the_view_sections(&self) -> Vec<Section> {
        self.extensions_state
            .extension_views
            .iter()
            .map(|view| Section::View {
                id: view.id.clone(),
                name: view.name.clone(),
                // The icon the extension brings: it is drawn on the activity
                // bar, so that the person can tell whose view they are on.
                icon: view.icon.clone(),
                // The picture the extension brings is drawn in the place of
                // the glyph, when it brought one.
                picture: self
                    .extensions_state
                    .extension_picture_ids
                    .get(&view.id)
                    .map(|(id, _)| *id),
            })
            .collect()
    }

    /// Puts the pictures of the extensions on the GPU.
    ///
    /// A picture that an extension brought is drawn on the activity bar, and
    /// a picture has to be on the GPU before it can be drawn. The picture is
    /// read **once**: it is uploaded again only when the colour of the bar
    /// has changed, because a mask takes the colour of the bar it is drawn
    /// on.
    ///
    /// A picture that cannot be read is **said out loud**: the icon of the
    /// extensions is drawn in its place.
    pub(crate) fn upload_the_pictures_of_the_extensions(&mut self) {
        // The size of the picture on the GPU. It is bigger than the icon on
        // the screen, so that the screen may have a scale factor of its own.
        const SIZE: u32 = 64;
        let wanted: Vec<(String, PathBuf)> = self
            .extensions_state
            .extension_views
            .iter()
            .filter_map(|view| {
                let picture = view.picture.clone()?;
                Some((view.id.clone(), picture))
            })
            .collect();
        // A view that is gone takes its picture with it.
        let gone: Vec<String> = self
            .extensions_state
            .extension_picture_ids
            .keys()
            .filter(|id| !wanted.iter().any(|(one, _)| one == *id))
            .cloned()
            .collect();
        for id in gone {
            self.extensions_state.extension_picture_ids.remove(&id);
            self.extensions_state.extension_pictures.remove(&id);
        }
        let color = self.theme.palette.window.activity_bar_foreground;
        let wanted_color = (
            (color.r * 255.0).round() as u8,
            (color.g * 255.0).round() as u8,
            (color.b * 255.0).round() as u8,
        );
        for (id, path) in wanted {
            if !self.extensions_state.extension_pictures.contains_key(&id) {
                match extension_icons::read_a_picture(&path, SIZE) {
                    Ok(picture) => {
                        self.extensions_state
                            .extension_pictures
                            .insert(id.clone(), picture);
                    }
                    Err(reason) => {
                        self.note(&format!("扩展的图标读不出来：{reason}"));
                        continue;
                    }
                }
            }
            let Some(picture) = self.extensions_state.extension_pictures.get(&id).cloned() else {
                continue;
            };
            let already = self
                .extensions_state
                .extension_picture_ids
                .get(&id)
                .map(|(_, color)| *color);
            if already == Some(wanted_color) {
                continue;
            }
            let Some(renderer) = self.renderer.as_mut() else {
                return;
            };
            let rgba = picture.in_the_colour_of(wanted_color.0, wanted_color.1, wanted_color.2);
            match renderer.insert_image(picture.width, picture.height, &rgba) {
                Ok(image) => {
                    self.extensions_state
                        .extension_picture_ids
                        .insert(id, (image, wanted_color));
                }
                Err(error) => {
                    self.note(&format!("扩展的图标上不了屏幕：{error:?}"));
                }
            }
        }
    }

    /// Switches an extension on or off, and remembers it.
    ///
    /// The switch is written at once: a switch that is only in the memory is
    /// a switch the next start forgets, and the person has no way to know.
    pub(crate) fn toggle_extension(&mut self, id: &str) {
        let Some(installed) = self
            .extensions_state
            .extensions
            .iter_mut()
            .find(|installed| installed.manifest.id() == id)
        else {
            self.status = Some(format!("没有叫 {id} 的扩展"));
            return;
        };
        if installed.enabled {
            self.extensions_state.extension_store.disable(id);
        } else {
            self.extensions_state.extension_store.enable(id);
        }
        installed.enabled = !installed.enabled;
        let now = if installed.enabled {
            "启用了"
        } else {
            "停用了"
        };
        let name = installed.manifest.display_name.clone();
        if let Some(path) = self.extensions_state.extension_store_path.clone()
            && let Err(said) =
                extensions::write_store(&path, &self.extensions_state.extension_store)
        {
            self.status = Some(format!("{now} {name}，但没有记住：{said}"));
            return;
        }
        // An extension that is switched off takes its commands with it: the
        // command table is what the panel shows. It takes its languages with
        // it too: a language of an extension that is off is not a language
        // of the editor.
        self.refresh_extension_contributions();
        self.refresh_extension_commands();
        // The host is started again: the protocol has no "deactivate", so the
        // only way to stop an extension is to start the host without it. A
        // host that keeps running the extension that was switched off is a
        // host that says one thing and does another.
        self.restart_the_extension_host();
        self.status = Some(format!("{now} {name}{}", self.extension_host_note()));
    }

    /// The folder a person puts an extension in, for an empty list to name.
    pub(crate) fn extension_folder_hint(&self) -> String {
        if let Some(root) = self.the_root_of_the_project() {
            return extensions::project_folder(&root).display().to_string();
        }
        match self.the_extension_folder() {
            Some(folder) => folder.display().to_string(),
            None => "把扩展放进 ~/.config/CodeWeaver/extensions".to_owned(),
        }
    }

    /// Asks for the folder of the extension to install.
    ///
    /// The path is a text, so the box is the one that asks for a name. The
    /// panels that take every key give up their place: a box nobody can see
    /// is a box nobody can use.
    ///
    /// What is named may be a **folder** or a **zip package**: an extension
    /// that is published is a package, and the person who has one should not
    /// have to take it apart by hand.
    pub(crate) fn open_the_install_extension_box(&mut self) {
        self.take_over_the_keyboard();
        self.extensions_state.extension_box =
            Some(RenameBox::message("扩展的路径（文件夹或 zip 包）"));
        self.status = Some(
            "写扩展的文件夹路径、zip 包的路径，或者市场里的扩展 id，回车确认，Esc 取消".to_owned(),
        );
    }

    /// Installs the extension in the folder that was named.
    ///
    /// The path may name a **folder** or a **zip package**: what is given
    /// decides what it is.
    ///
    /// Returns whether it was installed: one that is not installed is **said
    /// out loud**, and the box stays open so that the path can be written
    /// again.
    pub(crate) fn install_the_extension(&mut self, path: &str) -> bool {
        let source = PathBuf::from(path);
        // A name that is not a path is the id of an extension in one of the
        // markets: the person names the extension, not the file it is in.
        if !source.exists() {
            return self.install_the_extension_from_a_market(path);
        }
        let Some(folder) = self.the_extension_folder() else {
            self.status = Some("找不到你的扩展目录，装不了扩展".to_owned());
            return false;
        };
        let from_a_package = source.is_file();
        match extension_host::install_into(&source, &folder, &self.extensions_state.extensions) {
            Ok(installed) => {
                let id = installed.manifest.id();
                let place = installed.folder.display().to_string();
                // The host is told which extensions there are when it starts,
                // so the new one is only known to it after a restart.
                self.reload_the_extensions();
                let from = if from_a_package {
                    format!("（从 zip 包 {} 解出来的）", source.display())
                } else {
                    String::new()
                };
                self.status = Some(format!(
                    "扩展 {id} 装好了{from}：{place}{}",
                    self.extension_host_note()
                ));
                true
            }
            Err(said) => {
                self.status = Some(said);
                false
            }
        }
    }

    /// Installs the extension of that id out of one of the markets.
    ///
    /// The markets are named in the settings of the person, under
    /// `extensions.marketplaces`: each one of them is a file on the disk or
    /// an address on the network. The first market that has the extension is
    /// the one it is installed from, and the market it came from is written
    /// down with the extension.
    ///
    /// The work happens on a thread of its own: a market may be behind a
    /// network, and a window that waits for a download is a window that does
    /// not answer.
    pub(crate) fn install_the_extension_from_a_market(&mut self, id: &str) -> bool {
        let markets = self
            .settings_state
            .user_settings
            .texts(EXTENSION_MARKETPLACES);
        if markets.is_empty() {
            self.status = Some(format!(
                "没有配市场：在设置的 {EXTENSION_MARKETPLACES} 里写一个市场地址"
            ));
            return false;
        }
        let Some(folder) = self.the_extension_folder() else {
            self.status = Some("找不到你的扩展目录，装不了扩展".to_owned());
            return false;
        };
        let Some(store_path) = self
            .extensions_state
            .extension_store_path
            .clone()
            .or_else(extensions::user_path)
        else {
            self.status = Some("找不到扩展的开关文件，装不了扩展".to_owned());
            return false;
        };
        let known = self.extensions_state.extensions.clone();
        let id = id.to_owned();
        let shown = id.clone();
        let (sender, result) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        std::thread::spawn(move || {
            let mut said = format!("市场里没有扩展 {id}");
            for market in &markets {
                match extensions::install_from_registry(market, &id, &folder, &known, &store_path) {
                    Ok(installed) => {
                        send_and_wake(
                            &sender,
                            Ok((market.clone(), installed.folder.display().to_string())),
                            &wake,
                        );
                        return;
                    }
                    Err(reason) => said = reason,
                }
            }
            send_and_wake(&sender, Err(said), &wake);
        });
        self.extensions_state.installing_extension = Some(InstallingExtension {
            id: shown.clone(),
            kind: InstallKind::Install,
            result,
        });
        self.status = Some(format!("正在从市场装扩展 {shown}…"));
        true
    }

    /// Picks up the answer of the thread that is installing an extension.
    ///
    /// Returns whether the window has to be drawn again.
    pub(crate) fn pump_extension_install(&mut self) -> bool {
        let Some(installing) = self.extensions_state.installing_extension.as_ref() else {
            return false;
        };
        match installing.result.try_recv() {
            Ok(result) => {
                let installing = self
                    .extensions_state
                    .installing_extension
                    .take()
                    .expect("the install was checked");
                match result {
                    Ok((market, place)) => {
                        self.reload_the_extensions();
                        if let Some(box_) = self.extensions_state.market_box.as_mut() {
                            box_.mark_installed(&installing.id);
                        }
                        self.status = Some(match installing.kind {
                            InstallKind::Upgrade => format!(
                                "扩展 {} 从市场 {market} 升好了：{place}{}",
                                installing.id,
                                self.extension_host_note()
                            ),
                            InstallKind::Downgrade => format!(
                                "扩展 {} 从市场 {market} 降好了：{place}{}",
                                installing.id,
                                self.extension_host_note()
                            ),
                            InstallKind::Install => format!(
                                "扩展 {} 从市场 {market} 装好了：{place}{}",
                                installing.id,
                                self.extension_host_note()
                            ),
                        });
                    }
                    Err(reason) => {
                        if let Some(box_) = self.extensions_state.market_box.as_mut() {
                            match installing.kind {
                                InstallKind::Upgrade => {
                                    box_.mark_not_upgrading(&installing.id);
                                }
                                InstallKind::Downgrade => {
                                    box_.mark_not_downgrading(&installing.id);
                                }
                                InstallKind::Install => {
                                    box_.mark_not_installing(&installing.id);
                                }
                            }
                        }
                        self.status = Some(reason);
                    }
                }
                true
            }
            Err(TryRecvError::Empty) => false,
            // The thread is gone without an answer: it cannot have installed
            // anything.
            Err(TryRecvError::Disconnected) => {
                let id = installing.id.clone();
                let kind = installing.kind;
                self.extensions_state.installing_extension = None;
                if let Some(box_) = self.extensions_state.market_box.as_mut() {
                    match kind {
                        InstallKind::Upgrade => {
                            box_.mark_not_upgrading(&id);
                        }
                        InstallKind::Downgrade => {
                            box_.mark_not_downgrading(&id);
                        }
                        InstallKind::Install => {
                            box_.mark_not_installing(&id);
                        }
                    }
                }
                self.status = Some(match kind {
                    InstallKind::Upgrade => "升扩展的线程没了，没有升成".to_owned(),
                    InstallKind::Downgrade => "降扩展的线程没了，没有降成".to_owned(),
                    InstallKind::Install => "装扩展的线程没了，没有装成".to_owned(),
                });
                true
            }
        }
    }

    /// Installs one extension out of one market.
    ///
    /// The market is the one the extension was picked in, and not the first
    /// one that happens to have it: a person who picks an extension in a
    /// market means that market.
    ///
    /// The work happens on a thread of its own: a market may be behind a
    /// network, and a window that waits for a download is a window that does
    /// not answer.
    pub(crate) fn install_the_extension_of_a_market(&mut self, market: &str, id: &str) -> bool {
        // One install at a time: the answer of the first one would be lost if
        // the second one took its place.
        if let Some(going) = self.extensions_state.installing_extension.as_ref() {
            self.status = Some(format!("扩展 {} 正在装，等它装完", going.id));
            return false;
        }
        let Some(folder) = self.the_extension_folder() else {
            self.status = Some("找不到你的扩展目录，装不了扩展".to_owned());
            return false;
        };
        let Some(store_path) = self
            .extensions_state
            .extension_store_path
            .clone()
            .or_else(extensions::user_path)
        else {
            self.status = Some("找不到扩展的开关文件，装不了扩展".to_owned());
            return false;
        };
        let known = self.extensions_state.extensions.clone();
        let market = market.to_owned();
        let id = id.to_owned();
        let shown = id.clone();
        let said_market = market.clone();
        let (sender, result) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        std::thread::spawn(move || {
            let said =
                match extensions::install_from_registry(&market, &id, &folder, &known, &store_path)
                {
                    Ok(installed) => {
                        send_and_wake(
                            &sender,
                            Ok((market.clone(), installed.folder.display().to_string())),
                            &wake,
                        );
                        return;
                    }
                    Err(reason) => reason,
                };
            send_and_wake(&sender, Err(said), &wake);
        });
        self.extensions_state.installing_extension = Some(InstallingExtension {
            id: shown.clone(),
            kind: InstallKind::Install,
            result,
        });
        self.status = Some(format!("正在从市场 {said_market} 装扩展 {shown}…"));
        true
    }

    /// Brings the extension of that id up to date, out of one market.
    ///
    /// The market is the one the extension was picked in, and not the first
    /// one that happens to have it: a person who picks an extension in a
    /// market means that market.
    ///
    /// The work happens on a thread of its own, like the installing: a
    /// market may be behind a network, and a window that waits for a
    /// download is a window that does not answer.
    pub(crate) fn upgrade_the_extension_of_a_market(&mut self, market: &str, id: &str) -> bool {
        // One at a time: the answer of the first one would be lost if the
        // second one took its place.
        if let Some(going) = self.extensions_state.installing_extension.as_ref() {
            self.status = Some(format!("扩展 {} 正在装，等它装完", going.id));
            return false;
        }
        let Some(folder) = self.the_extension_folder() else {
            self.status = Some("找不到你的扩展目录，升不了扩展".to_owned());
            return false;
        };
        let Some(store_path) = self
            .extensions_state
            .extension_store_path
            .clone()
            .or_else(extensions::user_path)
        else {
            self.status = Some("找不到扩展的开关文件，升不了扩展".to_owned());
            return false;
        };
        let Some(installed) = self
            .extensions_state
            .extensions
            .iter()
            .find(|one| one.manifest.id() == id)
            .cloned()
        else {
            self.status = Some(format!("没有装着的扩展 {id}，升不了"));
            return false;
        };
        let market = market.to_owned();
        let id = id.to_owned();
        let shown = id.clone();
        let said_market = market.clone();
        let (sender, result) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        std::thread::spawn(move || {
            let said = match extensions::upgrade_from_registry(
                &market,
                &id,
                &folder,
                &installed,
                &store_path,
            ) {
                Ok(installed) => {
                    send_and_wake(
                        &sender,
                        Ok((market.clone(), installed.folder.display().to_string())),
                        &wake,
                    );
                    return;
                }
                Err(reason) => reason,
            };
            send_and_wake(&sender, Err(said), &wake);
        });
        self.extensions_state.installing_extension = Some(InstallingExtension {
            id: shown.clone(),
            kind: InstallKind::Upgrade,
            result,
        });
        self.status = Some(format!("正在从市场 {said_market} 升扩展 {shown}…"));
        true
    }

    /// Takes the extension of that id back to an older version, out of one
    /// market.
    ///
    /// The market is the one the extension was picked in, and not the first
    /// one that happens to have it: a person who picks an extension in a
    /// market means that market.
    ///
    /// The work happens on a thread of its own, like the upgrading: a
    /// market may be behind a network, and a window that waits for a
    /// download is a window that does not answer.
    pub(crate) fn downgrade_the_extension_of_a_market(&mut self, market: &str, id: &str) -> bool {
        // One at a time: the answer of the first one would be lost if the
        // second one took its place.
        if let Some(going) = self.extensions_state.installing_extension.as_ref() {
            self.status = Some(format!("扩展 {} 正在装或降级，等它完事", going.id));
            return false;
        }
        let Some(folder) = self.the_extension_folder() else {
            self.status = Some("找不到你的扩展目录，降不了扩展".to_owned());
            return false;
        };
        let Some(store_path) = self
            .extensions_state
            .extension_store_path
            .clone()
            .or_else(extensions::user_path)
        else {
            self.status = Some("找不到扩展的开关文件，降不了扩展".to_owned());
            return false;
        };
        let Some(installed) = self
            .extensions_state
            .extensions
            .iter()
            .find(|one| one.manifest.id() == id)
            .cloned()
        else {
            self.status = Some(format!("没有装着的扩展 {id}，降不了"));
            return false;
        };
        // Which way it is going is said out loud: the person has to see the
        // version it comes from and the one it goes back to.
        let versions = self
            .extensions_state
            .market_box
            .as_ref()
            .and_then(|box_| box_.items().iter().find(|item| item.id == id))
            .map(|item| (item.installed_version.clone(), item.version.clone()));
        let market = market.to_owned();
        let id = id.to_owned();
        let shown = id.clone();
        let said_market = market.clone();
        let (sender, result) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        std::thread::spawn(move || {
            let said = match extensions::downgrade_from_registry(
                &market,
                &id,
                &folder,
                &installed,
                &store_path,
            ) {
                Ok(installed) => {
                    send_and_wake(
                        &sender,
                        Ok((market.clone(), installed.folder.display().to_string())),
                        &wake,
                    );
                    return;
                }
                Err(reason) => reason,
            };
            send_and_wake(&sender, Err(said), &wake);
        });
        self.extensions_state.installing_extension = Some(InstallingExtension {
            id: shown.clone(),
            kind: InstallKind::Downgrade,
            result,
        });
        self.status = Some(match versions {
            Some((Some(old), new)) => {
                format!("正在从市场 {said_market} 把扩展 {shown} 从 {old} 降回 {new}…")
            }
            _ => format!("正在从市场 {said_market} 降扩展 {shown}…"),
        });
        true
    }

    /// Reads the markets and shows what they have.
    ///
    /// The markets are named in the settings of the person, under
    /// `extensions.marketplaces`: each one of them is a file on the disk or
    /// an address on the network. Every one of them is read, and the
    /// extensions of all of them are in one list.
    ///
    /// The reading happens on a thread of its own: a market may be behind a
    /// network, and a window that waits for an index is a window that does
    /// not answer.
    pub(crate) fn open_the_market_box(&mut self) -> bool {
        let markets = self
            .settings_state
            .user_settings
            .texts(EXTENSION_MARKETPLACES);
        if markets.is_empty() {
            self.status = Some(format!(
                "没有配市场：在设置的 {EXTENSION_MARKETPLACES} 里写一个市场地址"
            ));
            return false;
        }
        // The panels that take every key give up their place: a box nobody
        // can see is a box nobody can use.
        self.take_over_the_keyboard();
        self.extensions_state.extension_box = None;
        self.extensions_state.extension_pick_box = None;
        let (sender, result) = std::sync::mpsc::channel();
        let wake = self.background_wake();
        std::thread::spawn(move || {
            let mut entries: Vec<(String, extensions::RegistryEntry)> = Vec::new();
            let mut said: Vec<String> = Vec::new();
            for market in &markets {
                match extensions::load_registry(market) {
                    Ok(index) => {
                        for entry in index.entries {
                            entries.push((market.clone(), entry));
                        }
                        said.extend(index.errors);
                    }
                    Err(reason) => said.push(reason),
                }
            }
            // A market that cannot be read at all is said out loud: a list
            // that is empty because nothing could be read is not a market
            // that has nothing in it.
            if entries.is_empty() && !said.is_empty() {
                send_and_wake(&sender, Err(said.join("；")), &wake);
                return;
            }
            send_and_wake(&sender, Ok((entries, said)), &wake);
        });
        self.extensions_state.loading_market = Some(LoadingMarket { result });
        self.status = Some("正在读市场…".to_owned());
        true
    }

    /// Picks up the answer of the thread that is reading the markets.
    ///
    /// Returns whether the window has to be drawn again.
    pub(crate) fn pump_extension_market(&mut self) -> bool {
        let Some(loading) = self.extensions_state.loading_market.as_ref() else {
            return false;
        };
        match loading.result.try_recv() {
            Ok(Ok((entries, said))) => {
                self.extensions_state.loading_market = None;
                let items: Vec<MarketItem> = entries
                    .iter()
                    .map(|(market, entry)| {
                        let mut item = MarketItem::new(
                            &entry.id,
                            entry.display_name.as_deref().unwrap_or(&entry.name),
                            &entry.version,
                            market,
                        );
                        item.description = entry.description.clone().unwrap_or_default();
                        // The categories of the market are what the list is
                        // sorted by when a person asks for one of them.
                        item.categories = entry.categories.clone();
                        // The version that is installed already, when there is
                        // one: it is what the version of the market is
                        // compared with.
                        let installed = self
                            .extensions_state
                            .extensions
                            .iter()
                            .find(|one| one.manifest.id() == entry.id);
                        item.installed_version = installed.map(|one| one.manifest.version.clone());
                        item.state = match &item.installed_version {
                            None => MarketState::NotInstalled,
                            Some(version) => {
                                // The market has a **newer** one: the
                                // extension may be brought up to date. The
                                // market has an **older** one: the extension
                                // may be taken back to it.
                                match (
                                    extensions::parse_version(&entry.version),
                                    extensions::parse_version(version),
                                ) {
                                    (Ok(new), Ok(old)) if new > old => MarketState::Upgradable,
                                    (Ok(new), Ok(old)) if new < old => MarketState::Downgradable,
                                    _ => MarketState::Installed,
                                }
                            }
                        };
                        item
                    })
                    .collect();
                let count = items.len();
                self.extensions_state.market_box = Some(MarketBox::new(items));
                let mut status = format!(
                    "市场里有 {count} 个扩展，挑一个装上，回车确认，Esc 取消（打几个字可以筛，Tab 换分类）"
                );
                if !said.is_empty() {
                    status = format!("{status}（有 {} 条没读出来）", said.len());
                }
                self.status = Some(status);
                true
            }
            Ok(Err(reason)) => {
                self.extensions_state.loading_market = None;
                self.status = Some(format!("市场读不出来：{reason}"));
                true
            }
            Err(TryRecvError::Empty) => false,
            // The thread is gone without an answer: it cannot have read
            // anything.
            Err(TryRecvError::Disconnected) => {
                self.extensions_state.loading_market = None;
                self.status = Some("读市场的线程没了，没有读到".to_owned());
                true
            }
        }
    }

    /// Asks which extension is taken away.
    ///
    /// The extensions that are installed are listed and one of them is picked.
    pub(crate) fn open_the_uninstall_extension_box(&mut self) {
        if self.extensions_state.extensions.is_empty() {
            self.status = Some("没有装扩展，没什么可卸的".to_owned());
            return;
        }
        let folder = self.the_extension_folder();
        let items =
            extension_host::removable_of(&self.extensions_state.extensions, folder.as_deref());
        self.take_over_the_keyboard();
        self.extensions_state.extension_pick_box = Some(ExtensionBox::new(items));
        self.status = Some("挑一个要卸的扩展，回车确认，Esc 取消".to_owned());
    }

    /// Takes an extension away.
    pub(crate) fn remove_the_extension(&mut self, id: &str) {
        let Some(index) = self
            .extensions_state
            .extensions
            .iter()
            .position(|one| one.manifest.id() == id)
        else {
            self.status = Some(format!("没有叫 {id} 的扩展"));
            return;
        };
        let installed = self.extensions_state.extensions[index].clone();
        let Some(folder) = self.the_extension_folder() else {
            self.status = Some("找不到你的扩展目录，卸不了扩展".to_owned());
            return;
        };
        match extension_host::remove_from(&installed, &folder) {
            Ok(()) => {
                let place = installed.folder.display().to_string();
                // The record of the market an extension came from belongs to
                // the extension: when it is taken away, the record goes with
                // it, or the market keeps a name that is not there any more.
                let mut note = String::new();
                if let Some(path) = self.extensions_state.extension_store_path.clone()
                    && let Err(said) = extensions::forget_source(&path, id)
                {
                    note = format!("；但它的来源没有清掉：{said}");
                }
                self.reload_the_extensions();
                self.status = Some(format!(
                    "扩展 {id} 卸掉了：{place}{}{note}",
                    self.extension_host_note()
                ));
            }
            Err(said) => self.status = Some(said),
        }
    }

    /// Reads the extensions again, hangs their commands on the command table,
    /// and starts the host again.
    ///
    /// The host is told which extensions there are when it is started, so a
    /// host that is not started again does not know about the extension that
    /// was just installed.
    pub(crate) fn reload_the_extensions(&mut self) {
        self.load_extensions();
        self.restart_the_extension_host();
    }

    /// Starts the host of the extensions again.
    ///
    /// The host that is running is shut down first: two hosts at once would
    /// both load the extensions, and only one of them would be the one the
    /// commands are sent to.
    ///
    /// The rows of the views are **thrown away**: they came from the host
    /// that is going away, and the new host has not put anything there yet.
    /// A view that shows rows of a host that is gone shows rows that are not
    /// true any more.
    pub(crate) fn restart_the_extension_host(&mut self) {
        self.stop_the_extension_host();
        self.extensions_state.extension_view_items.clear();
        self.extensions_state.extension_host_problem = None;
        self.start_extension_host();
    }

    /// Stops the hosts of the extensions, and the extensions with them.
    ///
    /// An extension that is loaded is asked to **deactivate** before its host
    /// is stopped: an extension may hold a process of its own, and only the
    /// host can let go of it.
    ///
    /// The extensions that could not stop are **said out loud**: an extension
    /// that was not stopped may still be holding something.
    pub(crate) fn stop_the_extension_host(&mut self) {
        let hosts = std::mem::take(&mut self.extensions_state.extension_hosts);
        for (_, session) in hosts {
            for outcome in session.shutdown() {
                if let Some(error) = outcome.error {
                    self.note(&format!("扩展 {} 没有停下来：{error}", outcome.id));
                }
            }
        }
    }

    /// What to say about the host of the extensions.
    ///
    /// A host that could not be started is said out loud: a command of an
    /// extension that has nobody to run it must not be a command that does
    /// nothing.
    pub(crate) fn extension_host_note(&self) -> String {
        if let Some(problem) = self.extensions_state.extension_host_problem.as_ref() {
            return format!("；{problem}");
        }
        if !self.extensions_state.extension_hosts.is_empty() {
            return "；宿主重启了".to_owned();
        }
        "；没有宿主，扩展的命令跑不了".to_owned()
    }

    /// Gives a key to the boxes that change the extensions.
    ///
    /// While one of them is open it takes every key: a path that is typed
    /// into the document is not a path, and an extension that is picked out of
    /// the document is not an extension.
    pub(crate) fn handle_extension_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        if self.extensions_state.extension_box.is_some() {
            return self.handle_install_extension_box_key(key, text);
        }
        if self.extensions_state.extension_pick_box.is_some() {
            return self.handle_uninstall_extension_box_key(key);
        }
        if self.extensions_state.market_box.is_some() {
            return self.handle_market_box_key(key);
        }
        false
    }

    /// Gives a key to the box that asks for the folder of an extension.
    pub(crate) fn handle_install_extension_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
    ) -> bool {
        let Some(mut box_) = self.extensions_state.extension_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("算了，没有装扩展".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::Enter) => {
                let path = box_.text().trim().to_owned();
                if path.is_empty() {
                    self.status = Some("要写扩展的文件夹路径".to_owned());
                } else if self.install_the_extension(&path) {
                    keep = false;
                }
            }
            _ => {
                box_.handle_key(key, text, self.modifiers.control_key());
            }
        }
        if keep {
            self.extensions_state.extension_box = Some(box_);
        }
        true
    }

    /// Gives a key to the box that asks which extension is taken away.
    pub(crate) fn handle_uninstall_extension_box_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
    ) -> bool {
        let Some(mut box_) = self.extensions_state.extension_pick_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("算了，没有卸扩展".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::ArrowDown) => box_.select_next(),
            Key::Named(NamedKey::ArrowUp) => box_.select_previous(),
            Key::Named(NamedKey::Enter) => {
                let Some(item) = box_.selected_item().cloned() else {
                    self.status = Some("没有扩展可以卸".to_owned());
                    return true;
                };
                if !item.removable {
                    // An extension of the project is the person's own source:
                    // it is not deleted here, and the way to stop it is named.
                    self.status = Some(format!(
                        "扩展 {} 在 {}，那是工程里的扩展，删了会动了你的源码；把它关掉就行",
                        item.name,
                        item.folder.display()
                    ));
                    return true;
                }
                if box_.said_again() {
                    keep = false;
                    self.remove_the_extension(&item.id);
                } else {
                    // Taking something away is not like switching it off: the
                    // box says it again before it does anything.
                    box_.say_it_again();
                    self.status = Some(format!(
                        "要删掉 {}（{}），回车就是删了，Esc 算了",
                        item.name,
                        item.folder.display()
                    ));
                }
            }
            _ => {}
        }
        if keep {
            self.extensions_state.extension_pick_box = Some(box_);
        }
        true
    }

    /// Gives a key to the box that lists the extensions of the markets.
    ///
    /// The picked extension is the one that is installed: the install runs on
    /// a thread of its own, and the box says that the extension is on its way
    /// until the answer comes.
    pub(crate) fn handle_market_box_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut box_) = self.extensions_state.market_box.take() else {
            return false;
        };
        // Whether the box stays open.
        let mut keep = true;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.status = Some("算了，没有装扩展".to_owned());
                keep = false;
            }
            Key::Named(NamedKey::ArrowDown) => box_.select_next(),
            Key::Named(NamedKey::ArrowUp) => box_.select_previous(),
            Key::Named(NamedKey::Backspace) => box_.forget_the_last(),
            Key::Named(NamedKey::Tab) => {
                // The category the list is narrowed down to: a market may
                // have a hundred extensions in it, and a person who wants a
                // formatter does not want to read through all of them.
                box_.pick_the_next_category();
                self.status = Some(match box_.category() {
                    Some(category) => format!("只看分类 {category} 的扩展"),
                    None => "看所有分类的扩展".to_owned(),
                });
            }
            Key::Character(character) => {
                // What is written narrows the list down: a market may have a
                // hundred extensions in it.
                if let Some(character) = character.as_ref().chars().next() {
                    box_.look_for(character);
                }
            }
            Key::Named(NamedKey::Enter) => {
                let Some(item) = box_.selected_item().cloned() else {
                    self.status = Some("市场里没有扩展".to_owned());
                    return true;
                };
                match item.state {
                    MarketState::Installed => {
                        self.status = Some(format!("扩展 {} 已经装过了", item.name));
                    }
                    MarketState::Installing => {
                        self.status = Some(format!("扩展 {} 正在装", item.name));
                    }
                    MarketState::Upgrading => {
                        self.status = Some(format!("扩展 {} 正在升级", item.name));
                    }
                    MarketState::Downgrading => {
                        self.status = Some(format!("扩展 {} 正在降级", item.name));
                    }
                    MarketState::NotInstalled => {
                        box_.mark_installing(&item.id);
                        if !self.install_the_extension_of_a_market(&item.market, &item.id) {
                            box_.mark_not_installing(&item.id);
                        }
                    }
                    MarketState::Upgradable => {
                        // The extension is there, and the market has a newer
                        // one: the new one is brought in, and the old one is
                        // only taken away when it is there.
                        box_.mark_upgrading(&item.id);
                        if !self.upgrade_the_extension_of_a_market(&item.market, &item.id) {
                            box_.mark_not_upgrading(&item.id);
                        }
                    }
                    MarketState::Downgradable => {
                        // The extension is there, and the market has an older
                        // one: the older one is brought in, and the one that
                        // is there is only taken away when it is. The person
                        // picked this one with the Enter key, so it is not
                        // done by accident — and the versions are said out
                        // loud, so that it is said which way it goes.
                        box_.mark_downgrading(&item.id);
                        if !self.downgrade_the_extension_of_a_market(&item.market, &item.id) {
                            box_.mark_not_downgrading(&item.id);
                        }
                    }
                }
            }
            _ => {}
        }
        if keep {
            self.extensions_state.market_box = Some(box_);
        }
        true
    }

    /// Asks the host to load the extension that owns a view.
    ///
    /// A view is filled by the extension itself: until it is loaded, the view
    /// has nothing in it.
    pub(crate) fn load_the_extension_of_the_view(&mut self, view_id: &str) {
        let Some(view) = self
            .extensions_state
            .extension_views
            .iter()
            .find(|view| view.id == view_id)
            .cloned()
        else {
            return;
        };
        let Some(extension) =
            extension_host::loaded_of(&self.extensions_state.extensions, &view.extension_id)
        else {
            self.status = Some(format!("视图 {view_id} 没有程序，放不出东西来"));
            return;
        };
        let Some(session) = self
            .extensions_state
            .extension_hosts
            .get_mut(&view.extension_id)
        else {
            self.status = Some(format!("视图 {view_id} 没有宿主，放不出东西来"));
            return;
        };
        match session.load(&extension) {
            Ok(()) => self.status = Some(format!("视图 {view_id}：正在装 {}", view.extension)),
            Err(reason) => {
                self.status = Some(format!("视图 {view_id} 的扩展装不上：{reason}"));
                self.note(&format!("视图 {view_id} 的扩展装不上：{reason}"));
            }
        }
    }

    /// The rows of a view of an extension.
    ///
    /// The rows are the ones the extension last put in the view: they stay
    /// until the extension puts others there. A view that has nothing in it
    /// **says why** — a panel that is empty looks broken.
    pub(crate) fn rows_of_a_view(&self, id: &str, name: &str, panel: Rect) -> Vec<SideBarRow> {
        let items = self.extensions_state.extension_view_items.get(id);
        let Some(items) = items.filter(|items| !items.is_empty()) else {
            // The view says **whose** view it is: a view of an extension that
            // has not filled it yet is not a broken panel.
            let owner = self
                .extensions_state
                .extension_views
                .iter()
                .find(|one| one.id == id)
                .map(|one| one.extension.clone())
                .unwrap_or_default();
            return sidebar::list_rows(
                panel,
                vec![sidebar::Row::text(
                    "这个视图还没有内容",
                    format!("{owner} 的视图 {name}：扩展还没有往里放东西"),
                )],
            );
        };
        let rows = items
            .iter()
            .map(|item| sidebar::Row {
                title: item.title.clone(),
                detail: item.detail.clone(),
                depth: 0,
                directory: false,
                expanded: false,
                // A row with a command runs it; a row without one says so when
                // it is pressed.
                action: match &item.command {
                    Some(command) => SideBarAction::RunCommand(command.clone()),
                    None => SideBarAction::NoCommand,
                },
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            })
            .collect();
        sidebar::list_rows(panel, rows)
    }

    /// Runs a command that belongs to an extension.
    ///
    /// Returns whether the command was one of the extensions: a command that
    /// belongs to nobody else is not run here.
    ///
    /// Everything that can go wrong is **said out loud**: the extension has
    /// no program, the host is not there, the host says no. A command that
    /// is pressed and nothing happens is the one thing that must not be.
    pub(crate) fn run_an_extension_command(&mut self, id: &str) -> bool {
        self.run_an_extension_command_with(id, serde_json::Value::Null)
    }

    /// Runs a command of an extension, with the arguments it is run with.
    ///
    /// The arguments are handed to the extension as they are: they are the
    /// fields of the task when the command runs a task.
    pub(crate) fn run_an_extension_command_with(
        &mut self,
        id: &str,
        arguments: serde_json::Value,
    ) -> bool {
        let Some(command) = self
            .extensions_state
            .extension_commands
            .iter()
            .find(|command| command.id == id)
            .cloned()
        else {
            return false;
        };
        if !command.runnable {
            self.status = Some(format!(
                "扩展 {} 没有程序，命令 {} 跑不了",
                command.extension, command.id
            ));
            return true;
        }
        let Some(session) = self
            .extensions_state
            .extension_hosts
            .get_mut(&command.extension_id)
        else {
            let reason = self
                .extensions_state
                .extension_host_problem
                .clone()
                .unwrap_or_else(|| "没有指定扩展宿主".to_owned());
            self.status = Some(format!(
                "扩展宿主没有起来，命令 {} 跑不了：{reason}",
                command.id
            ));
            return true;
        };
        let Some(extension) =
            extension_host::loaded_of(&self.extensions_state.extensions, &command.extension_id)
        else {
            self.status = Some(format!(
                "扩展 {} 不见了，命令 {} 跑不了",
                command.extension, command.id
            ));
            return true;
        };
        match session.run_command(&command.id, &extension, arguments) {
            Ok(()) => {
                self.status = Some(format!(
                    "扩展 {} 正在跑 {}",
                    command.extension, command.title
                ));
            }
            Err(said) => {
                self.status = Some(said);
            }
        }
        true
    }

    /// Collects what the host of the extensions said.
    ///
    /// The host talks on a thread of its own, so the window has to wake up
    /// from time to time to hear what it said. A message for the person
    /// goes to the status bar, a line of the host's log goes to the log of
    /// the run.
    pub(crate) fn pump_extension_host(&mut self) -> bool {
        // Every host is asked what it said. There is **one host per
        // extension**, so the editor has to hear from all of them — and it
        // has to know which one each word came from: the permission of an
        // extension is what the editor holds it to.
        let names: Vec<String> = self
            .extensions_state
            .extension_hosts
            .keys()
            .cloned()
            .collect();
        let mut changed = false;
        for name in names {
            let events = match self.extensions_state.extension_hosts.get_mut(&name) {
                Some(session) => session.pump(),
                None => continue,
            };
            if events.is_empty() {
                continue;
            }
            changed = true;
            for event in events {
                match event {
                    extension_host::HostEvent::Message(text) => {
                        self.status = Some(text);
                    }
                    extension_host::HostEvent::Log(text) => {
                        self.note(&text);
                    }
                    extension_host::HostEvent::Answer {
                        subject,
                        result,
                        error,
                    } => {
                        let said = match (&subject, error) {
                            (extension_host::Subject::Handshake, Some(error)) => {
                                format!("扩展宿主握手失败：{error}")
                            }
                            (extension_host::Subject::Handshake, None) => {
                                "扩展宿主握手成功".to_owned()
                            }
                            (extension_host::Subject::Activate(id), Some(error)) => {
                                format!("扩展 {id} 没有加载起来：{error}")
                            }
                            (extension_host::Subject::Activate(id), None) => {
                                format!("扩展 {id} 加载好了")
                            }
                            (extension_host::Subject::Deactivate(id), Some(error)) => {
                                format!("扩展 {id} 没有停下来：{error}")
                            }
                            (extension_host::Subject::Deactivate(id), None) => {
                                format!("扩展 {id} 停下来了")
                            }
                            (extension_host::Subject::Command(command), Some(error)) => {
                                format!("扩展命令 {command} 跑失败了：{error}")
                            }
                            (extension_host::Subject::Command(command), None) => {
                                format!("扩展命令 {command} 跑完了")
                            }
                        };
                        self.note(&said);
                        if let Some(result) = result {
                            self.note(&format!("扩展宿主答：{result}"));
                        }
                        self.status = Some(said);
                    }
                    extension_host::HostEvent::Broken(text) => {
                        self.note(&format!("扩展宿主说了不是消息的话：{text}"));
                        self.status = Some(format!("扩展宿主说了不是消息的话：{text}"));
                    }
                    extension_host::HostEvent::Gone => {
                        self.status = Some("扩展宿主退出了".to_owned());
                        self.note("扩展宿主退出了");
                    }
                    extension_host::HostEvent::Asked { id, method, params } => {
                        self.answer_the_host(&name, id, &method, &params);
                    }
                }
            }
        }
        // The answers of the network are collected here too: they come on a
        // thread of their own, and the host that asked for one waits for it.
        if !self.answer_the_hosts_that_went_to_the_network().is_empty() {
            changed = true;
        }
        self.reap_the_extension_processes();
        changed
    }

    /// Takes back the processes that are over.
    ///
    /// A process an extension started belongs to the editor, and the editor
    /// does not leave the shell of a process that is gone behind: when the
    /// process ends, the editor says so and lets it go.
    pub(crate) fn reap_the_extension_processes(&mut self) {
        let mut ended: Vec<String> = Vec::new();
        let mut alive = Vec::with_capacity(self.extensions_state.extension_processes.len());
        for mut spawned in std::mem::take(&mut self.extensions_state.extension_processes) {
            if spawned.is_running() {
                alive.push(spawned);
            } else {
                ended.push(spawned.extension);
            }
        }
        self.extensions_state.extension_processes = alive;
        for extension in ended {
            self.note(&format!("扩展 {extension} 的进程结束了"));
        }
    }

    /// Answers a question of the host of the extensions.
    ///
    /// The host asks the editor for things the editor knows and the host
    /// cannot: the roots of the workspace, the text of a file, the file that
    /// is open now. A question that cannot be answered is **refused out
    /// loud**: a host that waits for ever is a host the person has to
    /// restart.
    ///
    /// **The extension is named**, because there is one host per extension:
    /// the answer goes back to the host that asked, and the permission of the
    /// extension is what the editor holds it to.
    pub(crate) fn answer_the_host(
        &mut self,
        extension: &str,
        id: u64,
        method: &str,
        params: &serde_json::Value,
    ) {
        // The answer is worked out first: the window is asked what it knows,
        // and only then is the host written to.
        let answer = self.the_answer_of_the_host(extension, id, method, params);
        let TheAnswer::Ready(answer) = answer else {
            // The answer is on its way: the request went to the network on a
            // thread of its own, and the answer comes back later.
            return;
        };
        let Some(session) = self.extensions_state.extension_hosts.get_mut(extension) else {
            return;
        };
        let said = match answer {
            Ok(result) => session.answer(id, result),
            Err(reason) => session.refuse(id, -32601, &reason),
        };
        if let Err(error) = said {
            self.note(&format!("扩展宿主的答案发不出去：{error}"));
        }
    }

    /// Starts a process for an extension.
    ///
    /// The editor holds the process: it is the one that has to be able to
    /// stop it, and the one that knows which extension it belongs to.
    pub(crate) fn spawn_a_process_of_an_extension(
        &mut self,
        extension: &str,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let command = params
            .get("command")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let args: Vec<String> = params
            .get("args")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let cwd = params
            .get("cwd")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|cwd| !cwd.is_empty());
        let spawned = extension_process::spawn(extension, &command, &args, cwd)?;
        let pid = spawned.pid();
        let command = spawned.command.clone();
        self.extensions_state.extension_processes.push(spawned);
        Ok(serde_json::json!({ "pid": pid, "command": command }))
    }

    /// Goes to the network for an extension.
    ///
    /// The request goes on a thread of its own: the window must not wait for
    /// the network. The answer comes back through the channel, and the window
    /// writes it to the host that asked.
    pub(crate) fn ask_the_network_for_an_extension(
        &mut self,
        extension: &str,
        id: u64,
        params: &serde_json::Value,
    ) -> TheAnswer {
        let method = params
            .get("method")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("GET")
            .trim()
            .to_owned();
        let url = params
            .get("url")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if url.is_empty() {
            return TheAnswer::Ready(Err("要访问网络，得说清去哪里：url 不是地址".to_owned()));
        }
        let body = params
            .get("body")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let sender = self.extensions_state.extension_net.sender().clone();
        let wake = self.background_wake();
        let extension = extension.to_owned();
        std::thread::spawn(move || {
            let answer = match mobius_extensions::net::fetch(&method, &url, body.as_deref()) {
                Ok(answer) => Ok(serde_json::json!({
                    "status": answer.status,
                    "body": answer.body,
                })),
                Err(reason) => Err(reason),
            };
            send_and_wake(
                &sender,
                extension_net::Answered {
                    extension,
                    id,
                    answer,
                },
                &wake,
            );
        });
        TheAnswer::Later
    }

    /// Writes the answers of the network to the hosts that asked for them.
    ///
    /// The answer goes back to the host that asked: there is one host per
    /// extension, and a host that waits for ever is a host the person has
    /// to restart.
    ///
    /// The answers that were written are given back: they say what the
    /// network said.
    pub(crate) fn answer_the_hosts_that_went_to_the_network(
        &mut self,
    ) -> Vec<extension_net::Answered> {
        let answered = self.extensions_state.extension_net.drain();
        for one in &answered {
            let Some(session) = self
                .extensions_state
                .extension_hosts
                .get_mut(&one.extension)
            else {
                continue;
            };
            let said = match &one.answer {
                Ok(result) => session.answer(one.id, result.clone()),
                Err(reason) => session.refuse(one.id, -32601, reason),
            };
            if let Err(error) = said {
                self.note(&format!("扩展宿主的答案发不出去：{error}"));
            }
        }
        answered
    }

    /// Whether an extension says in its manifest that it needs a permission.
    ///
    /// The list in the manifest is **asked for**, not given: the editor gives
    /// an extension only the permissions it really has, and a permission the
    /// editor does not have is said out loud when the manifest is read.
    pub(crate) fn extension_asks_for(&self, extension: &str, permission: &str) -> bool {
        self.extensions_state
            .extensions
            .iter()
            .find(|installed| installed.manifest.id() == extension)
            .is_some_and(|installed| {
                installed
                    .manifest
                    .permissions
                    .iter()
                    .any(|asked| asked == permission)
            })
    }

    /// Puts the rows of a view where the host asked for them.
    ///
    /// The rows are the **whole** content of the view: a call replaces what
    /// was there, it does not add to it.
    ///
    /// A view that is not there is **refused with the reason**: an extension
    /// that puts rows in a view nobody has is an extension that is lost.
    pub(crate) fn set_the_items_of_a_view(
        &mut self,
        params: &serde_json::Value,
    ) -> Result<(), String> {
        let view = extension_host::view_id_from(params)?;
        if !self
            .extensions_state
            .extension_views
            .iter()
            .any(|one| one.id == view)
        {
            return Err(format!("没有这个视图：{view}"));
        }
        let items = extension_host::view_items_from(params)?;
        let count = items.len();
        self.extensions_state
            .extension_view_items
            .insert(view.clone(), items);
        self.status = Some(format!("视图 {view} 放了 {count} 行"));
        Ok(())
    }

    /// Tells the extensions that asked to hear about saves that a document is
    /// about to be written, or has been written.
    ///
    /// The extensions that hear about it are the ones that asked for
    /// `workspace.read` or `workspace.write`: a save is news about a file,
    /// and an extension that cannot read a file is not told about one.
    ///
    /// The notification **does not wait for an answer**: the save goes on
    /// while the extension thinks. A host that cannot be told is named in the
    /// developer log, not in the state line: a save that worked must not look
    /// like a save that did not.
    pub(crate) fn tell_the_extensions_about_the_save(
        &mut self,
        will_save: bool,
        path: &Path,
        text: Option<&str>,
    ) {
        let uri = mobius_lsp::protocol::file_uri(path);
        let shown = path.display().to_string();
        let allowed: Vec<String> = self
            .extensions_state
            .extensions
            .iter()
            .filter(|installed| {
                installed.enabled
                    && installed.manifest.permissions.iter().any(|permission| {
                        permission == "workspace.read" || permission == "workspace.write"
                    })
            })
            .map(|installed| installed.manifest.id())
            .collect();
        let (method, params) = if will_save {
            (
                mobius_extension_host::protocol::WILL_SAVE,
                mobius_extension_host::protocol::will_save_params(
                    &uri,
                    &shown,
                    text.unwrap_or_default(),
                    "save",
                ),
            )
        } else {
            (
                mobius_extension_host::protocol::DID_SAVE,
                mobius_extension_host::protocol::did_save_params(&uri, &shown),
            )
        };
        let mut failures = Vec::new();
        for (id, host) in self.extensions_state.extension_hosts.iter_mut() {
            if !allowed.contains(id) || !host.is_a_process() {
                continue;
            }
            if let Err(error) = host.notify(method, params.clone()) {
                failures.push(format!("{id}：{error}"));
            }
        }
        for failure in failures {
            self.note(&format!("保存的通知没有发出去：{failure}"));
        }
    }
}
