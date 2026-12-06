//! K/D over a player's last competitive matches, loaded lazily (only when their card is opened).
use crate::riot::{Http, Session};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Kd {
    pub kills: u32,
    pub deaths: u32,
    pub matches: u32,
}

impl Kd {
    pub fn ratio(&self) -> f32 {
        self.kills as f32 / self.deaths.max(1) as f32
    }
    /// "1.24" or "—" when there is no competitive match.
    pub fn short(&self) -> String {
        if self.matches == 0 {
            "—".into()
        } else {
            format!("{:.2}", self.ratio())
        }
    }
}

/// Sums kills/deaths of `puuid` over their last `last` competitive matches. Matches whose details
/// cannot be loaded are skipped; a failing history request is an error.
pub fn fetch_kd(http: &dyn Http, s: &Session, puuid: &str, last: u32) -> Result<Kd, String> {
    let pd = format!("https://pd.{}.a.pvp.net", s.shard);
    let url = format!("{pd}/match-history/v1/history/{puuid}?startIndex=0&endIndex={last}&queue=competitive");
    let hist = match http.get(&url, &s.headers)? {
        (200, v) => v,
        (code, _) => return Err(format!("история матчей: HTTP {code}")),
    };
    let ids: Vec<String> = hist
        .get("History")
        .and_then(|h| h.as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("MatchID").and_then(|x| x.as_str()).map(String::from))
        .collect();
    let mut kd = Kd::default();
    for id in ids {
        let Ok((200, det)) = http.get(&format!("{pd}/match-details/v1/matches/{id}"), &s.headers) else { continue };
        let me = det
            .get("players")
            .and_then(|p| p.as_array())
            .into_iter()
            .flatten()
            .find(|p| p.get("subject").and_then(|x| x.as_str()) == Some(puuid));
        if let Some(stats) = me.and_then(|p| p.get("stats")) {
            let n = |k: &str| stats.get(k).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            kd.kills += n("kills");
            kd.deaths += n("deaths");
            kd.matches += 1;
        }
    }
    Ok(kd)
}

#[derive(Debug, Clone, PartialEq)]
pub enum KdState {
    Loading,
    Done(Kd),
    Failed(String),
}

pub type Loader = Arc<dyn Fn(&str) -> Result<Kd, String> + Send + Sync>;

#[derive(Default)]
struct Inner {
    match_id: String,
    map: HashMap<String, KdState>,
}

#[derive(Clone)]
pub struct KdStore {
    loader: Loader,
    inner: Arc<Mutex<Inner>>,
}

impl KdStore {
    pub fn new(loader: Loader) -> KdStore {
        KdStore { loader, inner: Arc::new(Mutex::new(Inner::default())) }
    }
    /// A different match id forgets everything loaded so far.
    pub fn set_match(&self, id: &str) {
        let mut g = self.inner.lock().unwrap();
        if g.match_id != id {
            g.match_id = id.to_string();
            g.map.clear();
        }
    }

    pub fn get(&self, puuid: &str) -> Option<KdState> {
        self.inner.lock().unwrap().map.get(puuid).cloned()
    }

    /// Starts loading unless it is already loaded or in flight (a failed load is retried).
    /// `done` runs after the result is stored (or dropped because the match changed).
    pub fn request(&self, puuid: &str, done: Box<dyn Fn() + Send>) {
        let match_id = {
            let mut g = self.inner.lock().unwrap();
            if matches!(g.map.get(puuid), Some(KdState::Loading | KdState::Done(_))) {
                return;
            }
            g.map.insert(puuid.to_string(), KdState::Loading);
            g.match_id.clone()
        };
        let (loader, inner, puuid) = (self.loader.clone(), self.inner.clone(), puuid.to_string());
        std::thread::spawn(move || {
            let st = match loader(&puuid) {
                Ok(kd) => KdState::Done(kd),
                Err(e) => KdState::Failed(e),
            };
            {
                let mut g = inner.lock().unwrap();
                if g.match_id == match_id {
                    g.map.insert(puuid, st);
                }
            }
            done();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::riot::tests::{session, Fake};
    use serde_json::json;
    use std::sync::mpsc;
    use std::time::Duration;

    const PD: &str = "https://pd.eu.a.pvp.net";

    #[test]
    fn ratio_and_text() {
        assert_eq!(Kd { kills: 30, deaths: 20, matches: 2 }.short(), "1.50");
        assert_eq!(Kd { kills: 7, deaths: 0, matches: 1 }.short(), "7.00");
        assert_eq!(Kd::default().short(), "—");
    }

    #[test]
    fn sums_kills_and_deaths_over_competitive_matches() {
        let hist = format!("{PD}/match-history/v1/history/p1?startIndex=0&endIndex=5&queue=competitive");
        let m = |id: &str| format!("{PD}/match-details/v1/matches/{id}");
        let fake = Fake::new(vec![
            (hist.as_str(), 200, json!({"History":[{"MatchID":"a"},{"MatchID":"b"},{"MatchID":"broken"}]})),
            (m("a").as_str(), 200, json!({"players":[
                {"subject":"p1","stats":{"kills":20,"deaths":10}},
                {"subject":"x","stats":{"kills":99,"deaths":1}}]})),
            (m("b").as_str(), 200, json!({"players":[{"subject":"p1","stats":{"kills":10,"deaths":20}}]})),
        ]);
        let kd = fetch_kd(&fake, &session(), "p1", 5).unwrap();
        assert_eq!(kd, Kd { kills: 30, deaths: 30, matches: 2 });
    }

    #[test]
    fn history_error_is_err() {
        assert!(fetch_kd(&Fake::new(vec![]), &session(), "p1", 5).is_err());
    }

    fn store(delay_ms: u64) -> KdStore {
        KdStore::new(Arc::new(move |p: &str| {
            std::thread::sleep(Duration::from_millis(delay_ms));
            if p == "bad" {
                Err("boom".into())
            } else {
                Ok(Kd { kills: 10, deaths: 5, matches: 1 })
            }
        }))
    }

    fn wait(st: &KdStore, p: &str) -> Option<KdState> {
        let (tx, rx) = mpsc::channel();
        st.request(p, Box::new(move || {
            let _ = tx.send(());
        }));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        st.get(p)
    }

    #[test]
    fn loads_on_request_and_caches() {
        let st = store(0);
        st.set_match("m1");
        assert_eq!(st.get("p"), None);
        assert_eq!(wait(&st, "p"), Some(KdState::Done(Kd { kills: 10, deaths: 5, matches: 1 })));
        assert_eq!(wait(&st, "bad"), Some(KdState::Failed("boom".into())));
    }

    #[test]
    fn loading_state_while_in_flight_and_no_duplicate_request() {
        let st = store(150);
        st.set_match("m1");
        let (tx, rx) = mpsc::channel::<()>();
        let tx2 = tx.clone();
        st.request("p", Box::new(move || {
            let _ = tx.send(());
        }));
        st.request("p", Box::new(move || {
            let _ = tx2.send(());
        }));
        assert_eq!(st.get("p"), Some(KdState::Loading));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "second request must not start another load");
    }

    #[test]
    fn new_match_clears_and_drops_late_results() {
        let st = store(100);
        st.set_match("m1");
        let (tx, rx) = mpsc::channel();
        st.request("p", Box::new(move || {
            let _ = tx.send(());
        }));
        st.set_match("m2");
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(st.get("p"), None, "result of the previous match must not leak into the new one");
        st.set_match("m2");
        assert_eq!(st.get("p"), None);
    }
}
