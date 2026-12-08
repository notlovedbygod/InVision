use crate::model::{Player, WeaponSkin};

#[derive(Debug, Clone, PartialEq)]
pub struct RowVm {
    pub puuid: String,
    pub rank_note: String,
    pub inventory: Vec<WeaponSkin>,
    pub name: String,
    pub is_me: bool,
    pub agent_name: String,
    pub agent_icon: Option<String>,
    pub rank_name: String,
    pub rr_text: String,
    pub rank_icon: Option<String>,
    pub peak_text: String,
    pub peak_icon: Option<String>,
    pub party_color: Option<usize>,
    /// party id when >=2 players of this match share it, else empty
    pub party_id: String,
    pub level: u32,
    /// peak rank name, empty when unranked
    pub peak_name: String,
}

pub fn party_color_index(party_id: &str, palette_len: usize) -> usize {
    let mut h: u32 = 2166136261;
    for b in party_id.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    (h as usize) % palette_len.max(1)
}

fn row(p: &Player, party_color: Option<usize>, party_id: String) -> RowVm {
    let ranked = p.tier >= 3;
    RowVm {
        puuid: p.puuid.clone(),
        rank_note: p.rank_note.clone(),
        inventory: p.inventory.clone(),
        name: p.riot_id.clone(),
        is_me: p.is_me,
        agent_name: p.agent_name.clone(),
        agent_icon: p.agent_icon.clone(),
        rank_name: if ranked { p.rank_name.clone() } else { "Unranked".into() },
        rr_text: if ranked { format!("{} RR", p.rr) } else { String::new() },
        rank_icon: p.rank_icon.clone(),
        peak_text: if p.peak_name != "Unranked" { format!("Peak {}", p.peak_name) } else { String::new() },
        peak_icon: p.peak_icon.clone(),
        party_color,
        party_id,
        level: p.level,
        peak_name: if p.peak_name != "Unranked" { p.peak_name.clone() } else { String::new() },
    }
}

const DIGITS: [char; 10] = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];

/// Key that opens this player's card: allies 1-5, enemies 6-9,0.
pub fn digit_label(ally: bool, idx: usize) -> Option<char> {
    (idx < 5).then(|| DIGITS[idx + if ally { 0 } else { 5 }])
}

pub fn select_by_digit<'a>(d: u8, allies: &'a [RowVm], enemies: &'a [RowVm]) -> Option<&'a RowVm> {
    match d {
        1..=5 => allies.get(d as usize - 1),
        6..=9 => enemies.get(d as usize - 6),
        0 => enemies.get(4),
        _ => None,
    }
}

/// Digit keys of the other members of `puuid`'s party.
pub fn party_mates(allies: &[RowVm], enemies: &[RowVm], puuid: &str) -> Vec<char> {
    let all = || allies.iter().enumerate().map(|(i, r)| (true, i, r)).chain(enemies.iter().enumerate().map(|(i, r)| (false, i, r)));
    let Some(party) = all().find(|(_, _, r)| r.puuid == puuid).map(|(_, _, r)| r.party_id.clone()) else { return vec![] };
    if party.is_empty() {
        return vec![];
    }
    all()
        .filter(|(_, _, r)| r.puuid != puuid && r.party_id == party)
        .filter_map(|(ally, i, _)| digit_label(ally, i))
        .collect()
}

/// Valorant collection screen: 4 columns of (section title, weapons in that section).
const COLLECTION: [&[(&str, &[&str])]; 4] = [
    &[("SIDEARMS", &["Classic", "Shorty", "Frenzy", "Ghost", "Sheriff", "Bandit"])],
    &[("SMGS", &["Stinger", "Spectre"]), ("SHOTGUNS", &["Bucky", "Judge"])],
    &[("RIFLES", &["Bulldog", "Guardian", "Phantom", "Vandal", "Warden"]), ("MELEE", &["Melee"])],
    &[("SNIPER RIFLES", &["Marshal", "Outlaw", "Operator"]), ("MACHINE GUNS", &["Ares", "Odin"])],
];

pub fn collection(inv: &[WeaponSkin]) -> Vec<Vec<(&'static str, Vec<WeaponSkin>)>> {
    COLLECTION
        .iter()
        .map(|col| {
            col.iter()
                .filter_map(|(title, names)| {
                    let ws: Vec<WeaponSkin> = names.iter().filter_map(|n| inv.iter().find(|w| w.weapon == *n).cloned()).collect();
                    (!ws.is_empty()).then(|| (*title, ws))
                })
                .collect()
        })
        .collect()
}

/// Skin name shown in a slot; standard skins get no label.
pub fn skin_label(w: &WeaponSkin) -> &str {
    if w.is_standard {
        ""
    } else {
        &w.skin_name
    }
}

/// (allies, enemies). A party colour is shown only when `show_party` and >=2 players share the party id.
/// With `sort_by_rank` each team is ordered by tier then RR, highest first (stable; unranked last).
pub fn rows(players: &[Player], palette_len: usize, sort_by_rank: bool, show_party: bool) -> (Vec<RowVm>, Vec<RowVm>) {
    let count = |id: &str| players.iter().filter(|p| p.party_id == id).count();
    let mk = |ally: bool| -> Vec<RowVm> {
        let mut team: Vec<&Player> = players.iter().filter(|p| p.is_ally == ally).collect();
        if sort_by_rank {
            team.sort_by(|a, b| (b.tier, b.rr).cmp(&(a.tier, a.rr)));
        }
        team.into_iter()
            .map(|p| {
                let party = !p.party_id.is_empty() && count(&p.party_id) >= 2;
                let colour = (show_party && party).then(|| party_color_index(&p.party_id, palette_len));
                row(p, colour, if party { p.party_id.clone() } else { String::new() })
            })
            .collect()
    };
    (mk(true), mk(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rv(name: &str, party: &str) -> RowVm {
        let mut p = pl(name, true, party, 10);
        p.party_id = party.into();
        row(&p, None, party.to_string())
    }

    #[test]
    fn digit_labels_and_selection() {
        assert_eq!(digit_label(true, 0), Some('1'));
        assert_eq!(digit_label(true, 4), Some('5'));
        assert_eq!(digit_label(true, 5), None);
        assert_eq!(digit_label(false, 0), Some('6'));
        assert_eq!(digit_label(false, 4), Some('0'));
        let al = vec![rv("a1", ""), rv("a2", "")];
        let en = vec![rv("e1", ""), rv("e2", ""), rv("e3", ""), rv("e4", ""), rv("e5", "")];
        let pick = |d| select_by_digit(d, &al, &en).map(|r| r.name.clone());
        assert_eq!(pick(1).as_deref(), Some("a1"));
        assert_eq!(pick(2).as_deref(), Some("a2"));
        assert_eq!(pick(3), None, "no third ally");
        assert_eq!(pick(6).as_deref(), Some("e1"));
        assert_eq!(pick(0).as_deref(), Some("e5"));
    }

    #[test]
    fn party_mates_as_digits() {
        let al = vec![rv("a1", "p1"), rv("a2", ""), rv("a3", "p1")];
        let en = vec![rv("e1", "p2"), rv("e2", "p2")];
        assert_eq!(party_mates(&al, &en, "a1"), vec!['3']);
        assert_eq!(party_mates(&al, &en, "e2"), vec!['6']);
        assert!(party_mates(&al, &en, "a2").is_empty());
    }

    #[test]
    fn rows_carry_party_id_only_for_real_parties() {
        let ps = vec![pl("a", true, "p1", 5), pl("b", true, "p1", 5), pl("c", true, "solo", 5)];
        let (al, _) = rows(&ps, 6, false, false);
        assert_eq!(al.iter().map(|r| r.party_id.as_str()).collect::<Vec<_>>(), vec!["p1", "p1", ""]);
    }

    fn ws(w: &str, skin: &str, std: bool) -> WeaponSkin {
        WeaponSkin { weapon: w.into(), category: String::new(), skin_name: skin.into(), icon: None, is_standard: std }
    }

    #[test]
    fn collection_matches_valorant_layout() {
        let inv: Vec<WeaponSkin> = ["Classic", "Shorty", "Frenzy", "Ghost", "Sheriff", "Bandit", "Stinger", "Spectre", "Bucky", "Judge",
            "Bulldog", "Guardian", "Phantom", "Vandal", "Warden", "Marshal", "Outlaw", "Operator", "Ares", "Odin", "Melee"]
            .iter()
            .map(|w| ws(w, "Standard", true))
            .collect();
        let cols = collection(&inv);
        let shape: Vec<Vec<(&str, Vec<String>)>> = cols
            .iter()
            .map(|c| c.iter().map(|(t, v)| (*t, v.iter().map(|w| w.weapon.clone()).collect())).collect())
            .collect();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(shape, vec![
            vec![("SIDEARMS", s(&["Classic", "Shorty", "Frenzy", "Ghost", "Sheriff", "Bandit"]))],
            vec![("SMGS", s(&["Stinger", "Spectre"])), ("SHOTGUNS", s(&["Bucky", "Judge"]))],
            vec![("RIFLES", s(&["Bulldog", "Guardian", "Phantom", "Vandal", "Warden"])), ("MELEE", s(&["Melee"]))],
            vec![("SNIPER RIFLES", s(&["Marshal", "Outlaw", "Operator"])), ("MACHINE GUNS", s(&["Ares", "Odin"]))],
        ]);
    }

    #[test]
    fn collection_of_empty_inventory_is_empty_and_skin_label_hides_standard() {
        assert!(collection(&[]).iter().all(|c| c.is_empty()));
        assert_eq!(skin_label(&ws("Vandal", "Prime Vandal", false)), "Prime Vandal");
        assert_eq!(skin_label(&ws("Vandal", "Standard", true)), "");
    }


    fn pl(name: &str, ally: bool, party: &str, tier: u8) -> Player {
        Player {
            puuid: name.into(), is_me: false, riot_id: name.into(), team: "Blue".into(), is_ally: ally,
            party_id: party.into(), agent_name: "Jett".into(), agent_icon: None, level: 1, incognito: false,
            tier, rank_name: if tier >= 3 { "GOLD 3".into() } else { "Unranked".into() }, rank_icon: None, rr: 45,
            peak_name: "Unranked".into(), peak_icon: None, inventory: vec![], rank_note: String::new(),
        }
    }

    #[test]
    fn unranked_and_ranked_text() {
        let (a, _) = rows(&[pl("a", true, "", 0), pl("b", true, "", 14)], 6, false, true);
        assert_eq!((a[0].rank_name.as_str(), a[0].rr_text.as_str()), ("Unranked", ""));
        assert_eq!((a[1].rank_name.as_str(), a[1].rr_text.as_str()), ("GOLD 3", "45 RR"));
    }

    #[test]
    fn sorted_by_rank_desc_unranked_last_ties_stable() {
        let mut hi = pl("hi", true, "", 20);
        hi.rr = 10;
        let mut hi2 = pl("hi2", true, "", 20);
        hi2.rr = 70;
        let ps = [pl("un", true, "", 0), pl("mid", true, "", 14), hi, hi2, pl("un2", true, "", 0)];
        let (a, _) = rows(&ps, 6, true, true);
        let order: Vec<&str> = a.iter().map(|r| r.puuid.as_str()).collect();
        assert_eq!(order, vec!["hi2", "hi", "mid", "un", "un2"]);
        let (b, _) = rows(&ps, 6, false, true);
        assert_eq!(b[0].puuid, "un", "no sorting keeps lobby order");
    }

    #[test]
    fn party_colour_hidden_when_disabled() {
        let ps = [pl("a", true, "P", 0), pl("b", true, "P", 0)];
        assert!(rows(&ps, 6, false, false).0[0].party_color.is_none());
        assert!(rows(&ps, 6, false, true).0[0].party_color.is_some());
    }

    #[test]
    fn row_carries_note_and_full_inventory() {
        let mut p = pl("a", true, "", 0);
        p.rank_note = "MMR HTTP 400".into();
        p.inventory = (0..21)
            .map(|i| WeaponSkin { weapon: format!("W{i}"), category: "c".into(), skin_name: "s".into(), icon: None, is_standard: true })
            .collect();
        let (a, _) = rows(&[p], 6, false, true);
        assert_eq!(a[0].rank_note, "MMR HTTP 400");
        assert_eq!(a[0].inventory.len(), 21);
        assert_eq!(a[0].puuid, "a");
    }

    #[test]
    fn palette_len_zero_does_not_panic() {
        assert_eq!(party_color_index("x", 0), 0);
    }
}
