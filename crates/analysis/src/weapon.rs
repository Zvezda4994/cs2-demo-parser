//! Weapon ids and what kind of weapon they are.

use crate::model::Side;
use serde::{Serialize, Serializer};

/// The item definition index that the game uses. 0 means no weapon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Weapon(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pistol,
    Smg,
    /// Shotguns and machine guns.
    Heavy,
    Rifle,
    Sniper,
    Grenade(Grenade),
    Knife,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Grenade {
    Flash,
    Smoke,
    He,
    /// Molotov or incendiary. They do the same thing.
    Fire,
    Decoy,
}

impl Grenade {
    pub const ALL: [Grenade; 5] =
        [Grenade::Flash, Grenade::Smoke, Grenade::He, Grenade::Fire, Grenade::Decoy];

    pub fn name(self) -> &'static str {
        match self {
            Grenade::Flash => "flash",
            Grenade::Smoke => "smoke",
            Grenade::He => "HE",
            Grenade::Fire => "molotov",
            Grenade::Decoy => "decoy",
        }
    }

    pub fn price(self, side: Side) -> i32 {
        match (self, side) {
            (Grenade::Flash, _) => 200,
            (Grenade::Smoke | Grenade::He, _) => 300,
            (Grenade::Fire, Side::T) => 400,
            (Grenade::Fire, Side::Ct) => 500,
            (Grenade::Decoy, _) => 50,
        }
    }
}

const WEAPONS: [(u16, &str, Kind); 46] = [
    (1, "deagle", Kind::Pistol),
    (2, "elite", Kind::Pistol),
    (3, "fiveseven", Kind::Pistol),
    (4, "glock", Kind::Pistol),
    (7, "ak47", Kind::Rifle),
    (8, "aug", Kind::Rifle),
    (9, "awp", Kind::Sniper),
    (10, "famas", Kind::Rifle),
    (11, "g3sg1", Kind::Sniper),
    (13, "galilar", Kind::Rifle),
    (14, "m249", Kind::Heavy),
    (16, "m4a1", Kind::Rifle),
    (17, "mac10", Kind::Smg),
    (19, "p90", Kind::Smg),
    (23, "mp5sd", Kind::Smg),
    (24, "ump45", Kind::Smg),
    (25, "xm1014", Kind::Heavy),
    (26, "bizon", Kind::Smg),
    (27, "mag7", Kind::Heavy),
    (28, "negev", Kind::Heavy),
    (29, "sawedoff", Kind::Heavy),
    (30, "tec9", Kind::Pistol),
    (31, "taser", Kind::Other),
    (32, "hkp2000", Kind::Pistol),
    (33, "mp7", Kind::Smg),
    (34, "mp9", Kind::Smg),
    (35, "nova", Kind::Heavy),
    (36, "p250", Kind::Pistol),
    (38, "scar20", Kind::Sniper),
    (39, "sg556", Kind::Rifle),
    (40, "ssg08", Kind::Sniper),
    (42, "knife", Kind::Knife),
    (43, "flashbang", Kind::Grenade(Grenade::Flash)),
    (44, "hegrenade", Kind::Grenade(Grenade::He)),
    (45, "smokegrenade", Kind::Grenade(Grenade::Smoke)),
    (46, "molotov", Kind::Grenade(Grenade::Fire)),
    (47, "decoy", Kind::Grenade(Grenade::Decoy)),
    (48, "incgrenade", Kind::Grenade(Grenade::Fire)),
    (49, "c4", Kind::Other),
    (57, "healthshot", Kind::Other),
    (59, "knife", Kind::Knife),
    (60, "m4a1_silencer", Kind::Rifle),
    (61, "usp_silencer", Kind::Pistol),
    (63, "cz75a", Kind::Pistol),
    (64, "revolver", Kind::Pistol),
    // Special knives have ids from 500 up. See `lookup`.
    (500, "knife", Kind::Knife),
];

impl Weapon {
    fn lookup(self) -> Option<&'static (u16, &'static str, Kind)> {
        let id = if self.0 >= 500 { 500 } else { self.0 };
        WEAPONS.iter().find(|w| w.0 == id)
    }

    /// The name that game events use, without `weapon_`.
    pub fn name(self) -> &'static str {
        self.lookup().map_or("none", |w| w.1)
    }

    pub fn kind(self) -> Kind {
        self.lookup().map_or(Kind::Other, |w| w.2)
    }

    /// Something you would win a normal gunfight with.
    pub fn is_primary(self) -> bool {
        matches!(self.kind(), Kind::Rifle | Kind::Sniper | Kind::Smg | Kind::Heavy)
    }

    pub fn is_gun(self) -> bool {
        self.is_primary() || self.kind() == Kind::Pistol
    }
}

impl Serialize for Weapon {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_weapons() {
        assert_eq!(Weapon(7).name(), "ak47");
        assert!(Weapon(7).is_primary());
        assert_eq!(Weapon(515).kind(), Kind::Knife);
        assert_eq!(Weapon(0).name(), "none");
        assert_eq!(Weapon(48).kind(), Kind::Grenade(Grenade::Fire));
    }
}
