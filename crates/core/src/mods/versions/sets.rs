//! The game finds a directional graphic's sides as `<path>_north` to `_west` and their masks
//! with an `m` after (`Graphic_Multi`), a single graphic's mask as `<path>_m`
//! (`Graphic_Single.MaskSuffix`): these are chosen together.

use super::Texture;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The base with `*` after for a set, so it never equals a lone texture of that name.
    pub key: String,
    /// Into the textures given, in name order.
    pub members: Vec<usize>,
}

const SIDES: [&str; 4] = ["_north", "_east", "_south", "_west"];

fn base_of(name: &str) -> Option<&str> {
    let unmasked = name.strip_suffix('m').unwrap_or(name);
    SIDES
        .iter()
        .find_map(|side| unmasked.strip_suffix(side))
        .or_else(|| name.strip_suffix("_m"))
        .filter(|base| !base.is_empty() && !base.ends_with('/'))
}

pub fn sets(textures: &[Texture]) -> Vec<Item> {
    let mut by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (at, texture) in textures.iter().enumerate() {
        let key = match base_of(&texture.name) {
            Some(base) => format!("{base}*"),
            None => texture.name.clone(),
        };
        by_key.entry(key).or_default().push(at);
    }
    by_key
        .into_iter()
        .map(|(key, members)| Item { key, members })
        .collect()
}
