//! The Mac's own menu bar, at the top of the screen (brief 68 part 5),
//! built from the same registry as the menus in the window on other
//! systems.
//!
//! The keys are written in the names, not given to the system: a system
//! key would be taken before a text field sees it, so Cmd+C in a name
//! field would copy the model. Prism's own keymap runs the keys.

use std::sync::Mutex;

use muda::accelerator::Accelerator;
use muda::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, PredefinedMenuItem, Submenu};

use crate::actions::registry::Entry;
use crate::chrome::{Chrome, Source};

/// Items picked since the app last looked.
static PICKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

const NO_KEY: Option<Accelerator> = None;

pub struct MacMenu {
    _menu: Menu,
    /// Each action's item, and what it shows now: its text, whether it is
    /// enabled and whether it is ticked.
    items: Vec<(&'static str, CheckMenuItem, (String, bool, bool))>,
}

/// What an action's item shows.
fn shown(chrome: &Chrome, id: &str) -> (String, bool, bool) {
    let key = chrome.key_label(id);
    let mut text = chrome.label(id).unwrap_or_default();
    if !key.is_empty() {
        text = format!("{text}   {key}");
    }
    // "&" would mark a letter; write it as itself.
    let on = chrome.enabled(id);
    (text.replace('&', "&&"), on, on && chrome.checked(id))
}

impl MacMenu {
    /// Build the menus and show them. `wake` is called when one is picked.
    pub fn new(chrome: &Chrome, wake: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            PICKED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(e.id.0.clone());
            wake();
        }));
        let menu = Menu::new();
        let mut items = Vec::new();
        let app = Submenu::new("Prism", true);
        let about = Self::item(chrome, "help.about", &mut items);
        let prefs = Self::item(chrome, "win.prefs", &mut items);
        let line = PredefinedMenuItem::separator;
        app.append_items(&[
            &about,
            &line(),
            &prefs,
            &line(),
            &PredefinedMenuItem::services(None),
            &line(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &line(),
            &PredefinedMenuItem::quit(None),
        ])
        .ok()?;
        menu.append(&app).ok()?;
        for (name, list) in chrome.reg.menubar() {
            let sub = Submenu::new(name, true);
            Self::fill(chrome, &sub, &Entry::from_items(list), &mut items)?;
            menu.append(&sub).ok()?;
        }
        menu.init_for_nsapp();
        Some(Self { _menu: menu, items })
    }

    fn item(
        chrome: &Chrome,
        id: &'static str,
        items: &mut Vec<(&'static str, CheckMenuItem, (String, bool, bool))>,
    ) -> CheckMenuItem {
        let now = shown(chrome, id);
        let item = CheckMenuItem::with_id(id, &now.0, now.1, now.2, NO_KEY);
        items.push((id, item.clone(), now));
        item
    }

    fn fill(
        chrome: &Chrome,
        sub: &Submenu,
        list: &[Entry],
        items: &mut Vec<(&'static str, CheckMenuItem, (String, bool, bool))>,
    ) -> Option<()> {
        for e in list {
            let made: Box<dyn IsMenuItem> = match e {
                Entry::Action(id) => Box::new(Self::item(chrome, id, items)),
                Entry::Separator => Box::new(PredefinedMenuItem::separator()),
                Entry::Sub(name, inner) => {
                    let s = Submenu::new(name, true);
                    Self::fill(chrome, &s, inner, items)?;
                    Box::new(s)
                }
            };
            sub.append(&*made).ok()?;
        }
        Some(())
    }

    /// Run what was picked, and bring the items up to date. Once a frame.
    pub fn update(&mut self, chrome: &mut Chrome) {
        let picked = std::mem::take(&mut *PICKED.lock().unwrap_or_else(|e| e.into_inner()));
        for id in picked {
            if let Some((id, ..)) = self.items.iter().find(|(i, ..)| *i == id) {
                chrome.run(id, Source::Menu);
            }
        }
        for (id, item, was) in &mut self.items {
            let now = shown(chrome, id);
            // The system ticks an item itself when it is picked.
            if item.is_checked() != now.2 {
                item.set_checked(now.2);
            }
            if now == *was {
                continue;
            }
            if now.0 != was.0 {
                item.set_text(&now.0);
            }
            if now.1 != was.1 {
                item.set_enabled(now.1);
            }
            *was = now;
        }
    }
}
