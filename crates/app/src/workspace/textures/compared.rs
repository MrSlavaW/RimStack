use rimstack_core::base::sentence::Sentence;
use rimstack_core::mods::hidden;
use rimstack_core::mods::library::ModId;
use rimstack_core::rimworld::gametextures::Packed;
use rimstack_core::said;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize, Clone, PartialEq)]
pub struct Side {
    pub id: ModId,
    pub name: String,
}

#[derive(Serialize, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shared {
    pub name: String,
    pub file: String,
    pub at: usize,
    #[serde(skip)]
    pub earlier: PathBuf,
    #[serde(skip)]
    pub later: PathBuf,
    /// On disk: a hidden one under its renamed name.
    pub earlier_shown: String,
    pub later_shown: String,
    pub earlier_bytes: u64,
    pub later_bytes: u64,
    pub keeps_earlier: bool,
    pub your_choice: bool,
    pub used: Sentence,
    /// The earlier one is in the game's own pack: `App::unpack` writes what is shown of it.
    #[serde(skip)]
    pub packed: Option<Packed>,
}

/// One side's version of a texture.
pub(super) struct Held {
    pub file: PathBuf,
    pub hidden: bool,
    pub shown: String,
    pub bytes: u64,
}

impl Held {
    pub(super) fn of((file, hidden): (PathBuf, bool)) -> Self {
        let shown = match hidden {
            true => format!("{}{}", file.to_string_lossy(), hidden::SUFFIX),
            false => file.to_string_lossy().into_owned(),
        };
        Self {
            bytes: std::fs::metadata(&shown).map_or(0, |m| m.len()),
            file,
            hidden,
            shown,
        }
    }
}

#[derive(Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub earlier: Side,
    pub later: Side,
    #[serde(skip)]
    pub later_folder: PathBuf,
    #[serde(skip)]
    pub textures: Vec<Shared>,
    pub total: usize,
    pub kept_earlier: usize,
    pub yours: usize,
}

impl Comparison {
    pub(super) fn of(
        [earlier, later]: [Side; 2],
        later_folder: PathBuf,
        both: impl Iterator<Item = (String, Held, Held, Option<Packed>)>,
    ) -> Self {
        let textures: Vec<Shared> = both
            .enumerate()
            .map(|(at, (name, one, other, packed))| {
                let keeps_earlier = other.hidden && !one.hidden;
                let your_choice = one.hidden || other.hidden;
                let user = match keeps_earlier {
                    true => &earlier.name,
                    false => &later.name,
                };
                Shared {
                    file: name.rsplit('/').next().unwrap_or(&name).to_string(),
                    name,
                    at,
                    earlier: one.file,
                    later: other.file,
                    earlier_bytes: one.bytes,
                    later_bytes: other.bytes,
                    earlier_shown: one.shown,
                    later_shown: other.shown,
                    keeps_earlier,
                    your_choice,
                    used: match your_choice {
                        true => said!("{}, chosen", user),
                        false => Sentence::Plain(user.clone()),
                    },
                    packed,
                }
            })
            .collect();
        Comparison {
            earlier,
            later,
            later_folder,
            total: textures.len(),
            kept_earlier: textures.iter().filter(|t| t.keeps_earlier).count(),
            yours: textures.iter().filter(|t| t.your_choice).count(),
            textures,
        }
    }

    pub fn named(&self, filter: &str) -> Vec<&Shared> {
        let filter = filter.trim().to_lowercase();
        self.textures
            .iter()
            .filter(|t| t.name.to_lowercase().contains(&filter))
            .collect()
    }
}
