pub(crate) mod extension_box {
    //! The box that asks which extension goes away.
    //!
    //! "Uninstall an extension" cannot be answered by a name that is already
    //! known: several extensions may be installed, and the person has to pick
    //! one. The box lists them, and the picked one is the one that goes.
    //!
    //! Taking something away is not like switching it off, so the box says it
    //! **twice**: the first time the person hears which folder is about to be
    //! deleted, and only the second time is it deleted. A box that deletes on the
    //! first keystroke is a box that a person cannot stop halfway through.
    //!
    //! The box is a thing of its own: it has no window in it, and it does not
    //! know what happens to the extension that is picked.

    use std::path::PathBuf;

    /// One extension, as the box shows it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ExtensionItem {
        /// The id the extension is known by: `publisher.name`.
        pub id: String,
        /// The name the person reads.
        pub name: String,
        /// The version it says about itself.
        pub version: String,
        /// Where it lives on disk.
        pub folder: PathBuf,
        /// Whether the editor may take this one away.
        ///
        /// An extension of the project is the person's own source: it is not
        /// deleted, and the box says so.
        pub removable: bool,
    }

    /// The box that asks which extension is taken away.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ExtensionBox {
        /// The extensions that are installed, in the order they are shown.
        items: Vec<ExtensionItem>,
        /// Which one is picked, counted from the first one.
        selected: usize,
        /// Whether the box has already said what is about to happen.
        said_again: bool,
    }

    impl ExtensionBox {
        /// Opens the box with the extensions that are installed.
        pub fn new(items: Vec<ExtensionItem>) -> Self {
            ExtensionBox {
                items,
                selected: 0,
                said_again: false,
            }
        }

        /// The extensions the box shows.
        pub fn items(&self) -> &[ExtensionItem] {
            &self.items
        }

        /// Which one is picked, counted from the first one.
        pub fn selected(&self) -> usize {
            self.selected
        }

        /// The one that is picked.
        pub fn selected_item(&self) -> Option<&ExtensionItem> {
            self.items.get(self.selected)
        }

        /// Whether the box has already said what is about to happen.
        pub fn said_again(&self) -> bool {
            self.said_again
        }

        /// Says it again: the person has been told what is about to happen, and
        /// the next time they press the key it happens.
        pub fn say_it_again(&mut self) {
            self.said_again = true;
        }

        /// Picks the one after this one.
        ///
        /// The last one is the end of the list: there is nothing after it.
        pub fn select_next(&mut self) {
            if self.selected + 1 < self.items.len() {
                self.selected += 1;
                // What was said was said about the one that was picked: picking
                // another one starts the saying over.
                self.said_again = false;
            }
        }

        /// Picks the one before this one.
        ///
        /// The first one is the beginning of the list: there is nothing before it.
        pub fn select_previous(&mut self) {
            if self.selected > 0 {
                self.selected -= 1;
                self.said_again = false;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// An extension in the box.
        fn an_item(name: &str, removable: bool) -> ExtensionItem {
            ExtensionItem {
                id: format!("codeweaver.{name}"),
                name: name.to_owned(),
                version: "1.0.0".to_owned(),
                folder: PathBuf::from(format!("C:/ext/{name}")),
                removable,
            }
        }

        /// A box with two extensions in it.
        fn a_box() -> ExtensionBox {
            ExtensionBox::new(vec![an_item("one", true), an_item("two", false)])
        }

        #[test]
        fn a_new_box_picks_the_first_extension() {
            let box_ = a_box();
            assert_eq!(box_.selected(), 0);
            assert_eq!(
                box_.selected_item().map(|item| item.name.as_str()),
                Some("one")
            );
        }

        #[test]
        fn the_extension_after_the_one_that_is_picked_is_picked() {
            let mut box_ = a_box();
            box_.select_next();
            assert_eq!(
                box_.selected_item().map(|item| item.name.as_str()),
                Some("two")
            );
        }

        #[test]
        fn the_end_of_the_list_is_the_end() {
            let mut box_ = a_box();
            box_.select_next();
            box_.select_next();
            assert_eq!(box_.selected(), 1, "there is nothing after the last one");
            box_.select_previous();
            box_.select_previous();
            assert_eq!(box_.selected(), 0, "there is nothing before the first one");
        }

        #[test]
        fn a_box_with_one_extension_in_it_stays_where_it_is() {
            let mut box_ = ExtensionBox::new(vec![an_item("one", true)]);
            box_.select_previous();
            assert_eq!(box_.selected(), 0);
            box_.select_next();
            assert_eq!(box_.selected(), 0);
        }

        #[test]
        fn a_box_with_nothing_in_it_picks_nothing() {
            let box_ = ExtensionBox::new(Vec::new());
            assert!(box_.selected_item().is_none());
            assert!(box_.items().is_empty());
        }

        #[test]
        fn what_was_said_is_remembered_until_another_one_is_picked() {
            let mut box_ = a_box();
            assert!(!box_.said_again());
            box_.say_it_again();
            assert!(box_.said_again());

            // Picking another extension starts over: the thing that was said was
            // said about the other one.
            box_.select_next();
            assert!(!box_.said_again(), "got {:?}", box_.said_again());
        }

        #[test]
        fn an_extension_of_the_project_is_marked_as_one_that_stays() {
            let box_ = a_box();
            assert!(box_.items()[0].removable);
            assert!(
                !box_.items()[1].removable,
                "an extension of the project is not taken away"
            );
        }
    }
}

pub(crate) mod market_box {
    //! The box that lists the extensions of the markets.
    //!
    //! Installing an extension by its id is only for a person who knows the id.
    //! A market says what there is to install, and this box shows it: the name
    //! of every extension, the version, and the market it comes from.
    //!
    //! An extension that is already installed says so: a person who picks it
    //! again is told that it is there, instead of being told that it went wrong.
    //!
    //! The box is a thing of its own: it has no window in it, and it does not
    //! know what happens to the extension that is picked.

    /// How an extension of a market stands at the moment.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MarketState {
        /// It is not in the editor yet.
        NotInstalled,
        /// It is being installed: the download is on its way.
        Installing,
        /// It is in the editor.
        Installed,
        /// It is in the editor, and the market has a **newer** one.
        ///
        /// The person may bring the new one in: that is an upgrade, and it does
        /// not take the extension away first — the new one is put in place only
        /// when it is there.
        Upgradable,
        /// It is being upgraded: the download is on its way.
        Upgrading,
        /// It is in the editor, and the market has an **older** one.
        ///
        /// The person may take the extension back to that one: that is a
        /// downgrade, and it is a thing of its own — it is never done by
        /// accident, and the old one is put in place only when it is there.
        Downgradable,
        /// It is being downgraded: the download is on its way.
        Downgrading,
    }

    /// One extension of a market, as the box shows it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct MarketItem {
        /// The id the extension is known by: `publisher.name`.
        pub id: String,
        /// The name the person reads.
        pub name: String,
        /// The version it says about itself.
        pub version: String,
        /// The version that is installed already, when it is.
        ///
        /// It is what the person compares the version of the market with: the
        /// two are written next to each other, so that it is said what the
        /// upgrade brings.
        pub installed_version: Option<String>,
        /// What it is for, when the market says.
        pub description: String,
        /// The market it comes from.
        pub market: String,
        /// The categories the market says it is in.
        ///
        /// A market sorts its extensions into categories, and a person who wants
        /// a formatter does not want to read through every extension there is.
        pub categories: Vec<String>,
        /// How it stands at the moment.
        pub state: MarketState,
    }

    impl MarketItem {
        /// An extension of a market that is not installed yet.
        pub fn new(id: &str, name: &str, version: &str, market: &str) -> Self {
            MarketItem {
                id: id.to_owned(),
                name: name.to_owned(),
                version: version.to_owned(),
                installed_version: None,
                description: String::new(),
                market: market.to_owned(),
                categories: Vec::new(),
                state: MarketState::NotInstalled,
            }
        }
    }

    /// The box that lists the extensions of the markets.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct MarketBox {
        /// The extensions of the markets, in the order they are shown.
        items: Vec<MarketItem>,
        /// What is being looked for, when something is.
        ///
        /// A market may have a hundred extensions in it, and a person who knows
        /// the name of the one they want should not have to read through all of
        /// them.
        filter: String,
        /// Which one is picked, counted from the first one **that the filter lets
        /// through**.
        selected: usize,
        /// The category the list is narrowed down to.
        ///
        /// `None` is every category: the list is only narrowed down when a person
        /// asks for a category.
        category: Option<String>,
    }

    impl MarketBox {
        /// Opens the box with the extensions of the markets.
        pub fn new(items: Vec<MarketItem>) -> Self {
            MarketBox {
                items,
                filter: String::new(),
                selected: 0,
                category: None,
            }
        }

        /// All the extensions the box has in it, filter or no filter.
        ///
        /// The count of them is what a person needs to tell an empty market from
        /// a list that was filtered down to nothing.
        pub fn items(&self) -> &[MarketItem] {
            &self.items
        }

        /// The categories of the extensions in the box, each of them once.
        ///
        /// They are in the order they first come up: the order of the market is
        /// the order a person reads them in.
        pub fn categories(&self) -> Vec<String> {
            let mut names: Vec<String> = Vec::new();
            for item in &self.items {
                for category in &item.categories {
                    if !names.contains(category) {
                        names.push(category.clone());
                    }
                }
            }
            names
        }

        /// The category the list is narrowed down to, if it is.
        pub fn category(&self) -> Option<&str> {
            self.category.as_deref()
        }

        /// Picks the next category: after the one that is picked comes the one
        /// after it, and after the last one comes every category again.
        ///
        /// The list is another one now: the extension that was picked may not be
        /// in it any more.
        pub fn pick_the_next_category(&mut self) {
            let mut every: Vec<Option<String>> = vec![None];
            every.extend(self.categories().into_iter().map(Some));
            let at = match self.category.as_deref() {
                None => 0,
                Some(current) => every
                    .iter()
                    .position(|one| one.as_deref() == Some(current))
                    .unwrap_or(0),
            };
            self.category = every[(at + 1) % every.len()].clone();
            self.selected = 0;
        }

        /// How many extensions the box has in the category that is picked.
        ///
        /// The words that are being looked for are not counted: they narrow the
        /// list down, but they do not take an extension away from the market.
        pub fn count(&self) -> usize {
            self.items()
                .iter()
                .filter(|item| self.in_the_category(item))
                .count()
        }

        /// Whether an extension is in the category that is picked.
        fn in_the_category(&self, item: &MarketItem) -> bool {
            match self.category.as_deref() {
                None => true,
                Some(wanted) => item.categories.iter().any(|one| one == wanted),
            }
        }

        /// The extensions the box shows: the ones the filter lets through.
        pub fn visible(&self) -> Vec<&MarketItem> {
            let needle = self.filter.to_lowercase();
            self.items
                .iter()
                .filter(|item| {
                    self.in_the_category(item)
                        && (needle.is_empty()
                            || item.id.to_lowercase().contains(&needle)
                            || item.name.to_lowercase().contains(&needle)
                            || item.description.to_lowercase().contains(&needle))
                })
                .collect()
        }

        /// What is being looked for.
        pub fn filter(&self) -> &str {
            &self.filter
        }
        /// Looks for something: the list narrows down to what matches.
        pub fn look_for(&mut self, character: char) {
            self.filter.push(character);
            // The list is another one now: the one that was picked may not be in
            // it any more.
            self.selected = 0;
        }

        /// Takes the last character of what is being looked for away.
        pub fn forget_the_last(&mut self) {
            self.filter.pop();
            self.selected = 0;
        }

        /// Which one is picked, counted from the first one.
        pub fn selected(&self) -> usize {
            self.selected
        }

        /// The one that is picked.
        pub fn selected_item(&self) -> Option<&MarketItem> {
            self.visible().get(self.selected).copied()
        }

        /// Picks the one after this one.
        ///
        /// The last one is the end of the list: there is nothing after it.
        pub fn select_next(&mut self) {
            if self.selected + 1 < self.visible().len() {
                self.selected += 1;
            }
        }

        /// Picks the one before this one.
        ///
        /// The first one is the beginning of the list: there is nothing before it.
        pub fn select_previous(&mut self) {
            if self.selected > 0 {
                self.selected -= 1;
            }
        }

        /// Says that the extension is being installed.
        ///
        /// It says whether that changed anything: an extension that is already
        /// installed is left alone.
        pub fn mark_installing(&mut self, id: &str) -> bool {
            match self.items.iter_mut().find(|item| item.id == id) {
                Some(item) if item.state == MarketState::NotInstalled => {
                    item.state = MarketState::Installing;
                    true
                }
                _ => false,
            }
        }

        /// Says that the extension is in the editor.
        ///
        /// It says whether that changed anything.
        pub fn mark_installed(&mut self, id: &str) -> bool {
            match self.items.iter_mut().find(|item| item.id == id) {
                Some(item) => {
                    item.state = MarketState::Installed;
                    // The version that is installed is the version of the market:
                    // that is the one that was just put in.
                    item.installed_version = Some(item.version.clone());
                    true
                }
                None => false,
            }
        }

        /// Says that the extension is being upgraded.
        ///
        /// It says whether that changed anything: an extension that cannot be
        /// upgraded is left alone.
        pub fn mark_upgrading(&mut self, id: &str) -> bool {
            match self.items.iter_mut().find(|item| item.id == id) {
                Some(item) if item.state == MarketState::Upgradable => {
                    item.state = MarketState::Upgrading;
                    true
                }
                _ => false,
            }
        }

        /// Says that the upgrade did not happen.
        ///
        /// A download that failed has to be tried again, so the extension goes
        /// back to being one that may be upgraded.
        ///
        /// It says whether that changed anything.
        pub fn mark_not_upgrading(&mut self, id: &str) -> bool {
            match self.items.iter_mut().find(|item| item.id == id) {
                Some(item) if item.state == MarketState::Upgrading => {
                    item.state = MarketState::Upgradable;
                    true
                }
                _ => false,
            }
        }

        /// Says that the extension is being taken back to an older version.
        ///
        /// It says whether that changed anything: an extension that cannot be
        /// downgraded is left alone.
        pub fn mark_downgrading(&mut self, id: &str) -> bool {
            match self.items.iter_mut().find(|item| item.id == id) {
                Some(item) if item.state == MarketState::Downgradable => {
                    item.state = MarketState::Downgrading;
                    true
                }
                _ => false,
            }
        }

        /// Says that the downgrade did not happen.
        ///
        /// A download that failed has to be tried again, so the extension goes
        /// back to being one that may be downgraded.
        ///
        /// It says whether that changed anything.
        pub fn mark_not_downgrading(&mut self, id: &str) -> bool {
            match self.items.iter_mut().find(|item| item.id == id) {
                Some(item) if item.state == MarketState::Downgrading => {
                    item.state = MarketState::Downgradable;
                    true
                }
                _ => false,
            }
        }

        /// Says that the extension is not being installed any more.
        ///
        /// A download that failed has to be tried again, so the extension goes
        /// back to being one that is not installed.
        ///
        /// It says whether that changed anything.
        pub fn mark_not_installing(&mut self, id: &str) -> bool {
            match self.items.iter_mut().find(|item| item.id == id) {
                Some(item) if item.state == MarketState::Installing => {
                    item.state = MarketState::NotInstalled;
                    true
                }
                _ => false,
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// An extension in the box.
        fn an_item(name: &str) -> MarketItem {
            MarketItem::new(
                &format!("codeweaver.{name}"),
                name,
                "1.0.0",
                "https://example.org/index.json",
            )
        }

        /// A box with two extensions in it.
        fn a_box() -> MarketBox {
            MarketBox::new(vec![an_item("one"), an_item("two")])
        }

        #[test]
        fn a_new_box_picks_the_first_extension() {
            let box_ = a_box();
            assert_eq!(box_.selected(), 0);
            assert_eq!(
                box_.selected_item().map(|item| item.name.as_str()),
                Some("one")
            );
        }

        #[test]
        fn the_extension_after_the_one_that_is_picked_is_picked() {
            let mut box_ = a_box();
            box_.select_next();
            assert_eq!(
                box_.selected_item().map(|item| item.name.as_str()),
                Some("two")
            );
        }

        #[test]
        fn the_end_of_the_list_is_the_end() {
            let mut box_ = a_box();
            box_.select_next();
            box_.select_next();
            assert_eq!(box_.selected(), 1, "there is nothing after the last one");
            box_.select_previous();
            box_.select_previous();
            assert_eq!(box_.selected(), 0, "there is nothing before the first one");
        }

        #[test]
        fn a_box_with_nothing_in_it_picks_nothing() {
            let box_ = MarketBox::new(Vec::new());
            assert!(box_.selected_item().is_none());
            assert!(box_.visible().is_empty());
        }

        #[test]
        fn an_extension_that_is_being_installed_is_not_installed_yet() {
            let mut box_ = a_box();
            assert!(box_.mark_installing("codeweaver.one"));
            assert_eq!(
                box_.visible()[0].state,
                MarketState::Installing,
                "the extension is on its way"
            );
            assert!(
                !box_.mark_installing("codeweaver.one"),
                "it is not on its way twice"
            );
        }

        #[test]
        fn an_extension_that_could_not_be_installed_may_be_tried_again() {
            let mut box_ = a_box();
            box_.mark_installing("codeweaver.one");
            assert!(box_.mark_not_installing("codeweaver.one"));
            assert_eq!(
                box_.visible()[0].state,
                MarketState::NotInstalled,
                "the extension may be picked again"
            );
        }

        #[test]
        fn an_extension_that_is_installed_is_not_installed_again() {
            let mut box_ = a_box();
            assert!(box_.mark_installed("codeweaver.one"));
            assert_eq!(box_.visible()[0].state, MarketState::Installed);
            assert!(
                !box_.mark_installing("codeweaver.one"),
                "an extension that is there is not installed again"
            );
        }

        #[test]
        fn an_extension_that_is_installed_knows_what_version_it_is() {
            let mut box_ = a_box();
            assert!(box_.mark_installed("codeweaver.one"));
            assert_eq!(box_.visible()[0].state, MarketState::Installed);
            assert_eq!(
                box_.visible()[0].installed_version.as_deref(),
                Some("1.0.0"),
                "the version that is installed is the one of the market"
            );
        }

        #[test]
        fn an_extension_that_may_be_upgraded_is_upgraded() {
            let mut box_ = a_box();
            box_.items[0].installed_version = Some("1.0.0".to_owned());
            box_.items[0].state = MarketState::Upgradable;

            assert!(box_.mark_upgrading("codeweaver.one"));
            assert_eq!(box_.visible()[0].state, MarketState::Upgrading);
            // An upgrade that failed may be tried again.
            assert!(box_.mark_not_upgrading("codeweaver.one"));
            assert_eq!(box_.visible()[0].state, MarketState::Upgradable);
        }

        #[test]
        fn an_extension_that_is_not_upgradable_is_not_upgraded() {
            let mut box_ = a_box();
            assert!(
                !box_.mark_upgrading("codeweaver.one"),
                "an extension that is not there cannot be upgraded"
            );
            assert_eq!(box_.visible()[0].state, MarketState::NotInstalled);
        }

        #[test]
        fn an_extension_that_may_be_downgraded_is_downgraded() {
            let mut box_ = a_box();
            box_.items[0].installed_version = Some("2.0.0".to_owned());
            box_.items[0].state = MarketState::Downgradable;

            assert!(box_.mark_downgrading("codeweaver.one"));
            assert_eq!(box_.visible()[0].state, MarketState::Downgrading);
            // A downgrade that failed may be tried again.
            assert!(box_.mark_not_downgrading("codeweaver.one"));
            assert_eq!(box_.visible()[0].state, MarketState::Downgradable);
        }

        #[test]
        fn an_extension_that_is_not_downgradable_is_not_downgraded() {
            let mut box_ = a_box();
            assert!(
                !box_.mark_downgrading("codeweaver.one"),
                "an extension that is not there cannot be downgraded"
            );
            assert_eq!(box_.visible()[0].state, MarketState::NotInstalled);
        }

        #[test]
        fn looking_for_something_narrows_the_list_down() {
            let mut box_ = MarketBox::new(vec![
                MarketItem::new("codeweaver.rust-tools", "Rust Tools", "1.0.0", "m"),
                MarketItem::new("codeweaver.go-tools", "Go Tools", "1.0.0", "m"),
            ]);
            assert_eq!(box_.visible().len(), 2);

            // The name of the extension is looked at.
            box_.look_for('u');
            assert_eq!(box_.filter(), "u");
            let shown = box_.visible();
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].id, "codeweaver.rust-tools");
        }

        #[test]
        fn the_words_of_the_description_are_looked_at_too() {
            let mut box_ = MarketBox::new(vec![
                MarketItem::new("codeweaver.rust-tools", "Rust Tools", "1.0.0", "m"),
                MarketItem::new("codeweaver.go-tools", "Go Tools", "1.0.0", "m"),
            ]);
            box_.items[1].description = "给 Go 项目用的命令".to_owned();

            box_.look_for('用');
            let shown = box_.visible();
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].id, "codeweaver.go-tools");
        }

        #[test]
        fn what_is_being_looked_for_can_be_taken_away() {
            let mut box_ = a_box();
            box_.look_for('o');
            box_.look_for('n');
            assert_eq!(box_.filter(), "on");
            box_.forget_the_last();
            assert_eq!(box_.filter(), "o");
        }

        #[test]
        fn the_picked_one_is_the_one_that_is_shown() {
            let mut box_ = MarketBox::new(vec![
                MarketItem::new("one", "One", "1.0.0", "m"),
                MarketItem::new("two", "Two", "1.0.0", "m"),
                MarketItem::new("three", "Three", "1.0.0", "m"),
            ]);
            box_.select_next();
            assert_eq!(
                box_.selected_item().map(|item| item.name.as_str()),
                Some("Two")
            );

            // The list narrows down: the picked one is the first of the new list.
            box_.look_for('t');
            assert_eq!(box_.selected(), 0);
            assert_eq!(
                box_.selected_item().map(|item| item.name.as_str()),
                Some("Two")
            );
        }

        /// An extension in a category.
        fn an_item_in(name: &str, categories: &[&str]) -> MarketItem {
            let mut item = MarketItem::new(&format!("codeweaver.{name}"), name, "1.0.0", "m");
            item.categories = categories.iter().map(|one| (*one).to_owned()).collect();
            item
        }

        #[test]
        fn the_categories_of_the_market_are_told_once_each() {
            let box_ = MarketBox::new(vec![
                an_item_in("one", &["programming", "formatters"]),
                an_item_in("two", &["programming"]),
                an_item_in("three", &["other"]),
            ]);
            assert_eq!(
                box_.categories(),
                vec!["programming", "formatters", "other"]
            );
        }

        #[test]
        fn only_the_extensions_of_the_category_are_shown() {
            let mut box_ = MarketBox::new(vec![
                an_item_in("one", &["programming"]),
                an_item_in("two", &["formatters"]),
            ]);
            // Without a category the list is the whole market.
            assert_eq!(box_.visible().len(), 2);
            assert_eq!(box_.count(), 2);

            box_.pick_the_next_category();
            assert_eq!(box_.category(), Some("programming"));
            let shown = box_.visible();
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].id, "codeweaver.one");
            assert_eq!(box_.count(), 1, "the market has one of them");
        }

        #[test]
        fn after_the_last_category_every_category_comes_back() {
            let mut box_ = MarketBox::new(vec![
                an_item_in("one", &["programming"]),
                an_item_in("two", &["formatters"]),
            ]);
            box_.pick_the_next_category();
            assert_eq!(box_.category(), Some("programming"));
            box_.pick_the_next_category();
            assert_eq!(box_.category(), Some("formatters"));
            box_.pick_the_next_category();
            assert_eq!(box_.category(), None, "every category comes back");
            assert_eq!(box_.visible().len(), 2);
        }

        #[test]
        fn a_category_and_the_words_that_are_looked_for_are_both_narrowing_the_list_down() {
            let mut box_ = MarketBox::new(vec![
                an_item_in("rust-tools", &["programming"]),
                an_item_in("rust-analyzer", &["programming"]),
                an_item_in("formatter", &["formatters"]),
            ]);
            box_.pick_the_next_category();
            box_.look_for('r');
            let shown = box_.visible();
            assert_eq!(shown.len(), 2, "both of them have an r in them");
            assert!(shown.iter().all(|item| item.id.contains("rust")));
        }
    }
}
