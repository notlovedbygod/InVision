use crate::assets::Assets;
use crate::inventory::parse_inventory;
use crate::mmr::{parse_mmr, Mmr};
use crate::model::{Player, Snapshot, Status};
use crate::party;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::SystemTime;

pub type Headers = Vec<(String, String)>;

pub trait Http: Send + Sync {
    /// Returns (status, json body). Non-JSON bodies yield Value::Null.
    fn get(&self, url: &str, headers: &Headers) -> Result<(u16, Value), String>;
    fn put(&self, url: &str, headers: &Headers, body: &Value) -> Result<(u16, Value), String>;
}

pub struct ReqwestHttp {
    client: reqwest::blocking::Client,
}

impl ReqwestHttp {
    /// `local=true` accepts the Riot Client's self-signed cert (127.0.0.1 only).
    pub fn new(local: bool) -> ReqwestHttp {
        let mut b = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(4))
            .danger_accept_invalid_certs(local);
        if local {
            b = b.no_proxy(); // lockfile password must never be tunnelled through a proxy
        }
        let client = b.build().expect("http client");
        ReqwestHttp { client }
    }
    fn finish(r: reqwest::Result<reqwest::blocking::Response>) -> Result<(u16, Value), String> {
        let r = r.map_err(|e| e.to_string())?;
        let status = r.status().as_u16();
        let v = r.json::<Value>().unwrap_or(Value::Null);
        Ok((status, v))
    }
    fn apply(mut rb: reqwest::blocking::RequestBuilder, h: &Headers) -> reqwest::blocking::RequestBuilder {
        for (k, v) in h {
            rb = rb.header(k.as_str(), v.as_str());
        }
        rb
    }
}

impl Http for ReqwestHttp {
    fn get(&self, url: &str, h: &Headers) -> Result<(u16, Value), String> {
        Self::finish(Self::apply(self.client.get(url), h).send())
    }
    fn put(&self, url: &str, h: &Headers, body: &Value) -> Result<(u16, Value), String> {
        Self::finish(Self::apply(self.client.put(url), h).json(body).send())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lock {
    pub port: String,
    pub password: String,
}

pub fn parse_lockfile(content: &str) -> Option<Lock> {
    let p: Vec<&str> = content.trim().split(':').collect();
    if p.len() < 4 {
        return None;
    }
    let port: u16 = p[2].parse().ok()?;
    Some(Lock { port: port.to_string(), password: p[3].to_string() })
}

pub fn read_lockfile(path: &Path) -> Option<Lock> {
    parse_lockfile(&std::fs::read_to_string(path).ok()?)
}

pub fn default_lockfile_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_default();
    Path::new(&base).join("Riot Games").join("Riot Client").join("Config").join("lockfile")
}

#[derive(Debug, Clone)]
pub struct Session {
    pub puuid: String,
    pub region: String,
    pub shard: String,
    pub presence_parties: HashMap<String, String>,
    pub headers: Headers,
}

const CLIENT_PLATFORM_JSON: &str = r#"{"platformType": "PC", "platformOS": "Windows", "platformOSVersion": "10.0.22631.1.256.64bit", "platformChipset": "Unknown"}"#;

pub fn shard_for(region: &str) -> String {
    match region {
        "latam" | "br" => "na".into(),
        r => r.to_string(),
    }
}

pub fn local_session(local: &dyn Http, lock: &Lock, client_version: &str) -> Result<Session, String> {
    let auth = B64.encode(format!("riot:{}", lock.password));
    let lh: Headers = vec![("Authorization".into(), format!("Basic {auth}"))];
    let base = format!("https://127.0.0.1:{}", lock.port);

    let (st, ent) = local.get(&format!("{base}/entitlements/v1/token"), &lh)?;
    if st != 200 {
        return Err("Не удалось получить токены из Riot Client".into());
    }
    let puuid = ent.get("subject").and_then(|v| v.as_str()).ok_or("нет subject")?.to_string();
    let access = ent.get("accessToken").and_then(|v| v.as_str()).ok_or("нет accessToken")?;
    let token = ent.get("token").and_then(|v| v.as_str()).ok_or("нет token")?;

    let mut region: Option<String> = None;
    if let Ok((200, sess)) = local.get(&format!("{base}/product-session/v1/external-sessions"), &lh) {
        for v in sess.as_object().into_iter().flat_map(|o| o.values()) {
            if v.get("productId").and_then(|x| x.as_str()) == Some("valorant") {
                region.get_or_insert_with(|| "eu".to_string());
                for arg in v.pointer("/launchConfiguration/arguments").and_then(|a| a.as_array()).into_iter().flatten() {
                    if let Some(r) = arg.as_str().and_then(|a| a.strip_prefix("-ares-deployment=")) {
                        region = Some(r.to_string());
                    }
                }
            }
        }
    }

    let region = region.ok_or("Valorant не запущен")?;
    let mut presence_parties = HashMap::new();
    if let Ok((_, pr)) = local.get(&format!("{base}/chat/v4/presences"), &lh) {
        for p in pr.get("presences").and_then(|p| p.as_array()).into_iter().flatten() {
            if p.get("product").and_then(|x| x.as_str()) != Some("valorant") {
                continue;
            }
            let Some(raw) = p.get("private").and_then(|x| x.as_str()) else { continue };
            let Ok(bytes) = B64.decode(raw) else { continue };
            let Ok(j) = serde_json::from_slice::<Value>(&bytes) else { continue };
            if let (Some(pid), Some(sub)) = (j.get("partyId").and_then(|x| x.as_str()), p.get("puuid").and_then(|x| x.as_str())) {
                if pid != party::NIL_UUID && !pid.is_empty() {
                    presence_parties.insert(sub.to_string(), pid.to_string());
                }
            }
        }
    }

    Ok(Session {
        puuid,
        shard: shard_for(&region),
        region,
        presence_parties,
        headers: vec![
            ("Authorization".into(), format!("Bearer {access}")),
            ("X-Riot-Entitlements-JWT".into(), token.to_string()),
            ("X-Riot-ClientPlatform".into(), B64.encode(CLIENT_PLATFORM_JSON)),
            ("X-Riot-ClientVersion".into(), client_version.to_string()),
            ("Content-Type".into(), "application/json".into()),
        ],
    })
}

#[derive(Default)]
pub struct Cache {
    pub match_id: String,
    pub mmr: HashMap<String, Mmr>,
    pub recent: HashMap<String, HashSet<String>>,
    pub names: HashMap<String, String>,
    /// puuid -> time of the last failed MMR lookup (retry is throttled)
    pub failed: HashMap<String, (std::time::Instant, String)>,
}

const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

impl Cache {
    fn switch_match(&mut self, id: &str) {
        if self.match_id != id {
            self.match_id = id.to_string();
            self.mmr.clear();
            self.recent.clear();
            self.names.clear();
            self.failed.clear();
        }
    }
}

fn trunc(s: String, n: usize) -> String {
    if s.chars().count() <= n {
        s
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

fn fetch_mmr(http: &dyn Http, s: &Session, a: &Assets, puuid: &str, fallback: u8) -> Result<Mmr, String> {
    let url = format!("https://pd.{}.a.pvp.net/mmr/v1/players/{}", s.shard, puuid);
    match http.get(&url, &s.headers) {
        Ok((200, v)) => Ok(parse_mmr(&v, &a.seasons_order, fallback)),
        Ok((code, v)) => Err(format!("MMR HTTP {code} {}", trunc(v.to_string(), 90))),
        Err(e) => Err(trunc(format!("MMR: {e}"), 100)),
    }
}

fn fetch_recent(http: &dyn Http, s: &Session, puuid: &str) -> Option<HashSet<String>> {
    let url = format!("https://pd.{}.a.pvp.net/match-history/v1/history/{}?startIndex=0&endIndex=3", s.shard, puuid);
    match http.get(&url, &s.headers) {
        Ok((200, v)) => Some(
            v.get("History")
                .and_then(|h| h.as_array())
                .into_iter()
                .flatten()
                .filter_map(|m| m.get("MatchID").and_then(|x| x.as_str()).map(String::from))
                .collect(),
        ),
        _ => None,
    }
}

fn par_map<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let mut out = Vec::new();
    for chunk in chunked(items, 10) {
        let fr = &f;
        std::thread::scope(|sc| {
            let hs: Vec<_> = chunk.into_iter().map(|i| sc.spawn(move || fr(i))).collect();
            out.extend(hs.into_iter().map(|h| h.join().expect("worker")));
        });
    }
    out
}

fn chunked<T>(mut v: Vec<T>, n: usize) -> Vec<Vec<T>> {
    let mut out = vec![];
    while !v.is_empty() {
        let rest = if v.len() > n { v.split_off(n) } else { vec![] };
        out.push(std::mem::replace(&mut v, rest));
    }
    out
}

fn loadout_items(entries: &Value) -> (HashMap<String, Value>, Vec<Value>) {
    let mut by_subject = HashMap::new();
    let mut ordered = vec![];
    for e in entries.get("Loadouts").and_then(|l| l.as_array()).into_iter().flatten() {
        let items = e
            .pointer("/Loadout/Items")
            .or_else(|| e.get("Items"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        if let Some(sub) = e.get("Subject").or_else(|| e.pointer("/Loadout/Subject")).and_then(|x| x.as_str()) {
            by_subject.insert(sub.to_string(), items.clone());
        }
        ordered.push(items);
    }
    (by_subject, ordered)
}

/// None when the name-service call failed (so callers keep what they had).
fn names(http: &dyn Http, s: &Session, puuids: &[String]) -> Option<HashMap<String, String>> {
    let url = format!("https://pd.{}.a.pvp.net/name-service/v2/players", s.shard);
    let mut m = HashMap::new();
    if let Ok((200, v)) = http.put(&url, &s.headers, &json!(puuids)) {
        for n in v.as_array().into_iter().flatten() {
            if let (Some(sub), Some(g), Some(t)) = (
                n.get("Subject").and_then(|x| x.as_str()),
                n.get("GameName").and_then(|x| x.as_str()),
                n.get("TagLine").and_then(|x| x.as_str()),
            ) {
                if !g.is_empty() {
                    m.insert(sub.to_string(), format!("{g}#{t}"));
                }
            }
        }
        return Some(m);
    }
    None
}

struct RawPlayers {
    players: Vec<Value>,
    loadouts: Value,
    map: String,
    status: Status,
    force_team: Option<&'static str>,
}

pub fn build_snapshot(http: &dyn Http, s: &Session, a: &Assets, cache: &mut Cache) -> Result<Snapshot, String> {
    let glz = format!("https://glz-{}-1.{}.a.pvp.net", s.region, s.shard);

    fn ok_or_err(what: &str, r: (u16, Value)) -> Result<Value, String> {
        if r.0 == 200 {
            Ok(r.1)
        } else {
            Err(format!("{what}: HTTP {}", r.0))
        }
    }

    let core = http.get(&format!("{glz}/core-game/v1/players/{}", s.puuid), &s.headers)?;
    if core.0 != 200 && core.0 != 404 {
        return Err(format!("core-game: HTTP {}", core.0));
    }
    let (match_id, raw) = if let (200, Some(id)) = (core.0, core.1.get("MatchID").and_then(|x| x.as_str())) {
        let id = id.to_string();
        let info = ok_or_err("core-game match", http.get(&format!("{glz}/core-game/v1/matches/{id}"), &s.headers)?)?;
        let lo = ok_or_err("core-game loadouts", http.get(&format!("{glz}/core-game/v1/matches/{id}/loadouts"), &s.headers)?)?;
        let raw = RawPlayers {
            players: info.get("Players").and_then(|p| p.as_array()).cloned().unwrap_or_default(),
            loadouts: lo,
            map: map_name(&info),
            status: Status::InGame,
            force_team: None,
        };
        (id, raw)
    } else {
        let pre = http.get(&format!("{glz}/pregame/v1/players/{}", s.puuid), &s.headers)?;
        if pre.0 != 200 && pre.0 != 404 {
            return Err(format!("pregame: HTTP {}", pre.0));
        }
        if let (200, Some(id)) = (pre.0, pre.1.get("MatchID").and_then(|x| x.as_str())) {
            let id = id.to_string();
            let info = ok_or_err("pregame match", http.get(&format!("{glz}/pregame/v1/matches/{id}"), &s.headers)?)?;
            let lo = ok_or_err("pregame loadouts", http.get(&format!("{glz}/pregame/v1/matches/{id}/loadouts"), &s.headers)?)?;
            let raw = RawPlayers {
                players: info.pointer("/AllyTeam/Players").and_then(|p| p.as_array()).cloned().unwrap_or_default(),
                loadouts: lo,
                map: map_name(&info),
                status: Status::PreGame,
                force_team: Some("Blue"),
            };
            (id, raw)
        } else {
            return Ok(Snapshot {
                status: Status::Lobby,
                map: String::new(),
                match_id: String::new(),
                players: vec![],
                stale: false,
                updated: Some(SystemTime::now()),
            });
        }
    };

    cache.switch_match(&match_id);
    let puuids: Vec<String> = raw.players.iter().filter_map(|p| p.get("Subject").and_then(|x| x.as_str()).map(String::from)).collect();
    let missing: Vec<String> = puuids.iter().filter(|p| !cache.names.contains_key(*p)).cloned().collect();
    if !missing.is_empty() {
        if let Some(found) = names(http, s, &missing) {
            for p in &missing {
                // players the service did not return stay "Скрыт" for the rest of the match
                cache.names.insert(p.clone(), found.get(p).cloned().unwrap_or_else(|| "Скрыт".into()));
            }
        }
    }
    let name_map = &cache.names;
    let (by_subject, ordered) = loadout_items(&raw.loadouts);

    // MMR for players not cached yet, in parallel
    let todo: Vec<(String, u8)> = raw
        .players
        .iter()
        .filter_map(|p| {
            let sub = p.get("Subject")?.as_str()?.to_string();
            if cache.mmr.contains_key(&sub) {
                return None;
            }
            if cache.failed.get(&sub).map_or(false, |(t, _)| t.elapsed() < RETRY_AFTER) {
                return None;
            }
            let fb = p.pointer("/SeasonalBadgeInfo/Rank").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
            Some((sub, fb))
        })
        .collect();
    let fetched = par_map(todo, |(sub, fb)| {
        let m = fetch_mmr(http, s, a, &sub, fb);
        (sub, fb, m)
    });
    let mut transient: HashMap<String, Mmr> = HashMap::new();
    for (sub, fb, m) in fetched {
        match m {
            Ok(m) => {
                cache.failed.remove(&sub);
                cache.mmr.insert(sub, m);
            }
            Err(e) => {
                cache.failed.insert(sub.clone(), (std::time::Instant::now(), e));
                let f = if fb >= 3 { Mmr { tier: fb, rr: 0, peak: fb } } else { Mmr::default() };
                transient.insert(sub, f);
            }
        }
    }

    let my_team = raw
        .players
        .iter()
        .find(|p| p.get("Subject").and_then(|x| x.as_str()).map_or(false, |x| x.eq_ignore_ascii_case(&s.puuid)))
        .and_then(|p| p.get("TeamID").and_then(|x| x.as_str()))
        .unwrap_or("Blue")
        .to_string();

    let mut players: Vec<Player> = vec![];
    for (idx, p) in raw.players.iter().enumerate() {
        let Some(sub) = p.get("Subject").and_then(|x| x.as_str()) else { continue };
        let team = raw.force_team.map(String::from).unwrap_or_else(|| p.get("TeamID").and_then(|x| x.as_str()).unwrap_or("Blue").to_string());
        let char_id = p.get("CharacterID").and_then(|x| x.as_str()).unwrap_or("").to_lowercase();
        let agent = a.agents.get(&char_id);
        let fb = p.pointer("/SeasonalBadgeInfo/Rank").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
        let mmr = cache
            .mmr
            .get(sub)
            .or_else(|| transient.get(sub))
            .copied()
            .unwrap_or(if fb >= 3 { Mmr { tier: fb, rr: 0, peak: fb } } else { Mmr::default() });
        let items = by_subject
            .get(sub)
            .cloned()
            .or_else(|| if by_subject.is_empty() { ordered.get(idx).cloned() } else { None })
            .unwrap_or_else(|| json!({}));
        let tier = a.tiers.get(&mmr.tier);
        let peak = a.tiers.get(&mmr.peak);
        players.push(Player {
            puuid: sub.to_string(),
            is_me: sub.eq_ignore_ascii_case(&s.puuid),
            riot_id: name_map.get(sub).cloned().unwrap_or_else(|| "Скрыт".into()),
            is_ally: team == my_team,
            team,
            party_id: p.get("PartyID").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            agent_name: agent.map(|x| x.name.clone()).unwrap_or_else(|| if raw.status == Status::PreGame { "Selecting...".into() } else { "Unknown".into() }),
            agent_icon: agent.and_then(|x| x.icon.clone()),
            level: p.pointer("/PlayerIdentity/AccountLevel").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            incognito: p.pointer("/PlayerIdentity/Incognito").and_then(|x| x.as_bool()).unwrap_or(false),
            tier: mmr.tier,
            rank_name: tier.map(|t| t.name.clone()).unwrap_or_else(|| "Unranked".into()),
            rank_icon: tier.and_then(|t| t.icon.clone()),
            rr: mmr.rr,
            peak_name: peak.map(|t| t.name.clone()).unwrap_or_else(|| "Unranked".into()),
            peak_icon: peak.and_then(|t| t.icon.clone()),
            inventory: parse_inventory(&items, a),
            rank_note: if cache.mmr.contains_key(sub) {
                if mmr.tier < 3 { "нет ранга в данных MMR".to_string() } else { String::new() }
            } else {
                cache.failed.get(sub).map(|(_, e)| e.clone()).unwrap_or_default()
            },
        });
    }

    // parties
    party::resolve_direct(&mut players, &s.presence_parties);
    let unknown: Vec<String> = party::unknown_puuids(&players)
        .into_iter()
        .filter(|u| !cache.recent.contains_key(u))
        .collect();
    for (sub, r) in par_map(unknown, |u| {
        let r = fetch_recent(http, s, &u);
        (u, r)
    }) {
        if let Some(r) = r {
            cache.recent.insert(sub, r);
        }
    }
    party::group_by_shared_matches(&mut players, &cache.recent);

    Ok(Snapshot { status: raw.status, map: raw.map, match_id, players, stale: false, updated: Some(SystemTime::now()) })
}

fn map_name(info: &Value) -> String {
    info.get("MapID").and_then(|x| x.as_str()).unwrap_or("").rsplit('/').next().unwrap_or("").to_string()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::assets::{Agent, Tier};
    use std::sync::Mutex;

    pub struct Fake {
        pub routes: Mutex<HashMap<String, (u16, Value)>>,
        pub fail_all: bool,
    }
    impl Fake {
        pub fn new(routes: Vec<(&str, u16, Value)>) -> Fake {
            Fake { routes: Mutex::new(routes.into_iter().map(|(u, c, v)| (u.to_string(), (c, v))).collect()), fail_all: false }
        }
        fn look(&self, url: &str) -> Result<(u16, Value), String> {
            if self.fail_all {
                return Err("timeout".into());
            }
            Ok(self.routes.lock().unwrap().get(url).cloned().unwrap_or((404, Value::Null)))
        }
    }
    impl Http for Fake {
        fn get(&self, url: &str, _: &Headers) -> Result<(u16, Value), String> {
            self.look(url)
        }
        fn put(&self, url: &str, _: &Headers, _: &Value) -> Result<(u16, Value), String> {
            self.look(url)
        }
    }

    pub fn session() -> Session {
        Session { puuid: "me".into(), region: "eu".into(), shard: "eu".into(), presence_parties: HashMap::new(), headers: vec![] }
    }
    pub fn assets() -> Assets {
        let mut a = Assets::default();
        a.agents.insert("jett-id".into(), Agent { name: "Jett".into(), icon: Some("jett.png".into()) });
        a.tiers.insert(14, Tier { name: "GOLD 3".into(), icon: Some("g3.png".into()) });
        a.tiers.insert(20, Tier { name: "DIAMOND 3".into(), icon: Some("d3.png".into()) });
        a
    }

    const GLZ: &str = "https://glz-eu-1.eu.a.pvp.net";
    const PD: &str = "https://pd.eu.a.pvp.net";

    fn ingame_routes() -> Vec<(&'static str, u16, Value)> {
        // leak strings so the helper can return &'static str keys
        let s = |x: String| -> &'static str { Box::leak(x.into_boxed_str()) };
        vec![
            (s(format!("{GLZ}/core-game/v1/players/me")), 200, json!({"MatchID":"m1"})),
            (s(format!("{GLZ}/core-game/v1/matches/m1")), 200, json!({"MapID":"/Game/Maps/Ascent/Ascent","Players":[
                {"Subject":"me","TeamID":"Blue","CharacterID":"JETT-ID","PlayerIdentity":{"AccountLevel":50,"Incognito":false}},
                {"Subject":"foe","TeamID":"Red","CharacterID":"","PlayerIdentity":{"AccountLevel":10,"Incognito":true},"SeasonalBadgeInfo":{"Rank":14}}]})),
            (s(format!("{GLZ}/core-game/v1/matches/m1/loadouts")), 200, json!({"Loadouts":[]})),
            (s(format!("{PD}/name-service/v2/players")), 200, json!([{"Subject":"me","GameName":"Lic","TagLine":"001"}])),
            (s(format!("{PD}/mmr/v1/players/me")), 200, json!({"LatestCompetitiveUpdate":{"TierAfterUpdate":20,"RankedRatingAfterUpdate":77}})),
            (s(format!("{PD}/mmr/v1/players/foe")), 404, Value::Null),
        ]
    }

    #[test]
    fn ingame_returns_both_teams_with_is_ally_and_hidden_name() {
        let mut c = Cache::default();
        let snap = build_snapshot(&Fake::new(ingame_routes()), &session(), &assets(), &mut c).unwrap();
        assert_eq!(snap.status, Status::InGame);
        assert_eq!(snap.map, "Ascent");
        assert_eq!(snap.players.len(), 2);
        let me = &snap.players[0];
        assert!(me.is_me && me.is_ally);
        assert_eq!((me.riot_id.as_str(), me.agent_name.as_str(), me.rank_name.as_str(), me.rr), ("Lic#001", "Jett", "DIAMOND 3", 77));
        let foe = &snap.players[1];
        assert!(!foe.is_ally && foe.incognito);
        assert_eq!(foe.riot_id, "Скрыт");
        assert_eq!(foe.agent_name, "Unknown");
        assert_eq!(foe.rank_name, "GOLD 3", "uses SeasonalBadgeInfo fallback when MMR 404");
    }

    #[test]
    fn pregame_only_ally_team() {
        let s = |x: String| -> &'static str { Box::leak(x.into_boxed_str()) };
        let f = Fake::new(vec![
            (s(format!("{GLZ}/core-game/v1/players/me")), 404, Value::Null),
            (s(format!("{GLZ}/pregame/v1/players/me")), 200, json!({"MatchID":"p1"})),
            (s(format!("{GLZ}/pregame/v1/matches/p1")), 200, json!({"MapID":"/x/Bind","AllyTeam":{"Players":[{"Subject":"me","CharacterID":""}]}})),
            (s(format!("{GLZ}/pregame/v1/matches/p1/loadouts")), 200, json!({"Loadouts":[]})),
        ]);
        let snap = build_snapshot(&f, &session(), &assets(), &mut Cache::default()).unwrap();
        assert_eq!(snap.status, Status::PreGame);
        assert_eq!(snap.players.len(), 1);
        assert_eq!(snap.players[0].agent_name, "Selecting...");
        assert_eq!(snap.players[0].rank_name, "Unranked");
    }

    #[test]
    fn lobby_when_no_match() {
        let f = Fake::new(vec![]);
        let snap = build_snapshot(&f, &session(), &assets(), &mut Cache::default()).unwrap();
        assert_eq!(snap.status, Status::Lobby);
    }

    #[test]
    fn network_error_is_err_not_panic() {
        let mut f = Fake::new(vec![]);
        f.fail_all = true;
        assert!(build_snapshot(&f, &session(), &assets(), &mut Cache::default()).is_err());
    }

    #[test]
    fn cache_cleared_on_new_match_id() {
        let mut c = Cache::default();
        c.match_id = "old".into();
        c.mmr.insert("x".into(), Mmr::default());
        build_snapshot(&Fake::new(ingame_routes()), &session(), &assets(), &mut c).unwrap();
        assert_eq!(c.match_id, "m1");
        assert!(!c.mmr.contains_key("x"));
    }

    fn routes_with(core: u16) -> Vec<(&'static str, u16, Value)> {
        let s = |x: String| -> &'static str { Box::leak(x.into_boxed_str()) };
        vec![(s(format!("{GLZ}/core-game/v1/players/me")), core, Value::Null)]
    }

    #[test]
    fn server_error_is_err_not_lobby() {
        for code in [400u16, 429, 500] {
            let r = build_snapshot(&Fake::new(routes_with(code)), &session(), &assets(), &mut Cache::default());
            assert!(r.is_err(), "core-game {code} must not look like lobby");
        }
    }

    #[test]
    fn match_info_failure_is_err() {
        let mut r = ingame_routes();
        r[1].1 = 500;
        assert!(build_snapshot(&Fake::new(r), &session(), &assets(), &mut Cache::default()).is_err());
    }

    #[test]
    fn names_cached_per_match_and_survive_name_service_failure() {
        let mut c = Cache::default();
        build_snapshot(&Fake::new(ingame_routes()), &session(), &assets(), &mut c).unwrap();
        let mut r = ingame_routes();
        r[3].1 = 500; // name-service now fails
        let snap = build_snapshot(&Fake::new(r), &session(), &assets(), &mut c).unwrap();
        assert_eq!(snap.players[0].riot_id, "Lic#001");
    }

    #[test]
    fn failed_mmr_not_refetched_every_tick() {
        let mut c = Cache::default();
        let f = Fake::new(ingame_routes());
        build_snapshot(&f, &session(), &assets(), &mut c).unwrap();
        assert!(c.failed.contains_key("foe"), "failed lookup is remembered");
        // endpoint recovers immediately, but retry is throttled
        f.routes.lock().unwrap().insert(format!("{PD}/mmr/v1/players/foe"), (200, json!({"LatestCompetitiveUpdate":{"TierAfterUpdate":20,"RankedRatingAfterUpdate":1}})));
        let snap = build_snapshot(&f, &session(), &assets(), &mut c).unwrap();
        assert_eq!(snap.players[1].rank_name, "GOLD 3");
    }

    #[test]
    fn failed_mmr_reports_reason_on_player() {
        let mut c = Cache::default();
        let snap = build_snapshot(&Fake::new(ingame_routes()), &session(), &assets(), &mut c).unwrap();
        assert!(snap.players[1].rank_note.starts_with("MMR HTTP 404"), "got {:?}", snap.players[1].rank_note);
        assert_eq!(snap.players[0].rank_note, "");
    }

    #[test]
    fn mmr_without_rank_data_says_so() {
        let mut r = ingame_routes();
        r[4].2 = json!({"QueueSkills":{"competitive":{"SeasonalInfoBySeasonID":{}}}});
        let snap = build_snapshot(&Fake::new(r), &session(), &assets(), &mut Cache::default()).unwrap();
        assert_eq!(snap.players[0].tier, 0);
        assert!(snap.players[0].rank_note.contains("нет ранга"));
    }

    #[test]
    fn shard_mapping() {
        assert_eq!(shard_for("latam"), "na");
        assert_eq!(shard_for("br"), "na");
        assert_eq!(shard_for("eu"), "eu");
        assert_eq!(shard_for("ap"), "ap");
    }

    #[test]
    fn no_valorant_session_means_offline_error() {
        let local = Fake::new(vec![
            ("https://127.0.0.1:5555/entitlements/v1/token", 200, json!({"subject":"me","accessToken":"a","token":"t"})),
            ("https://127.0.0.1:5555/product-session/v1/external-sessions", 200, json!({})),
        ]);
        let lock = Lock { port: "5555".into(), password: "pw".into() };
        assert!(local_session(&local, &lock, "v").is_err());
    }

    #[test]
    fn latam_session_uses_na_shard() {
        let local = Fake::new(vec![
            ("https://127.0.0.1:5555/entitlements/v1/token", 200, json!({"subject":"me","accessToken":"a","token":"t"})),
            ("https://127.0.0.1:5555/product-session/v1/external-sessions", 200, json!({"x":{"productId":"valorant","launchConfiguration":{"arguments":["-ares-deployment=latam"]}}})),
        ]);
        let lock = Lock { port: "5555".into(), password: "pw".into() };
        let s = local_session(&local, &lock, "v").unwrap();
        assert_eq!((s.region.as_str(), s.shard.as_str()), ("latam", "na"));
    }

    #[test]
    fn lockfile_rejects_non_numeric_port() {
        assert!(parse_lockfile("Riot Client:1:1@evil.com:pw:https").is_none());
        assert!(parse_lockfile("Riot Client:1:99999:pw:https").is_none());
    }

    #[test]
    fn lockfile_parse_and_missing() {
        assert_eq!(
            parse_lockfile("Riot Client:1234:5555:secret:https\n"),
            Some(Lock { port: "5555".into(), password: "secret".into() })
        );
        assert!(parse_lockfile("garbage").is_none());
        assert!(read_lockfile(Path::new("/definitely/not/here")).is_none());
    }
}
