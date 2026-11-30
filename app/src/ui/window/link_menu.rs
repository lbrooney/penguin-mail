//! Context menu for web and `mailto:` links inside message bodies.

use adw::prelude::*;
use gtk::gio;
use mailrs_client::link_clean::{self, LinkCopy};
use mailrs_domain::translate::{fill, gettext};

use super::MainWindow;
use crate::ui::conversation::ConversationView;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Item {
    Link(String),
    CleanLink(String),
    Address(String),
}

impl Item {
    pub(super) fn label(&self) -> String {
        match self {
            Item::Link(_) => gettext("Copy Link"),
            Item::CleanLink(_) => gettext("Copy Link Without Trackers"),
            Item::Address(_) => gettext("Copy Address"),
        }
    }

    pub(super) fn action(&self) -> &'static str {
        match self {
            Item::Link(_) => "win.link-copy",
            Item::CleanLink(_) => "win.link-copy-clean",
            Item::Address(_) => "win.link-copy-address",
        }
    }

    pub(super) fn target(&self) -> &str {
        match self {
            Item::Link(value) | Item::CleanLink(value) | Item::Address(value) => value,
        }
    }
}

pub(super) fn plan(href: &str) -> Option<(Option<String>, Vec<Item>)> {
    match link_clean::inspect(href)? {
        LinkCopy::Web {
            site,
            url,
            without_trackers,
        } => {
            let entries = match without_trackers {
                Some(clean) => vec![Item::Link(url), Item::CleanLink(clean)],
                None => vec![Item::Link(url)],
            };
            Some((Some(site), entries))
        }
        LinkCopy::Mailto(address) => Some((None, vec![Item::Address(address)])),
    }
}

fn menu_model(heading: Option<&str>, entries: &[Item]) -> gio::Menu {
    let menu = gio::Menu::new();
    let section = gio::Menu::new();
    for item in entries {
        let entry = gio::MenuItem::new(Some(&item.label()), None);
        entry.set_action_and_target_value(Some(item.action()), Some(&item.target().to_variant()));
        section.append_item(&entry);
    }
    menu.append_section(heading, &section);
    menu
}

impl MainWindow {
    /// Falls back to the message menu when `href` is rejected, so a
    /// disagreement with the page script never drops a click silently.
    pub(super) fn open_link_menu(
        &self,
        view: &ConversationView,
        href: &str,
        message_id: Option<&str>,
        x: f64,
        y: f64,
    ) {
        let Some((heading, entries)) = plan(href) else {
            if let Some(id) = message_id {
                self.open_message_menu(view, id, x, y);
            }
            return;
        };
        view.popup_menu(&menu_model(heading.as_deref(), &entries), x, y);
    }

    pub(super) fn copy_link(&self, view: &ConversationView, url: &str) {
        self.copy_text(view, url, &gettext("Link copied"));
    }

    pub(super) fn copy_link_without_trackers(&self, view: &ConversationView, url: &str) {
        self.copy_text(view, url, &gettext("Link copied without trackers"));
    }

    pub(super) fn copy_address(&self, view: &ConversationView, address: &str) {
        self.copy_text(
            view,
            address,
            &fill(&gettext("Copied {address}"), &[("address", address)]),
        );
    }

    fn copy_text(&self, view: &ConversationView, text: &str, toast: &str) {
        view.page.clipboard().set_text(text);
        self.toast(toast);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracked_web_link_offers_site_heading_copy_and_clean_copy() {
        assert_eq!(
            plan("https://news.example.com/post?id=7&utm_source=email&fbclid=abc"),
            Some((
                Some("example.com".to_string()),
                vec![
                    Item::Link(
                        "https://news.example.com/post?id=7&utm_source=email&fbclid=abc"
                            .to_string()
                    ),
                    Item::CleanLink("https://news.example.com/post?id=7".to_string()),
                ]
            ))
        );
    }

    #[test]
    fn clean_web_link_omits_tracker_removal_item() {
        assert_eq!(
            plan("https://example.com/news?id=7"),
            Some((
                Some("example.com".to_string()),
                vec![Item::Link("https://example.com/news?id=7".to_string())]
            ))
        );
    }

    #[test]
    fn mailto_link_offers_copy_address() {
        assert_eq!(
            plan("mailto:dana+news@example.com?subject=Hi"),
            Some((
                None,
                vec![Item::Address("dana+news@example.com".to_string())]
            ))
        );
    }

    #[test]
    fn internal_and_invalid_links_produce_no_plan() {
        for href in [
            "mailrs:menu/m1/10/20",
            "mailrs:toggle/m1",
            "javascript:alert(1)",
            "#top",
            "http://[bad",
            "mailto:?subject=Hi",
            "mailto:alice%00@example.com",
            "mailto:alice%C2%85@example.com",
            "mailto:alice%00%ZZ@example.com",
            "mailto:alice%FF@example.com",
        ] {
            assert!(plan(href).is_none(), "{href}");
        }
    }

    #[test]
    fn every_item_action_is_installed_and_labelled() {
        use crate::ui::window::shortcuts::MESSAGE_ACTIONS;
        for item in [
            Item::Link("https://example.com".to_string()),
            Item::CleanLink("https://example.com".to_string()),
            Item::Address("dana@example.com".to_string()),
        ] {
            assert!(!item.label().is_empty());
            let name = item
                .action()
                .strip_prefix("win.")
                .expect("win. action prefix");
            assert!(
                MESSAGE_ACTIONS
                    .iter()
                    .any(|(installed, _)| *installed == name),
                "{name} is not in MESSAGE_ACTIONS"
            );
        }
    }
}
