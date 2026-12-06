use crate::model::Player;
use std::collections::{HashMap, HashSet};

pub const NIL_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// Players whose party is still unknown after direct + presence lookup
/// (callers fetch recent matches only for these).
pub fn resolve_direct(players: &mut [Player], presence: &HashMap<String, String>) {
    for p in players.iter_mut() {
        if p.party_id.is_empty() || p.party_id == NIL_UUID {
            p.party_id = presence.get(&p.puuid).cloned().unwrap_or_default();
        }
    }
}

pub fn unknown_puuids(players: &[Player]) -> Vec<String> {
    let u: Vec<String> = players.iter().filter(|p| p.party_id.is_empty()).map(|p| p.puuid.clone()).collect();
    if u.len() > 1 {
        u
    } else {
        vec![]
    }
}

/// Teammates (same team) who share a recent match id are grouped.
pub fn group_by_shared_matches(players: &mut [Player], recent: &HashMap<String, HashSet<String>>) {
    let idx: Vec<usize> = (0..players.len()).filter(|&i| players[i].party_id.is_empty()).collect();
    for a in 0..idx.len() {
        let i = idx[a];
        let Some(m1) = recent.get(&players[i].puuid) else { continue };
        if m1.is_empty() {
            continue;
        }
        for &j in &idx[a + 1..] {
            if players[i].team != players[j].team {
                continue;
            }
            let Some(m2) = recent.get(&players[j].puuid) else { continue };
            let mut shared: Vec<&String> = m1.intersection(m2).collect();
            if shared.is_empty() {
                continue;
            }
            shared.sort();
            let gid = if !players[i].party_id.is_empty() {
                players[i].party_id.clone()
            } else if !players[j].party_id.is_empty() {
                players[j].party_id.clone()
            } else {
                format!("shared-{}", shared[0])
            };
            players[i].party_id = gid.clone();
            players[j].party_id = gid;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn pl(puuid: &str, team: &str, party: &str) -> Player {
        Player {
            puuid: puuid.into(), is_me: false, riot_id: puuid.into(), team: team.into(), is_ally: true,
            party_id: party.into(), agent_name: String::new(), agent_icon: None, level: 0, incognito: false,
            tier: 0, rank_name: String::new(), rank_icon: None, rr: 0, peak_name: String::new(),
            peak_icon: None, inventory: vec![], rank_note: String::new(),
        }
    }

    fn recent(pairs: &[(&str, &[&str])]) -> HashMap<String, HashSet<String>> {
        pairs.iter().map(|(p, m)| (p.to_string(), m.iter().map(|s| s.to_string()).collect())).collect()
    }

    #[test]
    fn nil_party_uuid_ignored_and_presence_used() {
        let mut v = vec![pl("a", "Blue", NIL_UUID), pl("b", "Blue", "P1")];
        let pres = HashMap::from([("a".to_string(), "PX".to_string())]);
        resolve_direct(&mut v, &pres);
        assert_eq!(v[0].party_id, "PX");
        assert_eq!(v[1].party_id, "P1");
    }

    #[test]
    fn shared_match_groups_teammates() {
        let mut v = vec![pl("a", "Blue", ""), pl("b", "Blue", ""), pl("c", "Blue", "")];
        group_by_shared_matches(&mut v, &recent(&[("a", &["m2", "m1"]), ("b", &["m1"]), ("c", &["m9"])]));
        assert_eq!(v[0].party_id, "shared-m1");
        assert_eq!(v[1].party_id, "shared-m1");
        assert_eq!(v[2].party_id, "");
    }

    #[test]
    fn different_teams_never_grouped() {
        let mut v = vec![pl("a", "Blue", ""), pl("b", "Red", "")];
        group_by_shared_matches(&mut v, &recent(&[("a", &["m1"]), ("b", &["m1"])]));
        assert!(v[0].party_id.is_empty() && v[1].party_id.is_empty());
    }

    #[test]
    fn unknown_needs_at_least_two() {
        let v = vec![pl("a", "Blue", ""), pl("b", "Blue", "P")];
        assert!(unknown_puuids(&v).is_empty());
    }
}
