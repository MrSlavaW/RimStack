//! The textures the active mods share, every version of one laid out to compare: the left pane
//! finds, the rest of the window compares.

use crate::changes::Changes;
use crate::workspace::textures::conflict_list::{ConflictList, Mode};
use gpui::{Context, IntoElement, ParentElement, Render, Styled, Window, div};
use rimstack_core::mods::library::ModId;
use rimstack_core::mods::versions::Owner;
use std::rc::Rc;

const READS: Changes = Changes::LIBRARY
    .or(Changes::TEXTURES)
    .or(Changes::LOAD_ORDER)
    .or(Changes::LANGUAGE);

/// Which entries are listed: every one, those a mod has a version of, those two mods share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Narrow {
    Everything,
    Mod(ModId),
    Pair(ModId, ModId),
}

pub struct ConflictsView {
    unseen: crate::ui::section::Unseen,
    pub(crate) mode: Mode,
    pub(crate) narrow: Narrow,
    list: Option<Rc<ConflictList>>,
    reading: crate::jobs::Lane,
    /// Read again once shown.
    stale: bool,
}

impl ConflictsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            unseen: crate::ui::section::Unseen::default(),
            mode: Mode::Mods,
            narrow: Narrow::Everything,
            list: None,
            reading: crate::jobs::Lane::default(),
            stale: true,
        };
        view.unseen.shown(false);
        crate::ui::hear(cx, READS, Self::heard);
        view
    }

    fn heard(&mut self, changes: Changes, cx: &mut Context<Self>) {
        let Some(changes) = self.unseen.pass(changes) else {
            return;
        };
        if changes.contains(Changes::LIBRARY | Changes::TEXTURES | Changes::LOAD_ORDER) {
            self.stale = true;
            self.read(cx);
        }
        cx.notify();
    }

    /// Shown when the Textures tab is and shows this pane.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if let Some(missed) = self.unseen.shown(shown) {
            self.heard(missed, cx);
        }
        if shown {
            self.read(cx);
        }
    }

    pub fn show(&mut self, mode: Mode, narrow: Narrow, cx: &mut Context<Self>) {
        if mode != self.mode {
            self.stale = true;
        }
        (self.mode, self.narrow) = (mode, narrow);
        self.read(cx);
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if !self.stale {
            return;
        }
        self.stale = false;
        let (app, mode) = (crate::ui::app(cx), self.mode);
        self.reading.run(
            "texture conflicts",
            cx,
            move |_| app.texture_conflicts(mode),
            |view, list, cx| {
                view.list = list.map(Rc::new);
                cx.notify();
            },
        );
    }

    pub fn list(&self) -> Option<&Rc<ConflictList>> {
        self.list.as_ref()
    }

    fn has(list: &ConflictList, entry: usize, id: ModId) -> bool {
        let members = &list.entries[entry].item.members;
        members.iter().any(|&t| {
            let versions = &list.textures[t].texture.versions;
            versions.iter().any(|v| match v.owner {
                Owner::Mod(_) => list.owner(v.owner).id == Some(id),
                Owner::Game => false,
            })
        })
    }

    /// The entries listed, by their place in the list read.
    pub fn listed(&self) -> Vec<usize> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        (0..list.entries.len())
            .filter(|&e| match self.narrow {
                Narrow::Everything => true,
                Narrow::Mod(id) => Self::has(list, e, id),
                Narrow::Pair(a, b) => Self::has(list, e, a) && Self::has(list, e, b),
            })
            .collect()
    }
}

impl Render for ConflictsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(String::new())
    }
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) mod tests;
