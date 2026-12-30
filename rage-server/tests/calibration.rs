//! Guards the committed bot ratings. If this fails after a change to the engine,
//! a bot or the server's version, rerun `rage-calibrate` as described in
//! docs/calibration.md and commit the new files.

use rage_core::rules::RuleOptions;
use rage_core::strategies::strategies_for;
use rage_server::accounts::RATED_POOL;
use rage_server::calibration::check;
use serde_json::Value;

const FILE: &str = include_str!("../../calibration/standard.json");
const BOTS: &str = include_str!("../../bots.json");

#[test]
fn the_committed_calibration_can_be_imported_for_this_build() {
    let file = check(FILE).expect("the calibration is stale or fails an import check");
    assert_eq!(file.spec.parameters[file.spec.anchor].id, "Steady");
    let mut measured: Vec<_> = file.win_rates.iter().map(|w| &w.parameter_id).collect();
    let bots = strategies_for(&RuleOptions::default());
    let mut offered: Vec<_> = bots.iter().map(|s| s.name()).collect();
    measured.sort();
    offered.sort();
    assert_eq!(measured, offered);
}

#[test]
fn a_calibration_for_another_build_or_rules_version_is_refused() {
    for field in ["engine_build", "rules_version", "pool"] {
        let mut file: Value = serde_json::from_str(FILE).unwrap();
        file[field] = "another".into();
        assert!(check(&file.to_string()).is_err(), "{field}");
    }
}

#[test]
fn bot_manifest_ratings_match_the_calibration() {
    let manifest: Value = serde_json::from_str(BOTS).unwrap();
    let bots = manifest["bots"].as_array().unwrap();
    let file = check(FILE).unwrap();
    for e in &file.fit.estimates {
        let bot = bots.iter().find(|b| b["strategy"] == e.id.as_str());
        let r = &bot.expect("every rated bot is in bots.json")["ratings"][RATED_POOL];
        let close = |field: &str, to: f64| (r[field].as_f64().unwrap() - to).abs() < 1e-3;
        assert!(close("mu", e.latent), "{}", e.id);
        assert!(close("sigma", e.fixed_uncertainty), "{}", e.id);
        let display = (1500.0 + 40.0 * (e.latent - 25.0)).round();
        assert_eq!(r["display"].as_f64().unwrap(), display);
    }
    let ratings = |b: &Value| b["ratings"].as_object().map_or(0, |r| r.len());
    let listed: usize = bots.iter().map(ratings).sum();
    assert_eq!(
        listed,
        file.fit.estimates.len(),
        "bots.json rates a bot that was not calibrated"
    );
}
