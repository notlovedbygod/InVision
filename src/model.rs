use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Offline(String),
    Lobby,
    PreGame,
    InGame,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeaponSkin {
    pub weapon: String,
    pub category: String,
    pub skin_name: String,
    pub icon: Option<String>,
    pub is_standard: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub puuid: String,
    pub is_me: bool,
    pub riot_id: String,
    pub team: String,
    pub is_ally: bool,
    pub party_id: String,
    pub agent_name: String,
    pub agent_icon: Option<String>,
    pub level: u32,
    pub incognito: bool,
    pub tier: u8,
    pub rank_name: String,
    pub rank_icon: Option<String>,
    pub rr: u32,
    pub peak_name: String,
    pub peak_icon: Option<String>,
    pub inventory: Vec<WeaponSkin>,
    /// Why the rank is missing (empty when the rank is known)
    pub rank_note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub status: Status,
    pub map: String,
    pub match_id: String,
    pub players: Vec<Player>,
    /// true when the last poll failed and the data is from an earlier poll
    pub stale: bool,
    pub updated: Option<SystemTime>,
}

impl Snapshot {
    pub fn offline(msg: &str) -> Snapshot {
        Snapshot {
            status: Status::Offline(msg.to_string()),
            map: String::new(),
            match_id: String::new(),
            players: vec![],
            stale: false,
            updated: None,
        }
    }
}
