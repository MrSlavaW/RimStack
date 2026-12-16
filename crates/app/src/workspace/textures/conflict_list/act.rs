use super::ConflictList;
use crate::App;
use rimstack_core::base::error::Error;
use rimstack_core::kept::reviews::{Review, Reviews};
use rimstack_core::mods::hidden::{self, Hidden};
use rimstack_core::mods::versions::{self, Change, Refused};
use rimstack_core::{said, say, say_n};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// What one action changed, to put back exactly that.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Undo {
    /// Textures by their PNG's name.
    hide: Vec<PathBuf>,
    show: Vec<PathBuf>,
    reviews: Vec<(String, Option<Review>)>,
}

/// A choice for one entry, before anything is renamed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    pub entry: usize,
    pub change: Change,
    pub owner: String,
    /// By member texture, the version chosen.
    chosen: Vec<(usize, usize)>,
}

/// `Hidden` takes a texture by its PNG's name and sets its DDS aside with it.
fn pngs(files: &[PathBuf]) -> Vec<PathBuf> {
    let unique: BTreeSet<PathBuf> = files.iter().map(|f| hidden::as_png(f)).collect();
    unique.into_iter().collect()
}

impl Undo {
    fn to_kept(&self) -> String {
        let text = |files: &[PathBuf]| -> Vec<String> {
            files
                .iter()
                .map(|f| f.to_string_lossy().into_owned())
                .collect()
        };
        json!({"hide": text(&self.hide), "show": text(&self.show)}).to_string()
    }

    /// The files alone: a review from the history is left as it is now.
    pub fn from_kept(kept: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(kept).ok()?;
        let files = |key: &str| -> Option<Vec<PathBuf>> {
            let listed = value.get(key)?.as_array()?;
            listed
                .iter()
                .map(|f| Some(PathBuf::from(f.as_str()?)))
                .collect()
        };
        Some(Undo {
            hide: files("hide")?,
            show: files("show")?,
            reviews: Vec::new(),
        })
    }
}

impl App {
    /// Every texture of the entry, or the one `only` names by its place in `list.textures`.
    fn plan_use(
        &self,
        list: &ConflictList,
        entry: usize,
        owner: &str,
        only: Option<usize>,
    ) -> Result<Planned, Error> {
        let item = &list.entries[entry].item;
        let mut planned = Planned {
            entry,
            change: Change::default(),
            owner: owner.to_string(),
            chosen: Vec::new(),
        };
        for &t in item
            .members
            .iter()
            .filter(|&&t| only.is_none_or(|o| o == t))
        {
            let texture = &list.textures[t].texture;
            let versions = &texture.versions;
            let Some(at) = versions
                .iter()
                .position(|v| list.owner(v.owner).key == owner)
            else {
                continue;
            };
            match versions::to_use(texture, at) {
                Ok(change) => {
                    planned.change.hide.extend(change.hide);
                    planned.change.show.extend(change.show);
                    planned.chosen.push((t, at));
                }
                Err(Refused::Packed(packed)) => {
                    let name = &list.owner(packed).name;
                    return Err(Error::refused(said!(
                        "{} includes this texture in its archive. Move the mod earlier to override it.",
                        name
                    )));
                }
            }
        }
        Ok(planned)
    }

    pub fn use_version(
        &self,
        list: &ConflictList,
        entry: usize,
        owner: &str,
    ) -> Result<Undo, Error> {
        self.use_in(list, entry, owner, None)
    }

    /// One texture of the entry's set, by its place in `list.textures`: the others stay as they
    /// are.
    pub fn use_one(
        &self,
        list: &ConflictList,
        entry: usize,
        texture: usize,
        owner: &str,
    ) -> Result<Undo, Error> {
        self.use_in(list, entry, owner, Some(texture))
    }

    fn use_in(
        &self,
        list: &ConflictList,
        entry: usize,
        owner: &str,
        only: Option<usize>,
    ) -> Result<Undo, Error> {
        let planned = self.plan_use(list, entry, owner, only)?;
        let undo = self.apply(list, std::slice::from_ref(&planned))?;
        let texture = match only {
            Some(t) => &list.textures[t].texture.name,
            None => &list.entries[entry].item.key,
        };
        let name = list
            .owners
            .iter()
            .find(|o| o.key == owner)
            .map_or(&list.game.name, |o| &o.name);
        self.note(
            say!("Used {} for texture {}", name, texture),
            self.revert_of(&undo),
        );
        Ok(undo)
    }

    /// Every entry where `loser`'s version is in use and `winner` has one.
    pub fn preference(&self, list: &ConflictList, winner: &str, loser: &str) -> Vec<Planned> {
        (0..list.entries.len())
            .filter(|&entry| {
                list.entries[entry].item.members.iter().any(|&t| {
                    let texture = &list.textures[t].texture;
                    let used = &texture.versions[texture.in_use];
                    let has = |key: &str| {
                        texture
                            .versions
                            .iter()
                            .any(|v| list.owner(v.owner).key == key)
                    };
                    list.owner(used.owner).key == loser && has(winner)
                })
            })
            .filter_map(|entry| self.plan_use(list, entry, winner, None).ok())
            .collect()
    }

    pub fn prefer(&self, list: &ConflictList, planned: &[Planned]) -> Result<Undo, Error> {
        let undo = self.apply(list, planned)?;
        if let Some(first) = planned.first() {
            let name = list
                .owners
                .iter()
                .find(|o| o.key == first.owner)
                .map_or("", |o| o.name.as_str());
            let said = say_n!(
                planned.len(),
                "{} texture now uses the version from {}",
                "{} textures now use the versions from {}",
                name
            );
            self.note(said, self.revert_of(&undo));
        }
        Ok(undo)
    }

    fn revert_of(&self, undo: &Undo) -> String {
        match undo.hide.is_empty() && undo.show.is_empty() {
            true => String::new(),
            false => format!("textures {}", undo.to_kept()),
        }
    }

    fn apply(&self, list: &ConflictList, planned: &[Planned]) -> Result<Undo, Error> {
        let file = self.hidden_file();
        let mut hidden = Hidden::read(&file);
        let mut undo = Undo::default();
        let show: Vec<PathBuf> = planned.iter().flat_map(|p| p.change.show.clone()).collect();
        let hide: Vec<PathBuf> = planned.iter().flat_map(|p| p.change.hide.clone()).collect();
        let mut done = Ok(());
        for png in pngs(&show) {
            done = hidden.unhide(&png);
            if done.is_err() {
                break;
            }
            undo.hide.push(png);
        }
        if done.is_ok() {
            for png in pngs(&hide) {
                match hidden.hide(&png) {
                    Ok(0) => {}
                    Ok(_) => undo.show.push(png),
                    Err(problem) => {
                        done = Err(problem);
                        break;
                    }
                }
            }
        }
        if let Err(problem) = done {
            let _ = self.put_back(&mut hidden, &undo);
            let written = hidden.write(&file);
            self.textures_changed();
            return Err(written.err().unwrap_or(problem));
        }
        hidden.write(&file)?;
        let reviews_file = self.reviews_file();
        let mut reviews = Reviews::read(&reviews_file);
        for planned in planned {
            let item = &list.entries[planned.entry].item;
            let chosen = |t: usize| {
                planned
                    .chosen
                    .iter()
                    .find(|(m, _)| *m == t)
                    .map(|(_, v)| *v)
            };
            let review = Review {
                fingerprint: list.fingerprint(item, &chosen),
                chose: planned.owner.clone(),
                at: crate::workspace::now_secs(),
            };
            let was = reviews.mark(&item.key, review);
            undo.reviews.push((item.key.clone(), was));
        }
        reviews.write(&reviews_file)?;
        self.textures_changed();
        Ok(undo)
    }

    fn put_back(&self, hidden: &mut Hidden, undo: &Undo) -> Result<(), Error> {
        for png in &undo.show {
            hidden.unhide(png)?;
        }
        for png in &undo.hide {
            hidden.hide(png)?;
        }
        Ok(())
    }

    /// Marks each entry reviewed with the version in use, renaming nothing: what the view shows
    /// of them changes in place, with the reviews given back by entry.
    pub fn keep_current(
        &self,
        list: &ConflictList,
        entries: &[usize],
    ) -> Result<(Undo, Vec<Review>), Error> {
        let in_use = |t: usize| {
            let texture = &list.textures[t].texture;
            list.owner(texture.versions[texture.in_use].owner)
                .key
                .clone()
        };
        let file = self.reviews_file();
        let mut reviews = Reviews::read(&file);
        let mut undo = Undo::default();
        let mut marked = Vec::new();
        for &entry in entries {
            let item = &list.entries[entry].item;
            let review = Review {
                fingerprint: list.fingerprint(item, &|_| None),
                chose: item.members.first().map(|&t| in_use(t)).unwrap_or_default(),
                at: crate::workspace::now_secs(),
            };
            let was = reviews.mark(&item.key, review.clone());
            undo.reviews.push((item.key.clone(), was));
            marked.push(review);
        }
        reviews.write(&file)?;
        Ok((undo, marked))
    }

    /// Marks each entry not reviewed, renaming nothing.
    pub fn forget_reviews(&self, list: &ConflictList, entries: &[usize]) -> Result<Undo, Error> {
        let file = self.reviews_file();
        let mut reviews = Reviews::read(&file);
        let mut undo = Undo::default();
        for &entry in entries {
            let key = &list.entries[entry].item.key;
            if let Some(was) = reviews.forget(key) {
                undo.reviews.push((key.clone(), Some(was)));
            }
        }
        reviews.write(&file)?;
        Ok(undo)
    }

    pub fn undo_textures(&self, undo: &Undo) -> Result<(), Error> {
        if !undo.hide.is_empty() || !undo.show.is_empty() {
            let file = self.hidden_file();
            let mut hidden = Hidden::read(&file);
            let done = self.put_back(&mut hidden, undo);
            let written = hidden.write(&file);
            self.textures_changed();
            done.and(written)?;
        }
        if !undo.reviews.is_empty() {
            let file = self.reviews_file();
            let mut reviews = Reviews::read(&file);
            for (key, was) in undo.reviews.iter().rev() {
                reviews.restore(key, was.clone());
            }
            reviews.write(&file)?;
        }
        Ok(())
    }

    pub fn undo_kept_textures(&self, kept: &str) -> Result<(), Error> {
        let undo = Undo::from_kept(kept)
            .ok_or_else(|| Error::format(format!("not a texture choice kept: {kept}")))?;
        self.undo_textures(&undo)
    }

    /// Files Steam put back, by their own names: how many were set aside again.
    pub fn set_aside_again(&self, files: &[PathBuf]) -> Result<usize, Error> {
        let file = self.hidden_file();
        let mut hidden = Hidden::read(&file);
        let mut done = 0;
        let mut result = Ok(());
        for png in pngs(files) {
            result = hidden.hide_again(&png);
            if result.is_err() {
                break;
            }
            done += 1;
        }
        let written = hidden.write(&file);
        self.textures_changed();
        result.and(written).map(|()| done)
    }
}
