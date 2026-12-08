use crate::assets::Assets;
use crate::model::WeaponSkin;
use serde_json::Value;
use std::collections::HashMap;

pub const SOCKET_SKIN: &str = "bcef87d6-209b-46c6-8b19-fbe40bd95abc";
pub const SOCKET_LEVEL: &str = "e7c63390-eda7-46e0-bb7a-a6abdacd2433";
pub const SOCKET_CHROMA: &str = "3ad1b2b2-acdb-4524-852f-954a76ddae0a";

/// (uuid, name, category) in display order.
pub const WEAPONS_META: &[(&str, &str, &str)] = &[
    ("29a0cfab-485b-f5d5-779a-b59f85e204a8", "Classic", "Sidearms"),
    ("42da8ccc-40d5-affc-beec-15aa47b42eda", "Shorty", "Sidearms"),
    ("44d4e95c-4157-0037-81b2-17841bf2e8e3", "Frenzy", "Sidearms"),
    ("1baa85b4-4c70-1284-64bb-6481dfc3bb4e", "Ghost", "Sidearms"),
    ("e336c6b8-418d-9340-d77f-7a9e4cfe0702", "Sheriff", "Sidearms"),
    ("410b2e0b-4ceb-1321-1727-20858f7f3477", "Bandit", "Sidearms"),
    ("f7e1b454-4ad4-1063-ec0a-159e56b58941", "Stinger", "SMGs & Shotguns"),
    ("462080d1-4035-2937-7c09-27aa2a5c27a7", "Spectre", "SMGs & Shotguns"),
    ("910be174-449b-c412-ab22-d0873436b21b", "Bucky", "SMGs & Shotguns"),
    ("ec845bf4-4f79-ddda-a3da-0db3774b2794", "Judge", "SMGs & Shotguns"),
    ("ae3de142-4d85-2547-dd26-4e90bed35cf7", "Bulldog", "Rifles"),
    ("4ade7faa-4cf1-8376-95ef-39884480959b", "Guardian", "Rifles"),
    ("ee8e8d15-496b-07ac-e5f6-8fae5d4c7b1a", "Phantom", "Rifles"),
    ("9c82e19d-4575-0200-1a81-3eacf00cf872", "Vandal", "Rifles"),
    ("8db0a1bf-4a50-832a-4566-faaaa6d250ca", "Warden", "Rifles"),
    ("c4883e50-4494-202c-3ec3-6b8a9284f00b", "Marshal", "Sniper & Heavy"),
    ("5f0aaf7a-4289-3998-d5ff-eb9a5cf7ef5c", "Outlaw", "Sniper & Heavy"),
    ("a03b24d3-4319-996d-0f8c-94bbfba1dfc7", "Operator", "Sniper & Heavy"),
    ("55d8a0f4-4274-ca67-fe2c-06ab45efdf58", "Ares", "Sniper & Heavy"),
    ("63e6c2b6-4a8e-869c-3d4c-e38355226584", "Odin", "Sniper & Heavy"),
    ("2f59173c-4bed-b6c3-2191-dea9b58be9c7", "Melee", "Melee"),
];

fn socket_id(sockets: &HashMap<String, &Value>, socket: &str) -> String {
    sockets
        .get(socket)
        .and_then(|v| v.pointer("/Item/ID"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase()
}

pub fn parse_inventory(items: &Value, a: &Assets) -> Vec<WeaponSkin> {
    let norm: HashMap<String, &Value> = items
        .as_object()
        .map(|o| o.iter().map(|(k, v)| (k.to_lowercase(), v)).collect())
        .unwrap_or_default();

    WEAPONS_META
        .iter()
        .map(|(uuid, name, cat)| {
            let sockets: HashMap<String, &Value> = norm
                .get(*uuid)
                .and_then(|i| i.get("Sockets"))
                .and_then(|s| s.as_object())
                .map(|o| o.iter().map(|(k, v)| (k.to_lowercase(), v)).collect())
                .unwrap_or_default();
            let skin = a.skins.get(&socket_id(&sockets, SOCKET_SKIN));
            let level = a.levels.get(&socket_id(&sockets, SOCKET_LEVEL));
            let chroma = a.chromas.get(&socket_id(&sockets, SOCKET_CHROMA));

            let skin_name = skin
                .map(|s| s.name.clone())
                .or_else(|| level.map(|l| l.name.clone()))
                .or_else(|| chroma.map(|c| c.skin_name.clone()))
                .unwrap_or_else(|| format!("Standard {name}"));
            let is_standard = skin_name.starts_with("Standard ") || skin_name == "Random Favorite Skin";
            let icon = chroma
                .and_then(|c| c.icon.clone())
                .or_else(|| level.and_then(|l| l.icon.clone()))
                .or_else(|| skin.and_then(|s| s.icon.clone()))
                .or_else(|| a.weapons.get(*uuid).and_then(|w| w.icon.clone()));
            WeaponSkin { weapon: name.to_string(), category: cat.to_string(), skin_name, icon, is_standard }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{Chroma, Named};
    use serde_json::json;

    fn assets() -> Assets {
        let mut a = Assets::default();
        a.skins.insert("sk1".into(), Named { name: "Prime Vandal".into(), icon: Some("skin.png".into()) });
        a.chromas.insert("ch1".into(), Chroma { skin_name: "Prime Vandal".into(), icon: Some("chroma.png".into()) });
        a
    }

    #[test]
    fn standard_skin_flagged_and_all_weapons_listed() {
        let inv = parse_inventory(&json!({}), &assets());
        assert_eq!(inv.len(), WEAPONS_META.len());
        let v = inv.iter().find(|w| w.weapon == "Vandal").unwrap();
        assert_eq!(v.skin_name, "Standard Vandal");
        assert!(v.is_standard);
    }

    #[test]
    fn equipped_skin_uses_chroma_icon_and_case_insensitive_keys() {
        let items = json!({"9C82E19D-4575-0200-1A81-3EACF00CF872":{"Sockets":{
            "BCEF87D6-209B-46C6-8B19-FBE40BD95ABC":{"Item":{"ID":"SK1"}},
            "3AD1B2B2-ACDB-4524-852F-954A76DDAE0A":{"Item":{"ID":"CH1"}}}}});
        let inv = parse_inventory(&items, &assets());
        let v = inv.iter().find(|w| w.weapon == "Vandal").unwrap();
        assert_eq!(v.skin_name, "Prime Vandal");
        assert_eq!(v.icon.as_deref(), Some("chroma.png"));
        assert!(!v.is_standard);
    }
}
