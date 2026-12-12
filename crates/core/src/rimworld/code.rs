use crate::rimworld::defs::{self, Asked};
use crate::rimworld::dotnet::{Assembly, Does, Method, Patch, Type};
use crate::rimworld::game::{Game, When, drawing};
use crate::rimworld::loadfolders;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Extending these says nothing about what a mod is for.
const MOD_ITSELF: [&str; 2] = ["Verse.Mod", "Verse.ModSettings"];

/// What the game's types that draw its world, not its interface, are named after.
const PICTURING: [&str; 10] = [
    "PawnRender",
    "Pawn_DrawTracker",
    "PawnTweener",
    "Graphic",
    "Fleck",
    "Mote",
    "Effecter",
    "SectionLayer",
    "MapDrawer",
    "JitterHandler",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aim {
    pub target: String,
    pub method: String,
    /// Empty for a patch applied by hand: the code that applies it is not followed.
    pub does: Does,
    /// `None` if the method is not the game's, or nothing the engine calls leads to it.
    pub when: Option<When>,
}

impl Aim {
    fn is_picture(&self) -> bool {
        is_picture(&self.target, &self.method)
    }
}

/// It sets how the world looks: a pawn's pose, a thing's picture, an effect.
fn is_picture(of_type: &str, method: &str) -> bool {
    let of_type = of_type.rsplit('.').next().unwrap_or_default();
    let method = method.strip_prefix("get_").unwrap_or(method);
    PICTURING.iter().any(|named| of_type.starts_with(named)) || method.starts_with("Draw")
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub types: usize,
    /// Not counting the settings page.
    pub drawing: usize,
    /// Those that put code of the mod's where the game runs it.
    pub adding: usize,
    /// Those of `adding` that set how the world looks.
    pub picturing: usize,
    pub patches: usize,
    pub on_playing: usize,
    /// Those of `on_playing` that change how the world looks.
    pub on_picture: usize,
    pub on_interface: usize,
    /// Those of `on_interface` on a type that draws.
    pub on_drawing: usize,
    pub on_loading: usize,
    pub replacing: usize,
    /// It has something of its own for the game, not only what its code works with.
    pub has_content: bool,
}

impl Facts {
    /// An action asked for by a click runs from the interface too: without a thing drawn, it
    /// changes how the game plays.
    pub fn is_interface(&self) -> bool {
        let draws = self.drawing + self.on_drawing > 0;
        draws && self.drawing + self.on_interface >= self.adding + self.on_playing
    }

    /// Performance mods count here too: a faster method and a changed one are the same patch.
    /// Animations and effects do not: most of what they change draws the world.
    pub fn is_tweak(&self) -> bool {
        let picture = self.picturing + self.on_picture;
        let all = self.adding + self.on_playing + self.on_interface;
        all > 0 && picture * 2 <= all
    }

    /// Each type with the game's type it comes down to.
    fn add_types<'a>(&mut self, types: &'a [Type], game: &Game) -> Vec<(&'a str, Option<String>)> {
        let draws = drawing(types, game.drawing_types());
        let by_name: HashMap<&str, &Type> = types.iter().map(|t| (t.name.as_str(), t)).collect();
        let root = |t: &Type| -> Option<String> {
            let mut parent = t.extends.clone()?;
            for _ in 0..32 {
                match by_name.get(parent.as_str()) {
                    Some(own) => parent = own.extends.clone()?,
                    None => break,
                }
            }
            Some(parent)
        };
        let roots: Vec<_> = types.iter().map(|t| (t.name.as_str(), root(t))).collect();
        for (t, (_, from)) in types.iter().zip(&roots) {
            self.types += 1;
            let from = from.as_deref().unwrap_or_default();
            if MOD_ITSELF.contains(&from) {
                continue;
            }
            if draws.contains(&t.name) {
                self.drawing += 1;
                continue;
            }
            let runs = |m: &&Method| game.method(from, &m.name).is_some_and(|r| r.when.is_some());
            let mut run = t
                .methods
                .iter()
                .filter(|m| !m.name.starts_with('.'))
                .filter(runs)
                .peekable();
            self.adding += usize::from(run.peek().is_some());
            self.picturing += usize::from(run.any(|m| is_picture(from, &m.name)));
        }
        roots
    }

    fn add_aim(&mut self, aim: &Aim, game: &Game) {
        self.patches += 1;
        match aim.when {
            Some(When::Playing) => {
                self.on_playing += 1;
                self.on_picture += usize::from(aim.is_picture());
            }
            Some(When::Interface) => {
                self.on_interface += 1;
                let draws = game.drawing_types().contains(&aim.target);
                self.on_drawing += usize::from(draws);
            }
            Some(When::Loading) => self.on_loading += 1,
            None => {}
        }
        self.replacing += usize::from(aim.does.prefix || aim.does.transpiler);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Code {
    pub facts: Facts,
    /// Sorted by target, then method; each method once.
    pub aims: Vec<Aim>,
}

impl Code {
    /// Looked-up members aim with no patch kinds. Gives each type with the game's type it comes
    /// down to.
    pub fn add<'a>(
        &mut self,
        types: &'a [Type],
        patches: &[Patch],
        looked_up: &[(String, String)],
        hand_applied: &[Patch],
        game: &Game,
    ) -> Vec<(&'a str, Option<String>)> {
        let roots = self.facts.add_types(types, game);
        for p in patches {
            let when = game.method(&p.target, &p.method).and_then(|runs| runs.when);
            self.aim(&p.target, &p.method, p.does, when);
        }
        for (target, method) in looked_up {
            if let Some(runs) = game.method(target, method) {
                self.aim(target, method, Does::default(), runs.when);
            }
        }
        for p in hand_applied {
            if let Some(runs) = game.method(&p.target, &p.method) {
                self.aim(&p.target, &p.method, p.does, runs.when);
            }
        }
        roots
    }

    fn aim(&mut self, target: &str, method: &str, does: Does, when: Option<When>) {
        let same = |a: &&mut Aim| a.target == target && a.method == method;
        match self.aims.iter_mut().find(same) {
            Some(known) => known.does = known.does.with(does),
            None => self.aims.push(Aim {
                target: target.to_string(),
                method: method.to_string(),
                does,
                when,
            }),
        }
    }

    fn finish(mut self, game: &Game) -> Self {
        self.aims
            .sort_by(|a, b| (&a.target, &a.method).cmp(&(&b.target, &b.method)));
        for aim in &self.aims {
            self.facts.add_aim(aim, game);
        }
        self
    }
}

fn assembly_folders(mod_root: &Path, loaded: &[PathBuf]) -> Vec<PathBuf> {
    let has_code = |folder: PathBuf| Some(folder.join("Assemblies")).filter(|f| f.is_dir());
    let found: Vec<PathBuf> = loaded.iter().cloned().filter_map(has_code).collect();
    if !found.is_empty() {
        return found;
    }
    let inside = std::fs::read_dir(mod_root).into_iter().flatten().flatten();
    let mut older: Vec<PathBuf> = inside.filter_map(|e| has_code(e.path())).collect();
    older.sort();
    older.pop().into_iter().collect()
}

/// Only assemblies that reference `Assembly-CSharp` count: bundled libraries
/// say nothing about the mod.
pub fn read(mod_root: &Path, game_version: &str, game: &Game) -> Code {
    let mut code = Code::default();
    let mut asked = Asked::default();
    let loaded = loadfolders::folders(mod_root, game_version, &|_| false);
    for folder in assembly_folders(mod_root, &loaded) {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        for dll in files.map(|e| e.path()) {
            if !dll
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("dll"))
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(&dll) else {
                continue;
            };
            let Some(assembly) = Assembly::read(&bytes) else {
                continue;
            };
            if assembly.references().iter().any(|r| r == "Assembly-CSharp") {
                let types = assembly.types();
                let roots = code.add(
                    &types,
                    &assembly.patches(),
                    &assembly.looked_up(),
                    &assembly.hand_applied(),
                    game,
                );
                let roots = roots
                    .into_iter()
                    .map(|(name, root)| (name.to_string(), root));
                asked.types.extend(roots);
                asked.names.extend(assembly.names());
                asked.saved.extend(defs::saved(&assembly.given_outside()));
            }
        }
    }
    let may_load = loadfolders::every_folder(mod_root, game_version);
    code.facts.has_content = asked.adds_content(&may_load, game);
    code.finish(game)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rimworld::dotnet::Method;

    fn a_type(name: &str, extends: Option<&str>, methods: &[(&str, bool)]) -> Type {
        Type {
            name: name.into(),
            extends: extends.map(String::from),
            methods: methods
                .iter()
                .map(|(name, takes_rect)| Method {
                    name: (*name).into(),
                    takes_rect: *takes_rect,
                })
                .collect(),
        }
    }

    fn game() -> Game {
        let types = [
            a_type(
                "Verse.Window",
                None,
                &[("DoWindowContents", true), ("Close", false)],
            ),
            a_type(
                "Verse.Dialog_Slider",
                Some("Verse.Window"),
                &[("Accept", false)],
            ),
            a_type("Verse.Thing", None, &[("Tick", false), ("Destroy", false)]),
            a_type("Verse.Pawn", Some("Verse.Thing"), &[("Kill", false)]),
            a_type("Verse.Mod", None, &[("DoSettingsWindowContents", true)]),
            a_type("Verse.MapComponent", None, &[("MapComponentTick", false)]),
            a_type("Verse.ModSettings", None, &[("ExposeData", false)]),
            a_type("Verse.PlayDataLoader", None, &[("LoadAll", false)]),
        ];
        let runs = [
            ("Verse.Window", "DoWindowContents", When::Interface),
            ("Verse.Thing", "Tick", When::Playing),
            ("Verse.Thing", "Destroy", When::Playing),
            ("Verse.Pawn", "Kill", When::Playing),
            ("Verse.PlayDataLoader", "LoadAll", When::Loading),
        ];
        Game::of(&types, &runs)
    }

    fn patch(target: &str, method: &str, does: Does) -> Patch {
        Patch {
            target: target.into(),
            method: method.into(),
            does,
        }
    }

    const PREFIX: Does = Does {
        prefix: true,
        postfix: false,
        transpiler: false,
        finalizer: false,
    };
    const POSTFIX: Does = Does {
        prefix: false,
        postfix: true,
        transpiler: false,
        finalizer: false,
    };

    #[test]
    fn a_mod_s_types_are_told_apart_by_what_they_extend() {
        let types = [
            a_type("My.Dialog", Some("Verse.Window"), &[]),
            a_type("My.SubDialog", Some("My.Dialog"), &[]),
            a_type("My.Painter", None, &[("Draw", true)]),
            a_type("My.Robot", Some("Verse.Pawn"), &[("Kill", false)]),
            a_type("My.Note", Some("Verse.Thing"), &[("Read", false)]),
            a_type("My.Cache", Some("Verse.MapComponent"), &[]),
            a_type(
                "My.Settings",
                Some("Verse.Mod"),
                &[("DoSettingsWindowContents", true)],
            ),
            a_type(
                "My.Options",
                Some("Verse.ModSettings"),
                &[("DoWindowContents", true)],
            ),
            a_type("My.Util", Some("System.Object"), &[("Sum", false)]),
        ];
        let mut code = Code::default();
        code.add(&types, &[], &[], &[], &game());
        let facts = code.finish(&game()).facts;
        assert_eq!((facts.types, facts.drawing, facts.adding), (9, 3, 1));
    }

    #[test]
    fn each_patched_method_is_kept_once_with_when_the_game_runs_it() {
        let patches = [
            patch("Verse.Window", "DoWindowContents", POSTFIX),
            patch("Verse.Thing", "Tick", PREFIX),
            patch("Verse.Thing", "Tick", POSTFIX),
            patch("Verse.Pawn", "Tick", POSTFIX),
            patch("Verse.PlayDataLoader", "LoadAll", POSTFIX),
            patch("Other.Mod", "Run", PREFIX),
        ];
        let looked_up = [
            ("Verse.Thing".to_string(), "Tick".to_string()),
            ("Verse.Pawn".to_string(), "Kill".to_string()),
            ("Verse.Thing".to_string(), "someField".to_string()),
            ("Other.Type".to_string(), "Tick".to_string()),
        ];
        let mut code = Code::default();
        let by_hand = [patch("Verse.Pawn", "Kill", PREFIX)];
        code.add(&[], &patches, &looked_up, &by_hand, &game());
        let code = code.finish(&game());
        let aims: Vec<(String, Option<When>)> = code
            .aims
            .iter()
            .map(|a| (format!("{}.{}", a.target, a.method), a.when))
            .collect();
        let aim = |name: &str, when| (name.to_string(), when);
        assert_eq!(
            aims,
            [
                aim("Other.Mod.Run", None),
                aim("Verse.Pawn.Kill", Some(When::Playing)),
                aim("Verse.Pawn.Tick", Some(When::Playing)),
                aim("Verse.PlayDataLoader.LoadAll", Some(When::Loading)),
                aim("Verse.Thing.Tick", Some(When::Playing)),
                aim("Verse.Window.DoWindowContents", Some(When::Interface)),
            ]
        );
        let tick = &code.aims[4];
        assert!(tick.does.prefix && tick.does.postfix);
        assert!(
            code.aims[1].does.prefix,
            "the patch applied by hand says what it does"
        );
        let f = code.facts;
        assert_eq!(
            (
                f.patches,
                f.on_playing,
                f.on_interface,
                f.on_loading,
                f.replacing
            ),
            (6, 3, 1, 1, 3)
        );
    }

    #[test]
    fn code_is_interface_when_it_draws_and_does_no_more_to_how_the_game_plays() {
        let draws = Facts {
            drawing: 1,
            on_interface: 2,
            on_playing: 3,
            ..Facts::default()
        };
        assert!(draws.is_interface());
        let plays_more = Facts { adding: 1, ..draws };
        assert!(!plays_more.is_interface() && plays_more.is_tweak());
        let asked_by_a_click = Facts {
            drawing: 0,
            on_playing: 0,
            ..draws
        };
        assert!(!asked_by_a_click.is_interface() && asked_by_a_click.is_tweak());
        let on_a_window = Facts {
            on_drawing: 1,
            ..asked_by_a_click
        };
        assert!(on_a_window.is_interface());
        assert!(!Facts::default().is_interface() && !Facts::default().is_tweak());
    }

    #[test]
    fn a_mod_patching_mostly_what_draws_the_world_is_no_tweak() {
        let runs = [
            ("Verse.PawnRenderer", "BodyAngle", When::Playing),
            ("Verse.PawnRenderUtility", "DrawEquipment", When::Playing),
            ("Verse.Pawn_DrawTracker", "get_DrawPos", When::Playing),
            ("Verse.Thing", "Tick", When::Playing),
            ("Verse.Thing", "Destroy", When::Playing),
        ];
        let types = [
            a_type("Verse.PawnRenderer", None, &[("BodyAngle", false)]),
            a_type("Verse.PawnRenderUtility", None, &[("DrawEquipment", false)]),
            a_type("Verse.Pawn_DrawTracker", None, &[("get_DrawPos", false)]),
            a_type("Verse.Thing", None, &[("Tick", false), ("Destroy", false)]),
        ];
        let game = Game::of(&types, &runs);
        let facts = |aimed: &[usize]| {
            let patches: Vec<Patch> = aimed
                .iter()
                .map(|at| patch(runs[*at].0, runs[*at].1, POSTFIX))
                .collect();
            let mut code = Code::default();
            code.add(&[], &patches, &[], &[], &game);
            code.finish(&game).facts
        };
        let animation = facts(&[0, 1, 2, 3]);
        assert_eq!((animation.on_playing, animation.on_picture), (4, 3));
        assert!(!animation.is_tweak());
        assert!(facts(&[0, 1, 3, 4]).is_tweak(), "as much of it is play");
    }
}
