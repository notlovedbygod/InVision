use crate::assets::Assets;
use crate::model::{Snapshot, Status};
use crate::riot::{self, build_snapshot, local_session, Cache, Http, ReqwestHttp};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One poll tick. On a transient failure keeps the previous snapshot, flagged stale.
pub fn next_snapshot(
    local: &dyn Http,
    remote: &dyn Http,
    lockfile: &Path,
    assets: &Assets,
    cache: &mut Cache,
    prev: &Snapshot,
) -> Snapshot {
    let Some(lock) = riot::read_lockfile(lockfile) else {
        return Snapshot::offline("Игра не запущена (lockfile не найден)");
    };
    let session = match local_session(local, &lock, &assets.version) {
        Ok(s) => s,
        Err(e) => return Snapshot::offline(&e),
    };
    match build_snapshot(remote, &session, assets, cache) {
        Ok(s) => s,
        Err(_) => {
            if matches!(prev.status, Status::Offline(_)) {
                Snapshot::offline("Нет связи с серверами Riot")
            } else {
                Snapshot { stale: true, ..prev.clone() }
            }
        }
    }
}

pub fn spawn(
    assets: Arc<Assets>,
    state: Arc<Mutex<Snapshot>>,
    repaint: Box<dyn Fn() + Send>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let local = ReqwestHttp::new(true);
        let remote = ReqwestHttp::new(false);
        let path = riot::default_lockfile_path();
        let mut cache = Cache::default();
        loop {
            let prev = state.lock().unwrap().clone();
            let next = next_snapshot(&local, &remote, &path, &assets, &mut cache, &prev);
            *state.lock().unwrap() = next;
            repaint();
            std::thread::sleep(Duration::from_secs(3));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::riot::tests::{assets, Fake};
    use serde_json::{json, Value};

    fn lockfile() -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("ovl-lock-{}-{}", std::process::id(), n));
        std::fs::write(&p, "Riot Client:1:5555:pw:https").unwrap();
        p
    }
    fn local_ok() -> Fake {
        Fake::new(vec![
            ("https://127.0.0.1:5555/entitlements/v1/token", 200, json!({"subject":"me","accessToken":"a","token":"t"})),
            ("https://127.0.0.1:5555/product-session/v1/external-sessions", 200, json!({"x":{"productId":"valorant","launchConfiguration":{"arguments":["-ares-deployment=eu"]}}})),
        ])
    }

    #[test]
    fn offline_when_no_lockfile() {
        let s = next_snapshot(&Fake::new(vec![]), &Fake::new(vec![]), Path::new("/nope/lockfile"), &assets(), &mut Cache::default(), &Snapshot::offline(""));
        assert!(matches!(s.status, Status::Offline(_)));
    }

    #[test]
    fn lobby_when_connected_without_match() {
        let s = next_snapshot(&local_ok(), &Fake::new(vec![]), &lockfile(), &assets(), &mut Cache::default(), &Snapshot::offline(""));
        assert_eq!(s.status, Status::Lobby);
    }

    #[test]
    fn marks_stale_on_remote_error_and_keeps_players() {
        let mut remote = Fake::new(vec![]);
        remote.fail_all = true;
        let mut prev = Snapshot::offline("");
        prev.status = Status::InGame;
        prev.map = "Ascent".into();
        let s = next_snapshot(&local_ok(), &remote, &lockfile(), &assets(), &mut Cache::default(), &prev);
        assert!(s.stale);
        assert_eq!(s.map, "Ascent");
        assert_eq!(s.status, Status::InGame);
    }

    #[test]
    fn offline_when_token_request_fails() {
        let local = Fake::new(vec![("https://127.0.0.1:5555/entitlements/v1/token", 500, Value::Null)]);
        let s = next_snapshot(&local, &Fake::new(vec![]), &lockfile(), &assets(), &mut Cache::default(), &Snapshot::offline(""));
        assert!(matches!(s.status, Status::Offline(_)));
    }
}
