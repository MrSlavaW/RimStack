//! Every version of the texture looked at, on one surface: the same size or true to size,
//! zoomed and panned together, a crosshair at the same place on each.

use super::ConflictsView;
use crate::ui::button::Btn;
use crate::ui::controls::Choice;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{TextSized, label, measure};
use crate::words::put;
use crate::workspace::textures::conflict_list::{ConflictList, Drawn};
use gpui::{
    AnyElement, Bounds, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseMoveEvent, ObjectFit, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, canvas, div, fill, point,
    prelude::FluentBuilder, px, size,
};
use rimstack_core::mods::versions::Owner;
use rimstack_core::say;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Same,
    True,
}

pub const ZOOMS: [f32; 4] = [0., 1., 2., 4.];

pub struct Survey {
    /// The entry drawn, in the list it was read from.
    pub(super) of: Option<(usize, std::sync::Arc<ConflictList>)>,
    pub(super) drawn: Option<Rc<Drawn>>,
    /// The version focused, by its place in the texture's versions.
    pub focus: usize,
    pub size: Option<Size>,
    /// 0 fits each version to its place.
    pub zoom: f32,
    pub(super) pan: Point<f32>,
    /// Where the pointer is, as a share of the picture's width and height.
    pub(super) pointer: Option<Point<f32>>,
    pub(super) raise: bool,
    pub(super) room: Rc<Cell<Bounds<Pixels>>>,
    placed: Rc<RefCell<Vec<Placed>>>,
    dragged: Option<(Point<Pixels>, Point<f32>)>,
    pub(super) pictures: crate::ui::pictures::Pictures,
}

impl Default for Survey {
    fn default() -> Self {
        Self {
            of: None,
            drawn: None,
            focus: 0,
            size: None,
            zoom: 0.,
            pan: point(0.5, 0.5),
            pointer: None,
            raise: true,
            room: Rc::default(),
            placed: Rc::default(),
            dragged: None,
            pictures: Default::default(),
        }
    }
}

#[derive(Clone, Copy)]
struct Placed {
    picture: Bounds<Pixels>,
    member: usize,
    version: usize,
}

/// A place on the surface: a member's version, or a member a version lacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cell_ {
    pub member: usize,
    pub owner: Owner,
    pub version: Option<usize>,
}

impl ConflictsView {
    pub(super) fn entry(&self) -> Option<usize> {
        self.listed.get(self.chosen).copied()
    }

    /// Reads what the entry looked at is drawn from, when it or the list changed.
    pub(super) fn follow(&mut self, cx: &mut Context<Self>) {
        let (Some(list), Some(entry)) = (self.list.clone(), self.entry()) else {
            self.survey.of = None;
            self.survey.drawn = None;
            return;
        };
        let same = self.survey.of.as_ref();
        if same.is_some_and(|(e, l)| *e == entry && std::sync::Arc::ptr_eq(l, &list)) {
            return;
        }
        let moved = same.is_none_or(|(e, l)| {
            l.entries.get(*e).map(|x| &x.item.key) != Some(&list.entries[entry].item.key)
        });
        if moved {
            let first = &list.textures[list.entries[entry].item.members[0]].texture;
            let kept = self.focus_owner.as_ref().and_then(|owner| {
                first
                    .versions
                    .iter()
                    .position(|v| &list.owner(v.owner).key == owner)
            });
            self.survey.focus = kept.unwrap_or(first.in_use);
            self.survey.pan = point(0.5, 0.5);
            self.survey.pointer = None;
            self.survey.drawn = None;
            self.survey.size = None;
        }
        self.survey.of = Some((entry, list.clone()));
        let (app, members) = (crate::ui::app(cx), list.members_of(entry));
        self.drawing.run(
            "texture pictures",
            cx,
            move |_| app.drawn(&members),
            |view, drawn, cx| {
                view.survey.drawn = Some(Rc::new(drawn));
                view.read_difference(cx);
                cx.notify();
            },
        );
    }

    /// The owners of the versions shown, as columns, in load order.
    pub(super) fn columns(list: &ConflictList, entry: usize) -> Vec<Owner> {
        let mut owners: Vec<Owner> = list.entries[entry]
            .item
            .members
            .iter()
            .flat_map(|&t| list.textures[t].texture.versions.iter().map(|v| v.owner))
            .collect();
        owners.sort();
        owners.dedup();
        owners
    }

    /// Rows and columns: a set's sides by its versions, one texture's versions wrapped.
    pub fn grid(&self) -> Option<(usize, usize)> {
        let (entry, list) = self.survey.of.as_ref()?;
        let members = list.entries[*entry].item.members.len();
        let columns = Self::columns(list, *entry).len();
        if members > 1 {
            return Some((members, columns));
        }
        let room = self.survey.room.get().size;
        let (columns, _) = wrapped(columns, room, self.caption_height_for(), theme::GAP_LARGE);
        Some((self.versions_shown().div_ceil(columns.max(1)), columns))
    }

    fn versions_shown(&self) -> usize {
        self.survey
            .of
            .as_ref()
            .map_or(0, |(e, l)| Self::columns(l, *e).len())
    }

    fn caption_height_for(&self) -> Pixels {
        self.caption_height.get()
    }

    pub fn step_version(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some((entry, list)) = self.survey.of.clone() else {
            return;
        };
        let first = list.entries[entry].item.members[0];
        let count = list.textures[first].texture.versions.len() as isize;
        if count == 0 {
            return;
        }
        let to = (self.survey.focus as isize + by).rem_euclid(count) as usize;
        self.focus_version(to, cx);
    }

    pub(super) fn focus_version(&mut self, version: usize, cx: &mut Context<Self>) {
        self.survey.focus = version;
        if let Some((entry, list)) = &self.survey.of {
            let first = &list.textures[list.entries[*entry].item.members[0]].texture;
            let owner = first
                .versions
                .get(version)
                .map(|v| list.owner(v.owner).key.clone());
            self.focus_owner = owner;
        }
        self.read_difference(cx);
        cx.notify();
    }

    fn set_size(&mut self, size: Size, cx: &mut Context<Self>) {
        self.survey.size = Some(size);
        cx.notify();
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.survey.zoom = zoom;
        cx.notify();
    }

    fn point_at(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some((from, pan)) = self.survey.dragged.filter(|_| event.dragging()) {
            let moved = event.position - from;
            let placed = self.survey.placed.borrow().first().copied();
            if let Some(placed) = placed {
                let over = |side: Pixels| f32::from(side).max(1.);
                self.survey.pan = point(
                    (pan.x - f32::from(moved.x) / over(placed.picture.size.width)).clamp(0., 1.),
                    (pan.y - f32::from(moved.y) / over(placed.picture.size.height)).clamp(0., 1.),
                );
            }
            cx.notify();
            return;
        }
        let placed = self.survey.placed.borrow().clone();
        let over = placed.iter().find(|p| p.picture.contains(&event.position));
        let pointer = over.map(|p| {
            let at = event.position - p.picture.origin;
            point(
                f32::from(at.x) / f32::from(p.picture.size.width).max(1.),
                f32::from(at.y) / f32::from(p.picture.size.height).max(1.),
            )
        });
        let readout = over.zip(pointer).and_then(|(p, at)| self.readout(p, at));
        crate::ui::around::change(cx, |around| around.pixel = readout);
        if pointer != self.survey.pointer {
            self.survey.pointer = pointer;
            cx.notify();
        }
    }

    fn readout(&self, placed: &Placed, at: Point<f32>) -> Option<String> {
        let drawn = self.survey.drawn.as_ref()?;
        let picture = drawn
            .pictures
            .get(placed.member)?
            .get(placed.version)?
            .as_ref()?;
        let x = ((at.x * picture.width() as f32) as u32).min(picture.width().saturating_sub(1));
        let y = ((at.y * picture.height() as f32) as u32).min(picture.height().saturating_sub(1));
        let [r, g, b, a] = picture.get_pixel(x, y).0;
        let colour = format!("#{r:02x}{g:02x}{b:02x}");
        let opacity = (f32::from(a) / 2.55).round() as u32;
        Some(put(&say!(
            "Pixel {}, {}: {}, {}% opaque",
            x,
            y,
            colour,
            opacity
        )))
    }

    fn pointer_left(&mut self, cx: &mut Context<Self>) {
        crate::ui::around::change(cx, |around| around.pixel = None);
        if self.survey.pointer.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn surface(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &theme.colours;
        let Some(list) = self.list.clone() else {
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(label(
                    theme,
                    theme.body(),
                    c.ink3,
                    put(&say!("Reading the textures…")),
                ))
                .into_any_element();
        };
        let panel = |inner: AnyElement| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(inner)
                .into_any_element()
        };
        if let Some(preferring) = self.preferring(theme, &list, cx) {
            return panel(preferring);
        }
        if self.overview && !self.listed.is_empty() {
            return panel(self.overview_board(theme, &list, cx));
        }
        let shown = self
            .survey
            .of
            .clone()
            .filter(|_| !self.done && !self.listed.is_empty());
        let Some((entry, list)) = shown else {
            return panel(self.finished(theme, &list, cx));
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.toolbar(theme, &list, entry, window, cx))
            .children(self.flag(theme, &list, entry, cx))
            .child(match self.look {
                super::two::Look::Survey => self.board(theme, &list, entry, window, cx),
                _ => self.two_board(theme, &list, entry, cx),
            })
            .child(self.action_bar(theme, &list, entry, cx))
            .into_any_element()
    }

    fn toolbar(
        &self,
        theme: &Theme,
        list: &ConflictList,
        entry: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &theme.colours;
        let key = list.entries[entry].item.key.trim_end_matches('*');
        let (folder, file) = key.rsplit_once('/').map_or(("", key), |(f, n)| (f, n));
        let place = put(&say!("{} of {}", self.chosen + 1, self.listed.len()));
        let looks =
            [say!("Survey"), say!("Wipe"), say!("Difference")].map(|s| SharedString::from(put(&s)));
        let look_at = self.look as usize;
        let sizes = [say!("Same size"), say!("True size")].map(|s| SharedString::from(put(&s)));
        let size_at = usize::from(self.size_shown(list, entry) == Size::True);
        let zooms =
            [say!("Fit"), say!("1×"), say!("2×"), say!("4×")].map(|s| SharedString::from(put(&s)));
        let zoom_at = ZOOMS
            .iter()
            .position(|z| *z == self.survey.zoom)
            .unwrap_or(0);
        let faint = self
            .survey
            .drawn
            .as_ref()
            .is_some_and(|d| d.raised.iter().flatten().any(Option::is_some));
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(theme::GAP_LARGE)
            .px(theme::GAP_LARGE)
            .py(theme::GAP)
            .border_b_1()
            .border_color(c.edge)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .overflow_hidden()
                    .min_w(measure(window, theme, file, theme.body(), theme.semibold))
                    .child({
                        let folder: SharedString = format!("{folder}/").into();
                        crate::ui::widgets::watched(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis_start()
                                .sized_text(theme, theme.body())
                                .text_color(c.ink3),
                            folder.clone(),
                            folder,
                            true,
                        )
                    })
                    .child(
                        label(theme, theme.body(), c.ink, file.to_string())
                            .flex_none()
                            .font_weight(theme.semibold),
                    ),
            )
            .child(label(theme, theme.small(), c.ink2, place))
            .when(faint, |d| {
                d.child(
                    Btn::new("conflicts-raise", put(&say!("Raise faint")))
                        .primary_if(self.survey.raise)
                        .tip(put(&say!(
                            "Shows faint versions more opaque; the files are not changed"
                        )))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.survey.raise = !view.survey.raise;
                            cx.notify();
                        })),
                )
            })
            .child(
                Choice::new("conflicts-look", looks.to_vec(), look_at)
                    .title(put(&say!("Compare")))
                    .on_pick(crate::ui::act(cx, |view: &mut Self, at: usize, _, cx| {
                        let looks = [
                            super::two::Look::Survey,
                            super::two::Look::Wipe,
                            super::two::Look::Difference,
                        ];
                        view.set_look(looks[at.min(2)], cx)
                    })),
            )
            .when(self.look == super::two::Look::Survey, |d| {
                d.child(
                    Choice::new("conflicts-size", sizes.to_vec(), size_at)
                        .title(put(&say!("Size")))
                        .on_pick(crate::ui::act(cx, |view: &mut Self, at: usize, _, cx| {
                            view.set_size([Size::Same, Size::True][at.min(1)], cx)
                        })),
                )
            })
            .when(self.look == super::two::Look::Survey, |d| {
                d.child(
                    Choice::new("conflicts-zoom", zooms.to_vec(), zoom_at)
                        .title(put(&say!("Zoom")))
                        .on_pick(crate::ui::act(cx, |view: &mut Self, at: usize, _, cx| {
                            view.set_zoom(ZOOMS[at.min(3)], cx)
                        })),
                )
            })
            .into_any_element()
    }

    /// Same when the versions' sizes differ, unless chosen.
    fn size_shown(&self, list: &ConflictList, entry: usize) -> Size {
        self.survey.size.unwrap_or(match list.sizes_differ(entry) {
            true => Size::Same,
            false => Size::True,
        })
    }

    fn board(
        &self,
        theme: &Theme,
        list: &ConflictList,
        entry: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &theme.colours;
        let members = &list.entries[entry].item.members;
        let owners = Self::columns(list, entry);
        let gap = theme::GAP_LARGE;
        let caption = super::caption::height(theme);
        self.caption_height.set(caption);
        let room = self.survey.room.get();
        let side_names: Vec<String> = match members.len() {
            1 => Vec::new(),
            _ => members
                .iter()
                .map(|&t| super::caption::side_of(&list.textures[t].texture.name))
                .collect(),
        };
        let names_width = side_names
            .iter()
            .map(|n| measure(window, theme, n, theme.small(), FontWeight::NORMAL))
            .fold(px(0.), Pixels::max);
        let inner = size(
            (room.size.width - gap * 2. - names_width).max(px(1.)),
            (room.size.height - gap * 2.).max(px(1.)),
        );
        let (columns, side) = match members.len() {
            1 => wrapped(owners.len(), inner, caption, gap),
            rows => (
                owners.len(),
                fitted(owners.len(), rows, inner, caption, gap, true),
            ),
        };
        let cells: Vec<Cell_> = members
            .iter()
            .enumerate()
            .flat_map(|(member, &t)| {
                let versions = &list.textures[t].texture.versions;
                owners.iter().map(move |&owner| Cell_ {
                    member,
                    owner,
                    version: versions.iter().position(|v| v.owner == owner),
                })
            })
            .collect();
        let largest = cells
            .iter()
            .filter_map(|cell| {
                let t = members[cell.member];
                list.textures[t]
                    .pixels
                    .get(cell.version?)
                    .copied()
                    .flatten()
            })
            .fold((1, 1), |(w, h), (pw, ph)| (w.max(pw), h.max(ph)));
        let size_shown = self.size_shown(list, entry);
        self.survey.placed.borrow_mut().clear();
        let used = side * columns as f32 + gap * columns.saturating_sub(1) as f32;
        let spare = ((inner.width - used) / 2.).max(px(0.));
        let origin = room.origin + point(gap + names_width + spare, gap);
        let mut tiles = Vec::new();
        for (at, cell) in cells.iter().enumerate() {
            let (row, column) = match members.len() {
                1 => (at / columns.max(1), at % columns.max(1)),
                _ => (
                    cell.member,
                    owners.iter().position(|o| *o == cell.owner).unwrap_or(0),
                ),
            };
            let caption_above = members.len() > 1;
            let top = match caption_above {
                true => caption + (side + gap) * row as f32,
                false => (side + caption + gap) * row as f32,
            };
            let left = (side + gap) * column as f32;
            let tile_origin = origin + point(left, top);
            tiles.push(self.tile(
                theme,
                list,
                entry,
                *cell,
                (tile_origin, side),
                (largest, size_shown),
                cx,
            ));
            let show_caption = !caption_above || cell.member == 0;
            if show_caption {
                let caption_top = match caption_above {
                    true => origin.y,
                    false => tile_origin.y + side,
                };
                tiles.push(super::caption::caption(
                    theme,
                    list,
                    entry,
                    *cell,
                    self.survey.drawn.as_deref(),
                    point(tile_origin.x - room.origin.x, caption_top - room.origin.y),
                    side,
                ));
            }
        }
        let names = side_names.into_iter().enumerate().map(|(row, name)| {
            let top = gap + caption + (side + gap) * row as f32 + side / 2.;
            div()
                .absolute()
                .left(spare + gap / 2.)
                .top(top - theme.line(theme.small()) / 2.)
                .child(label(theme, theme.small(), c.ink2, name))
                .into_any_element()
        });
        let (room_cell, me) = (self.survey.room.clone(), cx.entity_id());
        let measured = canvas(
            move |bounds, _, cx| {
                if room_cell.replace(bounds) != bounds {
                    crate::ui::redraw_after(me, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        div()
            .id("conflicts-board")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(c.well)
            .child(measured)
            .children(tiles)
            .children(names)
            .on_mouse_move(
                cx.listener(|view, event: &MouseMoveEvent, _, cx| view.point_at(event, cx)),
            )
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if !hovered {
                    view.pointer_left(cx)
                }
            }))
            .when(self.survey.zoom > 0., |d| {
                d.cursor_grab()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, event: &gpui::MouseDownEvent, _, _| {
                            view.survey.dragged = Some((event.position, view.survey.pan));
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|view, _, _, _| view.survey.dragged = None),
                    )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn tile(
        &self,
        theme: &Theme,
        list: &ConflictList,
        entry: usize,
        cell: Cell_,
        (origin, side): (Point<Pixels>, Pixels),
        (largest, shown_as): ((u32, u32), Size),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &theme.colours;
        let room = self.survey.room.get().origin;
        let local = origin - room;
        let t = list.entries[entry].item.members[cell.member];
        let texture = &list.textures[t];
        let tile = div()
            .absolute()
            .left(local.x)
            .top(local.y)
            .size(side)
            .overflow_hidden();
        let Some(version) = cell.version else {
            return tile
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(c.line)
                .child(label(theme, theme.small(), c.ink3, put(&say!("Missing"))))
                .into_any_element();
        };
        let in_use = texture.texture.in_use == version;
        let focused = self.survey.focus == version;
        let pixels = texture.pixels.get(version).copied().flatten();
        let file = self.survey.drawn.as_ref().and_then(|d| {
            let raised = d
                .raised
                .get(cell.member)?
                .get(version)?
                .clone()
                .filter(|_| self.survey.raise);
            raised.or_else(|| d.files.get(cell.member)?.get(version)?.clone())
        });
        let shown =
            pixels.map(|(w, h)| shown_size((w, h), largest, shown_as, self.survey.zoom, side));
        let placed = shown.map(|shown| {
            let at = |free: Pixels, share: f32| match free >= px(0.) {
                true => free / 2.,
                false => free * share,
            };
            let offset = point(
                at(side - shown.width, self.survey.pan.x),
                at(side - shown.height, self.survey.pan.y),
            );
            Bounds::new(offset, shown)
        });
        if let Some(placed) = placed {
            self.survey.placed.borrow_mut().push(Placed {
                picture: Bounds::new(origin + placed.origin, placed.size),
                member: cell.member,
                version,
            });
        }
        let key = format!("{}:{}", list.entries[entry].item.key, self.survey.raise);
        let pictures = self.survey.pictures.of(&key, cx);
        let crosshair = self.survey.pointer.zip(placed).map(|(at, placed)| {
            let x = placed.origin.x + placed.size.width * at.x;
            let y = placed.origin.y + placed.size.height * at.y;
            let line = with_alpha(c.ink, 0.6);
            [
                div()
                    .absolute()
                    .left(x)
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .bg(line),
                div()
                    .absolute()
                    .top(y)
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .bg(line),
            ]
        });
        tile.id((
            "conflict-tile",
            cell.member * versions_count(list, entry) + version,
        ))
        .cursor_pointer()
        .on_click(cx.listener(move |view, _, _, cx| view.focus_version(version, cx)))
        .rounded(theme::GAP_HAIR)
        .when_some(placed.zip(file), |d, (placed, file)| {
            let place = |e: gpui::Div| {
                e.absolute()
                    .left(placed.origin.x)
                    .top(placed.origin.y)
                    .w(placed.size.width)
                    .h(placed.size.height)
            };
            d.child(place(div()).child(checker(theme).size_full()))
                .child(
                    place(div()).child(
                        pictures
                            .img(PathBuf::from(&file))
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    ),
                )
        })
        .when(placed.is_none(), |d| {
            d.flex().items_center().justify_center().child(label(
                theme,
                theme.small(),
                c.ink3,
                put(&say!("Cannot be shown")),
            ))
        })
        .children(crosshair.into_iter().flatten())
        .when(focused, |d| d.border_1().border_color(c.focus))
        .when(in_use, |d| d.children(crop_marks(theme, side)))
        .into_any_element()
    }
}

fn versions_count(list: &ConflictList, entry: usize) -> usize {
    let members = list.entries[entry].item.members.iter();
    members
        .map(|&t| list.textures[t].texture.versions.len())
        .max()
        .unwrap_or(1)
}

fn with_alpha(colour: gpui::Hsla, alpha: f32) -> gpui::Hsla {
    gpui::Hsla { a: alpha, ..colour }
}

/// Gold corners: the version the game uses.
fn crop_marks(theme: &Theme, side: Pixels) -> Vec<gpui::Div> {
    let (gold, arm, weight) = (
        theme.colours.brand,
        (side / 6.).min(theme.sized(18.)),
        px(2.),
    );
    let corner = |left: bool, top: bool| {
        let place = |d: gpui::Div| {
            let d = if left { d.left_0() } else { d.right_0() };
            if top { d.top_0() } else { d.bottom_0() }
        };
        [
            place(div().absolute().w(arm).h(weight).bg(gold)),
            place(div().absolute().w(weight).h(arm).bg(gold)),
        ]
    };
    [(true, true), (false, true), (true, false), (false, false)]
        .into_iter()
        .flat_map(|(l, t)| corner(l, t))
        .collect()
}

fn checker(theme: &Theme) -> gpui::Canvas<()> {
    let (dark, light, step) = (theme.colours.ctl, theme.colours.seg, theme.sized(8.));
    canvas(
        |_, _, _| (),
        move |area: Bounds<Pixels>, _, window, _| {
            window.paint_quad(fill(area, dark));
            let across = (area.size.width / step).ceil() as usize;
            let down = (area.size.height / step).ceil() as usize;
            for row in 0..down {
                for column in (row % 2..across).step_by(2) {
                    let corner = point(
                        area.left() + step * column as f32,
                        area.top() + step * row as f32,
                    );
                    let square = size(
                        step.min(area.right() - corner.x),
                        step.min(area.bottom() - corner.y),
                    );
                    window.paint_quad(fill(Bounds::new(corner, square), light));
                }
            }
        },
    )
}

/// The size a version is drawn at in a place `side` wide.
fn shown_size(
    (width, height): (u32, u32),
    (largest_w, largest_h): (u32, u32),
    shown_as: Size,
    zoom: f32,
    side: Pixels,
) -> gpui::Size<Pixels> {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let long = w.max(h);
    let scale = match (shown_as, zoom > 0.) {
        (Size::Same, false) => f32::from(side) / long,
        (Size::True, false) => f32::from(side) / largest_w.max(largest_h).max(1) as f32,
        (Size::Same, true) => zoom * largest_w.max(largest_h) as f32 / long,
        (Size::True, true) => zoom,
    };
    size(px(w * scale), px(h * scale))
}

/// The side of each place, `columns` by `rows` with a caption under or above each row.
fn fitted(
    columns: usize,
    rows: usize,
    room: gpui::Size<Pixels>,
    caption: Pixels,
    gap: Pixels,
    above: bool,
) -> Pixels {
    let (columns, rows) = (columns.max(1) as f32, rows.max(1) as f32);
    let across = (room.width - gap * (columns - 1.)) / columns;
    let captions = if above { caption } else { caption * rows };
    let down = (room.height - gap * (rows - 1.) - captions) / rows;
    across.min(down).max(px(1.))
}

/// The columns that draw `count` versions largest, and the side each gets.
fn wrapped(
    count: usize,
    room: gpui::Size<Pixels>,
    caption: Pixels,
    gap: Pixels,
) -> (usize, Pixels) {
    (1..=count.max(1))
        .map(|columns| {
            let rows = count.max(1).div_ceil(columns);
            (columns, fitted(columns, rows, room, caption, gap, false))
        })
        .fold(
            (1, px(0.)),
            |best, next| if next.1 > best.1 { next } else { best },
        )
}
