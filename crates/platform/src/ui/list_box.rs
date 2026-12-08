//! 浮在正文上的一份名单。
//!
//! 有些事要人挑一个：最近打开过的文件、重新打开时用的编码。挑的是哪一样
//! 是上层的事，这个盒子只管把名单摆出来，让人用键盘挑一项。
//!
//! 盒子自己不做任何事：它给出被挑中的那一项，上层拿着那一项去办。

use std::path::PathBuf;

/// 名单里的一项背后是的东西。
///
/// 名单上写的是给人看的说法，这里面才是那件事本身：上层拿着它去打开文件，
/// 或者去改这个文件被读成什么样子。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    /// 一个文件。
    File(PathBuf),
    /// 一种编码，写给设置用的名字。
    Encoding(String),
}

/// 名单里的一项。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// 摆在前面的大字：文件的名字，编码的名字。
    pub title: String,
    /// 摆在大字下面的小字：文件在哪里，编码是什么。
    pub subtitle: String,
    /// 这一项背后是的东西。
    pub payload: Payload,
}

/// 浮在正文上的名单。
#[derive(Clone, Debug)]
pub struct ListBox {
    /// 名单问的是什么。
    title: String,
    /// 名单上的东西，从上到下就是摆出来的顺序。
    items: Vec<ListItem>,
    /// 挑的是第几项。
    selected: usize,
}

impl ListBox {
    /// Opens the list with those things in it.
    pub fn new(title: &str, items: Vec<ListItem>) -> Self {
        ListBox {
            title: title.to_owned(),
            items,
            selected: 0,
        }
    }

    /// 名单问的是什么。
    pub fn title(&self) -> &str {
        &self.title
    }

    /// 名单上的东西。
    pub fn items(&self) -> &[ListItem] {
        &self.items
    }

    /// 挑的是第几项。
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// 被挑中的那一项。
    pub fn selected_item(&self) -> Option<&ListItem> {
        self.items.get(self.selected)
    }

    /// 挑下一项。
    ///
    /// 最后一项就是到底了：后面没有东西了，指着它走只是白走。
    pub fn select_next(&mut self) {
        if self.selected + 1 < self.items.len() {
            self.selected += 1;
        }
    }

    /// 挑上一项。
    ///
    /// 第一项就是开头了：前面没有东西了。
    pub fn select_previous(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一份有两项的名单。
    fn a_list() -> ListBox {
        ListBox::new(
            "打开最近",
            vec![
                ListItem {
                    title: "main.rs".to_owned(),
                    subtitle: "D:/work/editor/src/main.rs".to_owned(),
                    payload: Payload::File(PathBuf::from("D:/work/editor/src/main.rs")),
                },
                ListItem {
                    title: "lib.rs".to_owned(),
                    subtitle: "D:/work/editor/src/lib.rs".to_owned(),
                    payload: Payload::File(PathBuf::from("D:/work/editor/src/lib.rs")),
                },
            ],
        )
    }

    #[test]
    fn a_new_list_picks_the_first_thing() {
        let list = a_list();
        assert_eq!(list.selected(), 0);
        assert_eq!(list.selected_item().map(|item| item.title.as_str()), Some("main.rs"));
        assert_eq!(list.title(), "打开最近");
    }

    #[test]
    fn the_arrows_walk_the_list() {
        let mut list = a_list();
        list.select_next();
        assert_eq!(list.selected_item().map(|item| item.title.as_str()), Some("lib.rs"));
        list.select_previous();
        assert_eq!(list.selected_item().map(|item| item.title.as_str()), Some("main.rs"));
    }

    #[test]
    fn the_end_of_the_list_is_the_end() {
        let mut list = a_list();
        list.select_next();
        list.select_next();
        assert_eq!(list.selected(), 1, "there is nothing after the last thing");
        list.select_previous();
        list.select_previous();
        assert_eq!(list.selected(), 0, "there is nothing before the first thing");
    }

    #[test]
    fn a_list_with_nothing_in_it_picks_nothing() {
        let list = ListBox::new("空的", Vec::new());
        assert!(list.selected_item().is_none());
        assert!(list.items().is_empty());
    }
}
