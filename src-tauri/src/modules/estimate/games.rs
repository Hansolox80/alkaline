//! Game database for the FPS estimate.
//!
//! The values are approximate averages of public comparisons, on the game's highest preset, without optional ray
//! tracing, without upscaling and without frame generation:
//!
//! * `gpu`: FPS of a 12 GB RTX 3060 (index 100) when only the GPU limits, at 1080p, 1440p and 4K;
//!
//! * `cpu`: FPS that a Ryzen 5 5600 (index 100) delivers when only the CPU limits;
//!
//! * `scale`: how much the GPU FPS goes up on the Low, Medium and High presets compared to Ultra;
//!
//! * `vram`: video memory that Ultra asks for, in GB, at the three resolutions.

use crate::i18n::{msg, Text};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Genre {
    /// Competitive and fighting.
    Competitive,
    Aaa,
    /// Open world and survival.
    Open,
    /// Racing and simulation.
    Sim,
}

pub struct Game {
    pub id: &'static str,
    pub name: &'static str,
    pub genre: Genre,
    pub gpu: [f32; 3],
    pub cpu: f32,
    pub scale: [f32; 3],
    pub vram: [f32; 3],
    /// FPS cap imposed by the game itself.
    pub lock: Option<u16>,
}

impl Game {
    /// Names are the same in every language, except the one that explains how the game was measured.
    pub fn title(&self) -> Text {
        match self.id {
            "minecraft" => msg::estimate_minecraft(),
            _ => Text::plain(self.name),
        }
    }
}

type Spec = (&'static str, &'static str, [f32; 3], f32, [f32; 3], [f32; 3], Option<u16>);

const LIGHT: [f32; 3] = [3.5, 4.2, 6.0];
const MEDIUM: [f32; 3] = [5.5, 6.3, 8.5];
const HEAVY: [f32; 3] = [7.8, 9.0, 11.5];
const EXTREME: [f32; 3] = [9.8, 11.3, 14.5];

const COMPETITIVE: &[Spec] = &[
    ("apex", "Apex Legends", [145., 105., 55.], 230., [1.55, 1.35, 1.15], MEDIUM, Some(300)),
    ("arc", "ARC Raiders", [55., 38., 20.], 140., [2.1, 1.7, 1.3], MEDIUM, None),
    ("bf6", "Battlefield 6", [56., 41., 22.], 130., [1.9, 1.6, 1.25], MEDIUM, None),
    ("bo7", "Call of Duty: Black Ops 7 / Warzone", [50., 35., 18.], 170., [3.2, 2.8, 2.2], MEDIUM, None),
    ("cs2", "Counter-Strike 2", [195., 125., 62.], 330., [1.9, 1.6, 1.25], LIGHT, None),
    ("dbd", "Dead by Daylight", [130., 92., 50.], 150., [1.7, 1.4, 1.15], LIGHT, Some(120)),
    ("dota2", "Dota 2", [240., 165., 90.], 190., [1.7, 1.4, 1.15], LIGHT, None),
    ("eafc26", "EA SPORTS FC 26", [150., 108., 60.], 200., [1.5, 1.3, 1.1], LIGHT, None),
    ("tarkov", "Escape from Tarkov", [95., 70., 40.], 100., [1.4, 1.25, 1.1], HEAVY, None),
    ("finals", "The Finals", [78., 54., 28.], 140., [1.9, 1.55, 1.25], MEDIUM, None),
    ("fortnite", "Fortnite", [60., 38., 19.], 165., [3.7, 2.8, 1.7], MEDIUM, None),
    ("lol", "League of Legends", [430., 320., 180.], 310., [1.25, 1.15, 1.05], LIGHT, None),
    ("rivals", "Marvel Rivals", [60., 42., 22.], 120., [2.0, 1.65, 1.3], MEDIUM, None),
    ("mk1", "Mortal Kombat 1", [90., 62., 34.], 130., [1.5, 1.3, 1.1], MEDIUM, Some(60)),
    ("ow2", "Overwatch 2", [150., 100., 55.], 330., [2.0, 1.65, 1.3], LIGHT, Some(600)),
    ("pubg", "PUBG: Battlegrounds", [155., 105., 55.], 190., [1.6, 1.4, 1.15], MEDIUM, None),
    ("r6", "Rainbow Six Siege X", [190., 125., 65.], 330., [1.6, 1.4, 1.15], MEDIUM, None),
    ("rl", "Rocket League", [330., 230., 120.], 400., [1.4, 1.25, 1.1], LIGHT, None),
    ("sf6", "Street Fighter 6", [110., 75., 38.], 130., [1.5, 1.3, 1.1], MEDIUM, Some(60)),
    ("tekken8", "Tekken 8", [75., 55., 30.], 120., [1.7, 1.4, 1.15], MEDIUM, Some(60)),
    ("valorant", "Valorant", [380., 250., 125.], 400., [1.5, 1.3, 1.1], LIGHT, None),
    ("warthunder", "War Thunder", [130., 92., 48.], 220., [2.0, 1.6, 1.25], LIGHT, None),
    ("wot", "World of Tanks", [210., 140., 72.], 240., [1.9, 1.5, 1.2], LIGHT, None),
];

const AAA: &[Spec] = &[
    ("alanwake2", "Alan Wake 2", [45., 31., 16.], 105., [1.5, 1.3, 1.07], HEAVY, None),
    ("bg3", "Baldur's Gate 3", [88., 60., 32.], 85., [1.4, 1.25, 1.1], MEDIUM, None),
    ("wukong", "Black Myth: Wukong", [28., 20., 11.], 110., [2.9, 2.3, 1.7], HEAVY, None),
    ("e33", "Clair Obscur: Expedition 33", [37., 27., 15.], 110., [2.1, 1.75, 1.3], MEDIUM, None),
    ("diablo4", "Diablo IV", [130., 92., 50.], 190., [1.5, 1.3, 1.1], HEAVY, None),
    ("doom", "DOOM Eternal", [168., 120., 65.], 300., [1.35, 1.2, 1.08], MEDIUM, None),
    ("doomtda", "DOOM: The Dark Ages", [48., 32., 17.], 150., [1.35, 1.25, 1.1], HEAVY, None),
    ("ff7r", "Final Fantasy VII Rebirth", [55., 40., 23.], 100., [1.5, 1.25, 1.1], HEAVY, Some(120)),
    ("ff16", "Final Fantasy XVI", [40., 29., 16.], 90., [1.35, 1.2, 1.05], HEAVY, Some(240)),
    ("gow", "God of War", [75., 57., 34.], 140., [1.5, 1.35, 1.2], MEDIUM, None),
    ("gowr", "God of War Ragnarök", [72., 54., 32.], 130., [1.5, 1.35, 1.15], MEDIUM, None),
    ("helldivers2", "Helldivers 2", [62., 45., 25.], 95., [1.7, 1.4, 1.15], MEDIUM, None),
    ("indy", "Indiana Jones and the Great Circle", [62., 45., 25.], 130., [1.35, 1.2, 1.1], EXTREME, None),
    ("liesofp", "Lies of P", [95., 66., 35.], 190., [1.6, 1.35, 1.12], MEDIUM, None),
    ("mhw", "Monster Hunter Wilds", [35., 25., 15.], 75., [1.7, 1.45, 1.15], HEAVY, None),
    ("poe2", "Path of Exile 2", [75., 50., 27.], 130., [1.6, 1.35, 1.15], MEDIUM, None),
    ("re4", "Resident Evil 4", [85., 58., 31.], 140., [1.45, 1.3, 1.12], HEAVY, None),
    ("sh2", "Silent Hill 2", [38., 26., 13.], 90., [1.7, 1.45, 1.15], HEAVY, None),
    ("splitfiction", "Split Fiction", [75., 52., 27.], 170., [1.6, 1.35, 1.12], MEDIUM, None),
    ("jedi", "Star Wars Jedi: Survivor", [52., 37., 20.], 75., [1.35, 1.2, 1.08], HEAVY, None),
    ("tlou1", "The Last of Us Part I", [47., 34., 18.], 85., [1.6, 1.4, 1.15], HEAVY, None),
    ("tlou2", "The Last of Us Part II", [50., 37., 21.], 100., [1.5, 1.35, 1.12], HEAVY, None),
    ("sm2", "Warhammer 40,000: Space Marine 2", [55., 40., 22.], 80., [1.4, 1.25, 1.1], MEDIUM, None),
];

const OPEN: &[Spec] = &[
    ("arksa", "ARK: Survival Ascended", [27., 18., 9.], 75., [2.6, 1.9, 1.35], HEAVY, None),
    ("acshadows", "Assassin's Creed Shadows", [23., 19., 11.], 80., [1.9, 1.6, 1.3], HEAVY, None),
    ("acvalhalla", "Assassin's Creed Valhalla", [62., 48., 30.], 110., [1.7, 1.4, 1.15], MEDIUM, None),
    ("avatar", "Avatar: Frontiers of Pandora", [40., 29., 16.], 100., [1.7, 1.45, 1.2], HEAVY, None),
    ("bl4", "Borderlands 4", [20., 13., 7.], 85., [2.6, 2.1, 1.5], HEAVY, None),
    ("cp2077", "Cyberpunk 2077", [65., 41., 19.], 110., [1.72, 1.46, 1.11], MEDIUM, None),
    ("dd2", "Dragon's Dogma 2", [50., 37., 21.], 65., [1.3, 1.2, 1.05], HEAVY, None),
    ("eldenring", "Elden Ring", [75., 57., 32.], 90., [1.5, 1.3, 1.1], MEDIUM, Some(60)),
    ("nightreign", "Elden Ring Nightreign", [65., 48., 28.], 85., [1.5, 1.3, 1.1], MEDIUM, Some(60)),
    ("ff14", "Final Fantasy XIV", [100., 70., 37.], 150., [1.7, 1.4, 1.12], LIGHT, None),
    ("genshin", "Genshin Impact", [120., 85., 45.], 140., [1.6, 1.35, 1.1], LIGHT, Some(60)),
    ("got", "Ghost of Tsushima", [65., 48., 29.], 120., [1.5, 1.35, 1.15], MEDIUM, None),
    ("gtav", "Grand Theft Auto V", [97., 81., 50.], 135., [1.9, 1.6, 1.25], LIGHT, Some(187)),
    ("hogwarts", "Hogwarts Legacy", [62., 45., 26.], 85., [1.7, 1.4, 1.2], HEAVY, None),
    ("hfw", "Horizon Forbidden West", [60., 45., 26.], 110., [1.6, 1.4, 1.15], HEAVY, None),
    ("kcd2", "Kingdom Come: Deliverance II", [48., 34., 19.5], 110., [2.2, 1.7, 1.3], MEDIUM, None),
    ("spiderman2", "Marvel's Spider-Man 2", [62., 47., 27.], 100., [1.4, 1.3, 1.1], HEAVY, None),
    ("minecraft", "Minecraft (Java, no shaders)", [260., 190., 110.], 260., [1.4, 1.25, 1.1], LIGHT, None),
    ("nms", "No Man's Sky", [95., 68., 36.], 130., [1.5, 1.3, 1.1], MEDIUM, None),
    ("palworld", "Palworld", [65., 45., 23.], 100., [1.8, 1.5, 1.2], MEDIUM, None),
    ("rdr2", "Red Dead Redemption 2", [66., 50., 30.], 130., [2.0, 1.6, 1.3], MEDIUM, None),
    ("roblox", "Roblox", [240., 170., 90.], 240., [1.6, 1.35, 1.15], LIGHT, None),
    ("rust", "Rust", [110., 80., 44.], 115., [1.6, 1.35, 1.15], HEAVY, None),
    ("stalker2", "S.T.A.L.K.E.R. 2", [39., 28., 16.], 75., [1.65, 1.41, 1.2], HEAVY, None),
    ("satisfactory", "Satisfactory", [95., 65., 34.], 130., [1.6, 1.35, 1.15], MEDIUM, None),
    ("skyrim", "Skyrim Special Edition", [150., 105., 58.], 140., [1.4, 1.25, 1.1], LIGHT, Some(60)),
    ("sotf", "Sons of the Forest", [75., 55., 30.], 100., [1.5, 1.3, 1.12], MEDIUM, None),
    ("starfield", "Starfield", [45., 36., 22.], 75., [1.5, 1.35, 1.15], MEDIUM, None),
    ("outlaws", "Star Wars Outlaws", [31., 23., 13.], 90., [1.8, 1.5, 1.2], HEAVY, None),
    ("oblivion", "The Elder Scrolls IV: Oblivion Remastered", [33., 24., 13.], 65., [1.9, 1.6, 1.25], HEAVY, None),
    ("witcher3", "The Witcher 3", [107., 78., 45.], 110., [1.6, 1.4, 1.2], MEDIUM, None),
    ("valheim", "Valheim", [95., 70., 40.], 95., [1.4, 1.25, 1.1], LIGHT, None),
    ("wow", "World of Warcraft", [150., 105., 58.], 115., [1.5, 1.3, 1.1], LIGHT, None),
];

const SIM: &[Spec] = &[
    ("acc", "Assetto Corsa Competizione", [90., 66., 36.], 120., [1.6, 1.35, 1.15], MEDIUM, None),
    ("cs2sky", "Cities: Skylines II", [38., 27., 15.], 50., [2.2, 1.6, 1.2], HEAVY, None),
    ("ets2", "Euro Truck Simulator 2", [130., 90., 48.], 110., [1.5, 1.3, 1.12], LIGHT, None),
    ("f125", "F1 25", [100., 75., 42.], 200., [1.7, 1.4, 1.15], MEDIUM, None),
    ("fs25", "Farming Simulator 25", [75., 55., 30.], 85., [1.7, 1.4, 1.2], MEDIUM, None),
    ("fh5", "Forza Horizon 5", [75., 62., 42.], 155., [2.2, 1.7, 1.3], MEDIUM, None),
    ("msfs", "Microsoft Flight Simulator 2024", [45., 34., 20.], 52., [1.6, 1.35, 1.2], HEAVY, None),
    ("sims4", "The Sims 4", [180., 125., 66.], 170., [1.4, 1.25, 1.1], LIGHT, Some(200)),
];

pub fn all() -> impl Iterator<Item = Game> {
    [(Genre::Competitive, COMPETITIVE), (Genre::Aaa, AAA), (Genre::Open, OPEN), (Genre::Sim, SIM)].into_iter().flat_map(
        |(genre, list)| {
            list.iter().map(move |&(id, name, gpu, cpu, scale, vram, lock)| Game {
                id,
                name,
                genre,
                gpu,
                cpu,
                scale,
                vram,
                lock,
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn consistent_database() {
        let list: Vec<_> = all().collect();
        assert!(list.len() >= 80, "{}", list.len());
        assert_eq!(list.iter().map(|g| g.id).collect::<HashSet<_>>().len(), list.len());
        for g in &list {
            // More pixels, less FPS; lower preset, more FPS.
            assert!(g.gpu[0] > g.gpu[1] && g.gpu[1] > g.gpu[2] && g.gpu[2] > 0.0, "{}", g.id);
            assert!(g.scale[0] > g.scale[1] && g.scale[1] > g.scale[2] && g.scale[2] > 1.0, "{}", g.id);
            assert!(g.cpu > 0.0);
        }
    }
}
