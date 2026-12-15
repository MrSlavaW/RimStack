use super::{Owner, Source, Texture};
use crate::mods::hidden;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Its version is in a pack, which RimStack never edits: it can only lose by load order.
    Packed(Owner),
}

/// Files by their own names: those to set aside, and those set aside to put back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    pub hide: Vec<PathBuf>,
    pub show: Vec<PathBuf>,
}

/// `chosen` loads: every version that would win over it is set aside, and it and those
/// before it are put back.
pub fn to_use(texture: &Texture, chosen: usize) -> Result<Change, Refused> {
    let mut change = Change::default();
    for (at, version) in texture.versions.iter().enumerate() {
        if at <= chosen {
            if version.hidden {
                change
                    .show
                    .extend(version.files.iter().filter_map(|f| hidden::original_of(f)));
            }
            continue;
        }
        if version.hidden {
            continue;
        }
        if version.owner == Owner::Game || matches!(version.source, Source::Pack(_)) {
            return Err(Refused::Packed(version.owner));
        }
        let loose = version
            .files
            .iter()
            .filter(|f| hidden::original_of(f).is_none());
        change.hide.extend(loose.cloned());
    }
    Ok(change)
}
