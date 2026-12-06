use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mmr {
    pub tier: u8,
    pub rr: u32,
    pub peak: u8,
}

fn tier_of(v: Option<&Value>) -> u8 {
    v.and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0) as u8
}

fn rr_of(v: Option<&Value>) -> u32 {
    v.and_then(|x| x.as_u64()).unwrap_or(0) as u32
}

/// Rank resolution: latest competitive update, then seasons from newest to oldest; `peak` is extra:
/// highest tier (>=3) seen in any season's CompetitiveTier / WinsByTier.
pub fn parse_mmr(data: &Value, seasons_order: &[String], fallback_tier: u8) -> Mmr {
    let seasonal: HashMap<String, &Value> = data
        .pointer("/QueueSkills/competitive/SeasonalInfoBySeasonID")
        .and_then(|v| v.as_object())
        .map(|o| o.iter().map(|(k, v)| (k.to_lowercase(), v)).collect())
        .unwrap_or_default();

    let mut peak = 0u8;
    for s in seasonal.values() {
        let t = tier_of(s.get("CompetitiveTier"));
        if t >= 3 {
            peak = peak.max(t);
        }
        if let Some(w) = s.get("WinsByTier").and_then(|v| v.as_object()) {
            for k in w.keys() {
                if let Ok(t) = k.parse::<u8>() {
                    if t >= 3 {
                        peak = peak.max(t);
                    }
                }
            }
        }
    }

    let finish = |tier: u8, rr: u32| Mmr { tier, rr, peak: peak.max(tier) };

    if let Some(lu) = data.get("LatestCompetitiveUpdate") {
        let t = tier_of(lu.get("TierAfterUpdate"));
        if t >= 3 {
            return finish(t, rr_of(lu.get("RankedRatingAfterUpdate")));
        }
    }

    for s_uuid in seasons_order {
        if let Some(s) = seasonal.get(s_uuid) {
            let t = tier_of(s.get("CompetitiveTier"));
            if t >= 3 {
                return finish(t, rr_of(s.get("RankedRating")));
            }
            if let Some(w) = s.get("WinsByTier").and_then(|v| v.as_object()) {
                let best = w.keys().filter_map(|k| k.parse::<u8>().ok()).filter(|t| *t >= 3).max();
                if let Some(b) = best {
                    return finish(b, rr_of(s.get("RankedRating")));
                }
            }
        }
    }

    for s in seasonal.values() {
        let t = tier_of(s.get("CompetitiveTier"));
        if t >= 3 {
            return finish(t, rr_of(s.get("RankedRating")));
        }
    }

    if fallback_tier >= 3 {
        return finish(fallback_tier, 0);
    }
    Mmr { tier: 0, rr: 0, peak }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn order() -> Vec<String> {
        vec!["s2".into(), "s1".into()]
    }

    #[test]
    fn latest_update_wins() {
        let d = json!({"LatestCompetitiveUpdate":{"TierAfterUpdate":14,"RankedRatingAfterUpdate":42}});
        assert_eq!(parse_mmr(&d, &order(), 0), Mmr { tier: 14, rr: 42, peak: 14 });
    }

    #[test]
    fn newest_season_with_rank_used() {
        let d = json!({"QueueSkills":{"competitive":{"SeasonalInfoBySeasonID":{
            "S1":{"CompetitiveTier":20,"RankedRating":10},
            "s2":{"CompetitiveTier":0,"WinsByTier":{"11":3,"12":1},"RankedRating":55}
        }}}});
        let m = parse_mmr(&d, &order(), 0);
        assert_eq!((m.tier, m.rr), (12, 55));
        assert_eq!(m.peak, 20);
    }

    #[test]
    fn any_season_fallback_when_not_in_order() {
        let d = json!({"QueueSkills":{"competitive":{"SeasonalInfoBySeasonID":{
            "old":{"CompetitiveTier":9,"RankedRating":7}}}}});
        assert_eq!(parse_mmr(&d, &order(), 0), Mmr { tier: 9, rr: 7, peak: 9 });
    }

    #[test]
    fn fallback_tier_used_when_empty() {
        assert_eq!(parse_mmr(&json!({}), &order(), 13), Mmr { tier: 13, rr: 0, peak: 13 });
        assert_eq!(parse_mmr(&json!({}), &order(), 2), Mmr::default());
    }

    #[test]
    fn peak_is_never_below_current() {
        let d = json!({"LatestCompetitiveUpdate":{"TierAfterUpdate":8,"RankedRatingAfterUpdate":1}});
        let m = parse_mmr(&d, &order(), 0);
        assert!(m.peak >= m.tier);
    }

    #[test]
    fn string_tier_values_tolerated() {
        let d = json!({"QueueSkills":{"competitive":{"SeasonalInfoBySeasonID":{
            "s2":{"CompetitiveTier":"15","RankedRating":3}}}}});
        assert_eq!(parse_mmr(&d, &order(), 0).tier, 15);
    }
}
