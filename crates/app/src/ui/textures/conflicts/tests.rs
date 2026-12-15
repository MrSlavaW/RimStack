use super::{ConflictsView, Narrow};
use crate::ui::shell::Shell;
use crate::ui::textures::{Pane, Textures};
use crate::ui::theme::Theme;
use crate::ui::{Options, install};
use crate::workspace::textures::conflict_list::Mode;
use gpui::{AppContext, Entity, HeadlessAppContext, Pixels, Size, WindowHandle, size};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) type Shape<'a> = &'a dyn Fn(&Theme) -> Size<Pixels>;

pub(crate) struct Opened {
    pub _tmp: tempfile::TempDir,
    pub cx: HeadlessAppContext,
    pub _shell: WindowHandle<Shell>,
    pub textures: Entity<Textures>,
    pub view: Entity<ConflictsView>,
}

pub(crate) fn first_window(_: &Theme) -> Size<Pixels> {
    size(crate::ui::WINDOW.0, crate::ui::WINDOW.1)
}

/// The made-up install with the conflicts of `made_up::with_conflicts`, on the Textures tab;
/// up to 1.6 when `old`.
pub(crate) fn opened(text_scale: f32, window: Shape<'_>, old: bool) -> Opened {
    let (tmp, app) = crate::ui::made_up::made_up();
    crate::ui::made_up::with_conflicts(tmp.path());
    if old {
        std::fs::write(tmp.path().join("fx/game/Version.txt"), "1.6.4871 rev600").unwrap();
    }
    crate::jobs::waiting_here(|| app.rescan());
    let text = crate::ui::made_up::text_system();
    let mut cx = HeadlessAppContext::with_asset_source(text, Arc::new(crate::ui::assets::Assets));
    let options = Options {
        section: crate::ui::section::Section::Textures,
        text_scale: Some(text_scale),
        ..Options::default()
    };
    cx.update(|cx| install(Arc::new(app), &options, cx));
    let shape = cx.update(|cx| window(cx.global::<Theme>()));
    let shell = cx
        .open_window(shape, |window, cx| {
            cx.new(|cx| Shell::new(&options, window, cx))
        })
        .unwrap();
    let textures = cx
        .update(|cx| {
            shell
                .read(cx)
                .map(|shell| shell.sections.made::<Textures>().unwrap())
        })
        .unwrap();
    let view = cx.update(|cx| textures.read(cx).conflicts.clone());
    let mut opened = Opened {
        _tmp: tmp,
        cx,
        _shell: shell,
        textures,
        view,
    };
    let textures = opened.textures.clone();
    settle(&mut opened.cx, move |cx| textures.read(cx).counted());
    if !old {
        read(&mut opened);
    }
    opened
}

pub(crate) fn read(opened: &mut Opened) {
    let view = opened.view.clone();
    settle(&mut opened.cx, move |cx| view.read(cx).list().is_some());
}

pub(crate) fn settle(cx: &mut HeadlessAppContext, done: impl Fn(&gpui::App) -> bool) {
    let started = Instant::now();
    while !cx.update(|cx| done(cx)) {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "it never settled"
        );
        crate::ui::made_up::step(cx);
    }
    cx.run_until_parked();
}

#[test]
fn the_textures_tab_opens_on_conflicts_from_1_7() {
    let mut opened = opened(1.0, &first_window, false);
    let pane = opened.cx.update(|cx| opened.textures.read(cx).pane());
    assert_eq!(pane, Pane::Conflicts);
    let entries = opened
        .cx
        .update(|cx| opened.view.read(cx).list().map(|l| l.entries.len()));
    assert_eq!(entries, Some(2));
}

#[test]
fn the_textures_tab_opens_on_files_up_to_1_6() {
    let mut opened = opened(1.0, &first_window, true);
    let pane = opened.cx.update(|cx| opened.textures.read(cx).pane());
    assert_eq!(pane, Pane::Files);
}

#[test]
fn compare_with_from_a_mod_opens_conflicts_narrowed_to_the_pair() {
    let mut opened = opened(1.0, &first_window, true);
    let ids = crate::jobs::waiting_here(|| {
        let app = opened.cx.update(|cx| crate::ui::app(cx));
        let loaded = app.library();
        let (library, _) = loaded.as_ref().as_ref().unwrap();
        let id = |folder: &str| library.ids().find(|(_, m)| m.folder == folder).unwrap().0;
        (id("fixture-035"), id("fixture-038"))
    });
    let to = crate::ui::navigate::Go::TextureConflicts(Mode::Mods, Narrow::Pair(ids.0, ids.1));
    opened.cx.update(|cx| crate::ui::navigate::go(to, cx));
    read(&mut opened);
    let (pane, narrow, shown) = opened.cx.update(|cx| {
        let view = opened.view.read(cx);
        (
            opened.textures.read(cx).pane(),
            view.narrow,
            view.listed().len(),
        )
    });
    assert_eq!(pane, Pane::Conflicts);
    assert_eq!(narrow, Narrow::Pair(ids.0, ids.1));
    assert_eq!(shown, 2, "the rocket and the dog");
}
