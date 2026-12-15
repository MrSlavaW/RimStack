use super::*;
use crate::workspace::tests::installed;
use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

type Files<'a> = &'a [(&'a str, &'a [u8])];

/// Each mod by its folder under the game's `Mods`, active in the order given after the game.
fn mods_sharing(tmp: &tempfile::TempDir, app: &App, mods: &[(&str, Files<'_>)]) {
    add(tmp, mods);
    app.rescan();
    let mut ids = vec!["ludeon.rimworld".to_string()];
    ids.extend(mods.iter().map(|(folder, _)| format!("ann.{folder}")));
    app.session().record(ids);
}

fn add(tmp: &tempfile::TempDir, mods: &[(&str, Files<'_>)]) {
    let root = tmp.path().join("game/Mods");
    for (folder, files) in mods {
        let about = root.join(folder).join("About");
        fs::create_dir_all(&about).unwrap();
        let xml = format!(
            "<ModMetaData><packageId>Ann.{folder}</packageId><name>Mod {folder}</name></ModMetaData>"
        );
        fs::write(about.join("About.xml"), xml).unwrap();
        for (file, bytes) in *files {
            let at = root.join(folder).join(file);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, bytes).unwrap();
        }
    }
}

fn file(tmp: &tempfile::TempDir, folder: &str, name: &str) -> std::path::PathBuf {
    tmp.path().join("game/Mods").join(folder).join(name)
}

const ROCK: &str = "Textures/Things/rock.png";

fn three_rocks(tmp: &tempfile::TempDir, app: &App) {
    mods_sharing(
        tmp,
        app,
        &[
            ("a", &[(ROCK, b"rock a")]),
            ("b", &[(ROCK, b"rock b")]),
            ("c", &[(ROCK, b"rock c")]),
        ],
    );
}

fn gathered(app: &App) -> ConflictList {
    app.texture_conflicts(Mode::Mods).unwrap()
}

#[test]
fn three_mods_sharing_a_texture_are_one_entry_with_three_versions() {
    let (tmp, app) = installed();
    three_rocks(&tmp, &app);
    let list = gathered(&app);
    assert_eq!(list.entries.len(), 1);
    assert_eq!(list.entries[0].item.key, "things/rock");
    assert_eq!(list.entries[0].state, State::New);
    let shown = &list.textures[0];
    assert_eq!(shown.texture.versions.len(), 3);
    assert_eq!(shown.texture.in_use, 2);
    let names: Vec<&str> = shown
        .texture
        .versions
        .iter()
        .map(|v| list.owner(v.owner).name.as_str())
        .collect();
    assert_eq!(names, ["Mod a", "Mod b", "Mod c"]);
    assert_eq!(list.owner(shown.texture.versions[0].owner).key, "ann.a");
    assert_eq!((list.reviewed, list.overrides), (0, 0));
    assert_eq!(list.mods.len(), 3);
    assert_eq!((list.mods[0].shared, list.mods[0].hidden), (1, 0));
}

#[test]
fn using_a_middle_version_sets_aside_only_later_ones_and_undo_restores_them() {
    let (tmp, app) = installed();
    three_rocks(&tmp, &app);
    let undo = app.use_version(&gathered(&app), 0, "ann.b").unwrap();
    assert!(file(&tmp, "a", ROCK).is_file() && file(&tmp, "b", ROCK).is_file());
    assert!(!file(&tmp, "c", ROCK).exists());
    let after = gathered(&app);
    assert_eq!(after.textures[0].texture.in_use, 1);
    assert_eq!(after.entries[0].state, State::Reviewed);
    assert!(after.entries[0].overridden);
    assert_eq!((after.reviewed, after.overrides), (1, 1));

    app.undo_textures(&undo).unwrap();
    assert!(file(&tmp, "c", ROCK).is_file());
    let back = gathered(&app);
    assert_eq!(back.entries[0].state, State::New);
    assert_eq!(back.textures[0].texture.in_use, 2);
}

#[test]
fn keep_current_renames_nothing_and_marks_reviewed() {
    let (tmp, app) = installed();
    three_rocks(&tmp, &app);
    let list = gathered(&app);
    let (undo, state) = app.keep_current(&list, 0).unwrap();
    assert_eq!(state, State::Reviewed);
    assert!(file(&tmp, "c", ROCK).is_file());
    assert_eq!(gathered(&app).entries[0].state, State::Reviewed);
    app.undo_textures(&undo).unwrap();
    assert_eq!(gathered(&app).entries[0].state, State::New);
}

#[test]
fn a_review_with_a_set_aside_version_stays_reviewed() {
    let (tmp, app) = installed();
    mods_sharing(
        &tmp,
        &app,
        &[("a", &[(ROCK, b"rock a")]), ("b", &[(ROCK, b"rock b")])],
    );
    app.use_version(&gathered(&app), 0, "ann.a").unwrap();
    assert_eq!(gathered(&app).entries[0].state, State::Reviewed);
    assert_eq!(gathered(&app).entries[0].state, State::Reviewed);
}

fn rewritten(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    let later = SystemTime::now() + Duration::from_secs(3600);
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(later)
        .unwrap();
}

#[test]
fn a_review_survives_identical_files_rewritten() {
    let (tmp, app) = installed();
    three_rocks(&tmp, &app);
    app.keep_current(&gathered(&app), 0).unwrap();
    rewritten(&file(&tmp, "b", ROCK), b"rock b");
    assert_eq!(gathered(&app).entries[0].state, State::Reviewed);
}

#[test]
fn a_changed_file_flags_its_review() {
    let (tmp, app) = installed();
    three_rocks(&tmp, &app);
    app.keep_current(&gathered(&app), 0).unwrap();
    rewritten(&file(&tmp, "b", ROCK), b"rock b, redrawn");
    assert!(matches!(gathered(&app).entries[0].state, State::Changed(_)));
}

#[test]
fn a_new_mod_loading_later_flags_the_review() {
    let (tmp, app) = installed();
    three_rocks(&tmp, &app);
    app.keep_current(&gathered(&app), 0).unwrap();
    mods_sharing(
        &tmp,
        &app,
        &[
            ("a", &[(ROCK, b"rock a")]),
            ("b", &[(ROCK, b"rock b")]),
            ("c", &[(ROCK, b"rock c")]),
            ("d", &[(ROCK, b"rock d")]),
        ],
    );
    assert!(matches!(gathered(&app).entries[0].state, State::Changed(_)));
}

#[test]
fn preferring_a_mod_lists_every_change_before_renaming() {
    let (tmp, app) = installed();
    let wall = "Textures/Things/wall.png";
    mods_sharing(
        &tmp,
        &app,
        &[
            ("a", &[(ROCK, b"rock a"), (wall, b"wall a")]),
            ("b", &[(ROCK, b"rock b"), (wall, b"wall b")]),
        ],
    );
    let list = gathered(&app);
    let planned = app.preference(&list, "ann.a", "ann.b");
    assert_eq!(planned.len(), 2);
    assert_eq!(planned[0].change.hide, [file(&tmp, "b", ROCK)]);
    assert!(
        file(&tmp, "b", ROCK).is_file(),
        "nothing is renamed before it is asked"
    );
    let undo = app.prefer(&list, &planned).unwrap();
    assert!(!file(&tmp, "b", ROCK).exists() && !file(&tmp, "b", wall).exists());
    assert_eq!(gathered(&app).overrides, 2);
    app.undo_textures(&undo).unwrap();
    assert!(file(&tmp, "b", ROCK).is_file() && file(&tmp, "b", wall).is_file());
}

#[test]
fn files_steam_put_back_are_counted_and_set_aside_again() {
    let (tmp, app) = installed();
    three_rocks(&tmp, &app);
    app.use_version(&gathered(&app), 0, "ann.a").unwrap();
    fs::write(file(&tmp, "c", ROCK), b"rock c, again").unwrap();
    let list = gathered(&app);
    assert_eq!(list.brought_back, [file(&tmp, "c", ROCK)]);
    assert_eq!(list.brought_back_mods, 1);
    assert_eq!(app.set_aside_again(&list.brought_back).unwrap(), 1);
    assert!(!file(&tmp, "c", ROCK).exists());
    assert!(gathered(&app).brought_back.is_empty());
}

#[test]
fn identical_files_say_which_they_repeat() {
    let (tmp, app) = installed();
    mods_sharing(
        &tmp,
        &app,
        &[
            ("a", &[(ROCK, b"same")]),
            ("b", &[(ROCK, b"other")]),
            ("c", &[(ROCK, b"same")]),
        ],
    );
    assert_eq!(gathered(&app).textures[0].same_as, [None, None, Some(0)]);
}

#[test]
fn sides_of_a_set_are_one_entry() {
    let (tmp, app) = installed();
    let (north, south) = ("Textures/Dog_north.png", "Textures/Dog_south.png");
    mods_sharing(
        &tmp,
        &app,
        &[
            ("a", &[(north, b"n a"), (south, b"s a")]),
            ("b", &[(north, b"n b"), (south, b"s b")]),
        ],
    );
    let list = gathered(&app);
    assert_eq!(list.entries.len(), 1);
    assert_eq!(list.entries[0].item.key, "dog*");
    app.use_version(&list, 0, "ann.a").unwrap();
    assert!(!file(&tmp, "b", north).exists() && !file(&tmp, "b", south).exists());
}

#[test]
fn the_history_puts_back_exactly_one_choice() {
    let (tmp, app) = installed();
    let wall = "Textures/Things/wall.png";
    mods_sharing(
        &tmp,
        &app,
        &[
            ("a", &[(ROCK, b"rock a"), (wall, b"wall a")]),
            ("b", &[(ROCK, b"rock b"), (wall, b"wall b")]),
        ],
    );
    app.use_version(&gathered(&app), 0, "ann.a").unwrap();
    app.use_version(&gathered(&app), 1, "ann.a").unwrap();
    app.settle_writes();
    let history = app.history();
    assert_eq!(
        history[0].said.to_string(),
        "Used Mod a's version of things/wall"
    );
    app.undo_kept_textures(&history[1].undo).unwrap();
    assert!(file(&tmp, "b", ROCK).is_file());
    assert!(!file(&tmp, "b", wall).exists());
}
