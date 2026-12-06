use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub name: String,
    pub icon: Option<String>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Tier {
    pub name: String,
    pub icon: Option<String>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub name: String,
    pub icon: Option<String>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Chroma {
    pub skin_name: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Assets {
    pub agents: HashMap<String, Agent>,
    pub tiers: HashMap<u8, Tier>,
    pub weapons: HashMap<String, Named>,
    pub skins: HashMap<String, Named>,
    pub levels: HashMap<String, Named>,
    pub chromas: HashMap<String, Chroma>,
    pub buddies: HashMap<String, Named>,
    pub seasons_order: Vec<String>,
    pub version: String,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(|x| x.to_string())
}
fn data(v: &Value) -> &[Value] {
    v.get("data").and_then(|d| d.as_array()).map(|a| a.as_slice()).unwrap_or(&[])
}
fn id(v: &Value) -> Option<String> {
    s(v, "uuid").map(|u| u.to_lowercase())
}

pub fn parse_version(v: &Value) -> Option<String> {
    s(v.get("data")?, "riotClientVersion")
}

pub fn parse_agents(v: &Value) -> HashMap<String, Agent> {
    data(v)
        .iter()
        .filter_map(|a| Some((id(a)?, Agent { name: s(a, "displayName")?, icon: s(a, "displayIcon") })))
        .collect()
}

pub fn parse_tiers(v: &Value) -> HashMap<u8, Tier> {
    let mut out = HashMap::new();
    for set in data(v) {
        for t in set.get("tiers").and_then(|t| t.as_array()).into_iter().flatten() {
            let n = t.get("tier").and_then(|x| x.as_i64()).unwrap_or(0);
            if n <= 0 {
                continue;
            }
            out.insert(
                n as u8,
                Tier {
                    name: s(t, "tierName").unwrap_or_else(|| "Unranked".into()),
                    icon: s(t, "smallIcon").or_else(|| s(t, "largeIcon")).or_else(|| s(t, "rankIcon")),
                },
            );
        }
    }
    out
}

pub fn parse_seasons(v: &Value) -> Vec<String> {
    let mut items: Vec<(String, String)> = data(v)
        .iter()
        .filter_map(|x| Some((s(x, "startTime").unwrap_or_default(), id(x)?)))
        .collect();
    items.sort_by(|a, b| b.0.cmp(&a.0));
    items.into_iter().map(|x| x.1).collect()
}

pub fn parse_buddies(v: &Value) -> HashMap<String, Named> {
    let mut out = HashMap::new();
    for b in data(v) {
        let (Some(u), Some(name)) = (id(b), s(b, "displayName")) else { continue };
        out.insert(u, Named { name: name.clone(), icon: s(b, "displayIcon") });
        for l in b.get("levels").and_then(|l| l.as_array()).into_iter().flatten() {
            if let Some(lu) = id(l) {
                out.insert(lu, Named { name: name.clone(), icon: s(l, "displayIcon").or_else(|| s(b, "displayIcon")) });
            }
        }
    }
    out
}

#[allow(clippy::type_complexity)]
pub fn parse_weapons(
    v: &Value,
) -> (HashMap<String, Named>, HashMap<String, Named>, HashMap<String, Named>, HashMap<String, Chroma>) {
    let (mut weapons, mut skins, mut levels, mut chromas) = (HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    for w in data(v) {
        let (Some(wu), Some(wname)) = (id(w), s(w, "displayName")) else { continue };
        let w_icon = s(w, "displayIcon");
        weapons.insert(wu, Named { name: wname, icon: w_icon.clone() });
        for sk in w.get("skins").and_then(|x| x.as_array()).into_iter().flatten() {
            let (Some(su), Some(sname)) = (id(sk), s(sk, "displayName")) else { continue };
            let first_level_icon = sk
                .get("levels")
                .and_then(|l| l.as_array())
                .and_then(|l| l.first())
                .and_then(|l| s(l, "displayIcon"));
            let icon = s(sk, "displayIcon").or(first_level_icon).or_else(|| w_icon.clone());
            skins.insert(su, Named { name: sname.clone(), icon: icon.clone() });
            for l in sk.get("levels").and_then(|l| l.as_array()).into_iter().flatten() {
                if let Some(lu) = id(l) {
                    levels.insert(lu, Named { name: sname.clone(), icon: s(l, "displayIcon").or_else(|| icon.clone()) });
                }
            }
            for c in sk.get("chromas").and_then(|l| l.as_array()).into_iter().flatten() {
                if let Some(cu) = id(c) {
                    chromas.insert(
                        cu,
                        Chroma {
                            skin_name: sname.clone(),
                            icon: s(c, "fullRender").or_else(|| s(c, "displayIcon")).or_else(|| icon.clone()),
                        },
                    );
                }
            }
        }
    }
    (weapons, skins, levels, chromas)
}

impl Assets {
    pub fn fetch() -> Result<Assets, String> {
        let c = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let get = |p: &str| -> Result<Value, String> {
            c.get(format!("https://valorant-api.com/v1/{p}"))
                .send()
                .and_then(|r| r.json::<Value>())
                .map_err(|e| format!("{p}: {e}"))
        };
        let mut a = Assets { version: "release-09.08-shipping-10-2816455".into(), ..Default::default() };
        if let Some(v) = parse_version(&get("version")?) {
            a.version = v;
        }
        a.seasons_order = parse_seasons(&get("seasons")?);
        a.agents = parse_agents(&get("agents?isPlayableCharacter=true")?);
        a.tiers = parse_tiers(&get("competitivetiers")?);
        a.buddies = parse_buddies(&get("buddies")?);
        let (w, s, l, ch) = parse_weapons(&get("weapons")?);
        a.weapons = w;
        a.skins = s;
        a.levels = l;
        a.chromas = ch;
        Ok(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_uses_client_version_not_build() {
        let v = json!({"data":{"riotClientVersion":"release-10.01-shipping-1-123","riotClientBuild":"10.0.0.1.2"}});
        assert_eq!(parse_version(&v).as_deref(), Some("release-10.01-shipping-1-123"));
        assert_eq!(parse_version(&json!({})), None);
    }

    #[test]
    fn agent_lookup_lowercase() {
        let m = parse_agents(&json!({"data":[{"uuid":"ABC-1","displayName":"Jett","displayIcon":"i.png"}]}));
        assert_eq!(m["abc-1"].name, "Jett");
    }

    #[test]
    fn tiers_latest_set_wins_and_zero_skipped() {
        let m = parse_tiers(&json!({"data":[
            {"tiers":[{"tier":0,"tierName":"UNUSED"},{"tier":3,"tierName":"IRON 1","smallIcon":"old.png"}]},
            {"tiers":[{"tier":3,"tierName":"IRON 1","smallIcon":"new.png"}]}]}));
        assert_eq!(m.len(), 1);
        assert_eq!(m[&3].icon.as_deref(), Some("new.png"));
    }

    #[test]
    fn seasons_sorted_newest_first() {
        let v = parse_seasons(&json!({"data":[
            {"uuid":"A","startTime":"2020-01-01"},{"uuid":"B","startTime":"2024-01-01"}]}));
        assert_eq!(v, vec!["b", "a"]);
    }

    #[test]
    fn skin_icon_falls_back_to_first_level_then_weapon() {
        let (_, skins, levels, chromas) = parse_weapons(&json!({"data":[{
            "uuid":"W1","displayName":"Vandal","displayIcon":"w.png",
            "skins":[
              {"uuid":"S1","displayName":"Prime Vandal","displayIcon":null,
               "levels":[{"uuid":"L1","displayIcon":"l1.png"}],
               "chromas":[{"uuid":"C1","fullRender":null,"displayIcon":null}]},
              {"uuid":"S2","displayName":"Bare","displayIcon":null,"levels":[],"chromas":[]}]}]}));
        assert_eq!(skins["s1"].icon.as_deref(), Some("l1.png"));
        assert_eq!(skins["s2"].icon.as_deref(), Some("w.png"));
        assert_eq!(levels["l1"].name, "Prime Vandal");
        assert_eq!(chromas["c1"].icon.as_deref(), Some("l1.png"));
    }
}
