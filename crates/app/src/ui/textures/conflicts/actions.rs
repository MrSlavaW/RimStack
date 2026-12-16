//! What is done with the texture looked at: keep what the game uses, use another version, or
//! prefer one mod over another everywhere; each undone on its own.

use super::ConflictsView;
use crate::ui::button::Btn;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{TextSized, label};
use crate::words::put;
use crate::workspace::textures::conflict_list::{ConflictList, Filters, Planned, State, Undo};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};
use rimstack_core::base::sentence::Sentence;
use rimstack_core::mods::versions::{self, Refused};
use rimstack_core::{say, say_n};
use std::rc::Rc;

/// A check still with textures once the list is done: its title, its count, and how it is set.
type NextFilter = (Sentence, usize, fn(&mut Filters));

/// Every texture a preference would change, before anything is renamed.
pub(super) struct Preferring {
    winner: String,
    loser: String,
    planned: Rc<Vec<Planned>>,
    /// The list the plan was made from, which its places point into.
    list: std::sync::Arc<ConflictList>,
}

impl ConflictsView {
    fn looked_at(&self) -> Option<(std::sync::Arc<ConflictList>, usize)> {
        Some((self.list.clone()?, self.entry()?))
    }

    /// The next entry listed not reviewed yet, after the one looked at.
    fn next_to_review(&self, list: &ConflictList) -> Option<String> {
        let count = self.listed.len();
        (1..count)
            .map(|step| self.listed[(self.chosen + step) % count])
            .find(|&e| list.entries[e].state != State::Reviewed)
            .map(|e| list.entries[e].item.key.clone())
    }

    /// After an action: the next entry to review, or the list is done.
    fn move_on(&mut self, list: &ConflictList) {
        match self.next_to_review(list) {
            Some(key) => self.want = Some(key),
            None => self.done = true,
        }
    }

    pub fn done(&self) -> bool {
        self.done
    }

    pub fn undo_ready(&self) -> bool {
        self.last_undo.is_some()
    }

    pub(crate) fn focus_on(&mut self, owner: &str, cx: &mut Context<Self>) {
        let Some((list, entry)) = self.looked_at() else {
            return;
        };
        let column = Self::columns(&list, entry)
            .into_iter()
            .find(|&o| list.owner(o).key == owner);
        if let Some(column) = column {
            self.focus_mod(column, cx);
        }
    }

    pub fn keep_current(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.entry() {
            self.keep(vec![entry], say!("Kept the version in use"), cx);
        }
    }

    /// Every texture listed and not yet reviewed, as it is now.
    pub(super) fn to_keep(&self) -> Vec<usize> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        let listed = self.listed.iter().copied();
        listed
            .filter(|&e| list.entries[e].state != State::Reviewed)
            .collect()
    }

    pub fn keep_listed(&mut self, cx: &mut Context<Self>) {
        let entries = self.to_keep();
        let said = say_n!(
            entries.len(),
            "Kept the version in use of {} texture",
            "Kept the version in use of {} textures"
        );
        self.keep(entries, said, cx);
    }

    fn keep(&mut self, entries: Vec<usize>, said: Sentence, cx: &mut Context<Self>) {
        let Some(list) = self
            .list
            .clone()
            .filter(|_| !self.acting && !entries.is_empty())
        else {
            return;
        };
        self.acting = true;
        let app = crate::ui::app(cx);
        let held = list.clone();
        let keys: Vec<String> = entries
            .iter()
            .map(|&e| list.entries[e].item.key.clone())
            .collect();
        crate::jobs::run(
            "keep textures",
            cx,
            move || app.keep_current(&held, &entries),
            move |view: &mut Self, kept, cx| {
                view.acting = false;
                match kept {
                    Ok(undo) => {
                        let mut list = view.list.clone().unwrap_or(list);
                        let changed = std::sync::Arc::make_mut(&mut list);
                        for now in changed.entries.iter_mut() {
                            if keys.contains(&now.item.key) && now.state != State::Reviewed {
                                now.state = State::Reviewed;
                                changed.reviewed += 1;
                            }
                        }
                        view.list = Some(list.clone());
                        view.move_on(&list);
                        view.relist();
                        view.follow(cx);
                        view.offer_undo(said, undo, cx);
                    }
                    Err(problem) => failed(&problem, cx),
                }
                cx.notify();
            },
        );
    }

    /// The version focused for every side of the texture looked at.
    pub fn use_focused(&mut self, cx: &mut Context<Self>) {
        let Some((list, entry)) = self.looked_at().filter(|_| !self.acting) else {
            return;
        };
        let owner = list.owner(self.survey.focus).key.clone();
        self.acting = true;
        self.move_on(&list);
        let app = crate::ui::app(cx);
        crate::jobs::run(
            "use texture",
            cx,
            move || app.use_version(&list, entry, &owner),
            |view: &mut Self, used, cx| {
                view.acting = false;
                match used {
                    Ok(undo) => view.offer_undo(say!("Used the version chosen"), undo, cx),
                    Err(problem) => {
                        (view.want, view.done) = (None, false);
                        failed(&problem, cx)
                    }
                }
                cx.notify();
            },
        );
    }

    fn offer_undo(&mut self, said: Sentence, undo: Undo, cx: &mut Context<Self>) {
        self.last_undo = Some(undo.clone());
        let me = cx.entity().downgrade();
        crate::ui::notices::offer(
            put(&said),
            put(&say!("Undo")),
            move |_, cx| {
                let undo = undo.clone();
                let _ = me.update(cx, |view, cx| view.undo(undo, cx));
            },
            cx,
        );
    }

    pub fn undo_last(&mut self, cx: &mut Context<Self>) {
        if let Some(undo) = self.last_undo.clone() {
            self.undo(undo, cx);
        }
    }

    fn undo(&mut self, undo: Undo, cx: &mut Context<Self>) {
        if self.last_undo.as_ref() == Some(&undo) {
            self.last_undo = None;
        }
        self.done = false;
        let app = crate::ui::app(cx);
        crate::jobs::run(
            "undo texture choice",
            cx,
            move || {
                let done = app.undo_textures(&undo);
                app.textures_changed();
                done
            },
            |_: &mut Self, done, cx| {
                if let Err(problem) = done {
                    failed(&problem, cx);
                }
            },
        );
    }

    pub(super) fn start_preferring(&mut self, cx: &mut Context<Self>) {
        let Some((list, entry)) = self.looked_at() else {
            return;
        };
        let first = list.entries[entry].item.members[0];
        let texture = &list.textures[first].texture;
        let winner = list.owner(self.survey.focus).key.clone();
        let loser = list
            .owner(texture.versions[texture.in_use].owner)
            .key
            .clone();
        let planned = crate::ui::app(cx).preference(&list, &winner, &loser);
        self.preferring = Some(Preferring {
            winner,
            loser,
            planned: Rc::new(planned),
            list: list.clone(),
        });
        cx.notify();
    }

    pub(super) fn prefer(&mut self, cx: &mut Context<Self>) {
        let Some(preferring) = self.preferring.take() else {
            return;
        };
        let list = preferring.list.clone();
        self.acting = true;
        let app = crate::ui::app(cx);
        let planned = preferring.planned.clone();
        let planned = planned.as_ref().clone();
        crate::jobs::run(
            "prefer a mod's textures",
            cx,
            move || app.prefer(&list, &planned),
            |view: &mut Self, done, cx| {
                view.acting = false;
                match done {
                    Ok(undo) => view.offer_undo(say!("Preferred a mod's textures"), undo, cx),
                    Err(problem) => failed(&problem, cx),
                }
                cx.notify();
            },
        );
    }

    /// What using the focused version would set aside, or why it cannot be used.
    fn use_said(&self, list: &ConflictList, entry: usize) -> Result<Option<Sentence>, Sentence> {
        let mut aside = Vec::new();
        for &t in &list.entries[entry].item.members {
            let texture = &list.textures[t].texture;
            let Some(focus) = self.focused_in(texture) else {
                continue;
            };
            match versions::to_use(texture, focus) {
                Ok(_) => {
                    let later = texture.versions.iter().skip(focus + 1);
                    for v in later.filter(|v| !v.hidden) {
                        let name = list.owner(v.owner).name.clone();
                        if !aside.contains(&name) {
                            aside.push(name);
                        }
                    }
                }
                Err(Refused::Packed(owner)) => {
                    let name = list.owner(owner).name.clone();
                    return Err(say!(
                        "{} has this texture in its pack: it can only lose by loading earlier",
                        name
                    ));
                }
            }
        }
        if aside.is_empty() {
            return Ok(None);
        }
        let names = Sentence::listed(aside.into_iter().map(Sentence::from).collect());
        Ok(Some(say!("Sets aside {}'s version", names.inside())))
    }

    pub(super) fn action_bar(
        &self,
        theme: &Theme,
        list: &ConflictList,
        entry: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &theme.colours;
        let first = list.entries[entry].item.members[0];
        let texture = &list.textures[first].texture;
        let used_by = texture.versions[texture.in_use].owner;
        let in_use = self.survey.focus == used_by;
        let focused = list.owner(self.survey.focus).name.clone();
        let used = list
            .owner(texture.versions[texture.in_use].owner)
            .name
            .clone();
        let said = self.use_said(list, entry);
        let refused = said.is_err();
        let to_keep = self.to_keep().len();
        let note = match said {
            Ok(Some(said)) if !in_use => Some((put(&said), c.ink2)),
            Err(said) => Some((put(&said), c.warn)),
            _ => None,
        };
        let mods_differ = !in_use;
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(theme::GAP_LARGE)
            .px(theme::GAP_LARGE)
            .py(theme::GAP)
            .border_t_1()
            .border_color(c.edge)
            .child(
                Btn::new("conflicts-keep", put(&say!("Keep current")))
                    .primary()
                    .enabled(!self.acting)
                    .tip(put(&say!("Marks it reviewed and goes to the next (Space)")))
                    .on_click(cx.listener(|view, _, _, cx| view.keep_current(cx))),
            )
            .when(to_keep > 1, |d| {
                let said = say!("Keep current for all {}", crate::words::count(to_keep));
                d.child(
                    Btn::new("conflicts-keep-listed", put(&said))
                        .enabled(!self.acting)
                        .tip(put(&say!(
                            "Marks every texture listed reviewed as it is (Shift+Space)"
                        )))
                        .on_click(cx.listener(|view, _, _, cx| view.keep_listed(cx))),
                )
            })
            .child(
                Btn::new("conflicts-use", put(&say!("Use {}", focused)))
                    .enabled(!self.acting && !in_use && !refused)
                    .on_click(cx.listener(|view, _, _, cx| view.use_focused(cx))),
            )
            .when(mods_differ && !refused, |d| {
                d.child(
                    Btn::new(
                        "conflicts-prefer",
                        put(&say!("Prefer {} over {}…", focused, used)),
                    )
                    .enabled(!self.acting)
                    .tip(put(&say!("Lists every texture this would change first")))
                    .on_click(cx.listener(|view, _, _, cx| view.start_preferring(cx))),
                )
            })
            .when_some(note, |d, (note, colour)| {
                d.child(wrapped(theme, theme.small(), colour, note))
            })
            .into_any_element()
    }

    /// Why a reviewed texture is flagged again.
    pub(super) fn flag(
        &self,
        theme: &Theme,
        list: &ConflictList,
        entry: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let State::Changed(was) = &list.entries[entry].state else {
            return None;
        };
        let c = &theme.colours;
        let first = list.entries[entry].item.members[0];
        let texture = &list.textures[first].texture;
        let named = |key: &str| {
            let owner = list.owners.iter().find(|o| o.key == key);
            owner.map_or_else(|| key.to_string(), |o| o.name.clone())
        };
        let chose = match was.chose.is_empty() {
            true => list.game.name.clone(),
            false => named(&was.chose),
        };
        let now = list
            .owner(texture.versions[texture.in_use].owner)
            .name
            .clone();
        let day = crate::workspace::logs::day(was.at);
        let said = match chose == now {
            true => say!(
                "You kept {}'s version on {}. Its files have changed since.",
                chose,
                day
            ),
            false => say!(
                "You kept {}'s version on {}. The game now uses {}'s.",
                chose,
                day,
                now
            ),
        };
        let again = texture
            .versions
            .iter()
            .position(|v| list.owner(v.owner).key == was.chose)
            .filter(|&at| at != texture.in_use);
        let key = was.chose.clone();
        Some(
            crate::ui::widgets::notice(c.warn)
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::GAP_LARGE)
                .mx(theme::GAP_LARGE)
                .mt(theme::GAP)
                .child(wrapped(theme, theme.body(), c.ink, put(&said)))
                .when(again.is_some(), |d| {
                    d.child(
                        Btn::new("conflicts-again", put(&say!("Use {} again", chose)))
                            .enabled(!self.acting)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.focus_on(&key, cx);
                                view.use_focused(cx);
                            })),
                    )
                })
                .into_any_element(),
        )
    }

    /// In place of the surface while a preference waits to be confirmed.
    pub(super) fn preferring(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let preferring = self.preferring.as_ref()?;
        let list = preferring.list.as_ref();
        let c = &theme.colours;
        let named = |key: &str| {
            list.owners
                .iter()
                .find(|o| o.key == key)
                .map_or_else(|| list.game.name.clone(), |o| o.name.clone())
        };
        let (winner, loser) = (named(&preferring.winner), named(&preferring.loser));
        let count = preferring.planned.len();
        let said = say_n!(
            count,
            "{} texture would use {}'s version in place of {}'s:",
            "{} textures would use {}'s version in place of {}'s:",
            winner,
            loser
        );
        let names = preferring.planned.iter().map(|p| {
            let key = list.entries[p.entry]
                .item
                .key
                .trim_end_matches('*')
                .to_string();
            label(theme, theme.small(), c.ink2, key)
        });
        Some(
            div()
                .id("conflicts-preferring")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap(theme::GAP)
                .p(theme::GAP_WIDE)
                .overflow_y_scroll()
                .child(wrapped(theme, theme.body(), c.ink, put(&said)))
                .children(names)
                .child(
                    div()
                        .flex()
                        .gap(theme::GAP_LARGE)
                        .pt(theme::GAP)
                        .child(
                            Btn::new("conflicts-prefer-yes", put(&say!("Prefer {}", winner)))
                                .primary()
                                .enabled(count > 0)
                                .on_click(cx.listener(|view, _, _, cx| view.prefer(cx))),
                        )
                        .child(
                            Btn::new("conflicts-prefer-no", put(&say!("Cancel"))).on_click(
                                cx.listener(|view, _, _, cx| {
                                    view.preferring = None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// In place of the surface once every texture listed is reviewed.
    pub(super) fn finished(
        &self,
        theme: &Theme,
        list: &ConflictList,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &theme.colours;
        let f = &self.filters;
        let faint = self.faint.clone();
        let faint = move |t: usize, v: usize| faint.as_ref().map(|f| f[t][v]);
        let shown_too = Filters {
            hide_reviewed: false,
            ..f.clone()
        };
        let n = list.listed(self.narrow, &shown_too, &faint).len();
        let said = if list.entries.is_empty() {
            say!("No textures to review")
        } else if n == 0 {
            say!("No texture matches these filters")
        } else if f.sizes {
            say_n!(
                n,
                "{} texture with different sizes is reviewed.",
                "All {} textures with different sizes are reviewed."
            )
        } else if f.faint {
            say_n!(
                n,
                "{} texture with low opacity is reviewed.",
                "All {} textures with low opacity are reviewed."
            )
        } else if f.many {
            say_n!(
                n,
                "{} texture with 3+ versions is reviewed.",
                "All {} textures with 3+ versions are reviewed."
            )
        } else if f.changed {
            say_n!(
                n,
                "{} texture changed since reviewed is reviewed.",
                "All {} textures changed since reviewed are reviewed."
            )
        } else {
            say_n!(
                n,
                "{} texture is reviewed.",
                "All {} textures are reviewed."
            )
        };
        let counts = &self.counts;
        let next: Option<NextFilter> = [
            (
                say!("Different sizes"),
                counts.sizes,
                !f.sizes,
                (|f: &mut Filters| f.sizes = true) as fn(&mut Filters),
            ),
            (
                say!("Low opacity"),
                counts.faint.unwrap_or(0),
                !f.faint,
                |f| f.faint = true,
            ),
            (say!("3+ versions"), counts.many, !f.many, |f| f.many = true),
            (
                say!("Changed since reviewed"),
                counts.changed,
                !f.changed,
                |f| f.changed = true,
            ),
        ]
        .into_iter()
        .find(|(_, count, off, _)| *off && *count > 0)
        .map(|(title, count, _, set)| (title, count, set));
        let filtered = *f
            != Filters {
                text: f.text.clone(),
                ..Filters::default()
            };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(theme::GAP_LARGE)
            .child(label(theme, theme.title(), c.ink, put(&said)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(theme::GAP_LARGE)
                    .when_some(next, |d, (title, count, set)| {
                        d.child(
                            Btn::new(
                                "conflicts-next-filter",
                                put(&say!("Next: {}, {}", title.inside(), count)),
                            )
                            .primary()
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    let mut filters = Filters {
                                        text: view.filters.text.clone(),
                                        hide_reviewed: view.filters.hide_reviewed,
                                        ..Filters::default()
                                    };
                                    set(&mut filters);
                                    view.set_filters(filters, cx);
                                },
                            )),
                        )
                    })
                    .when(f.hide_reviewed, |d| {
                        d.child(
                            Btn::new("conflicts-show-reviewed", put(&say!("Show reviewed")))
                                .on_click(cx.listener(|view, _, _, cx| {
                                    let filters = Filters {
                                        hide_reviewed: false,
                                        ..view.filters.clone()
                                    };
                                    view.set_filters(filters, cx);
                                })),
                        )
                    })
                    .when(filtered, |d| {
                        d.child(
                            Btn::new("conflicts-clear-filters", put(&say!("Clear filters")))
                                .on_click(cx.listener(|view, _, _, cx| {
                                    let filters = Filters {
                                        text: view.filters.text.clone(),
                                        ..Filters::default()
                                    };
                                    view.set_filters(filters, cx);
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// A text that wraps: the layout checks measure a text on one line, so only its overlaps count.
fn wrapped(theme: &Theme, size: gpui::Pixels, colour: gpui::Hsla, text: String) -> gpui::Div {
    let text: gpui::SharedString = text.into();
    crate::ui::widgets::watched(
        div()
            .flex_1()
            .min_w_0()
            .spaced_text(theme, size, theme::LEADING)
            .text_color(colour),
        text.clone(),
        text,
        true,
    )
}

fn failed(problem: &rimstack_core::base::error::Error, cx: &mut gpui::App) {
    let said = crate::words::said_of(problem);
    crate::ui::notices::say(said, crate::ui::notices::Tone::Err, cx);
}
