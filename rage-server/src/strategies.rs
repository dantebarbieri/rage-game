//! Which bots may sit where.

use rage_core::rules::{RuleOptions, Rules};
use rage_core::strategies::strategy_by_name;
use rage_core::strategy::Strategy;

/// A strategy by name, refused if it does not play with these settings.
pub fn for_rules(name: &str, rules: RuleOptions) -> Result<Box<dyn Strategy>, String> {
    let strategy = strategy_by_name(name).map_err(|e| e.to_string())?;
    if strategy.supports(&Rules::from(rules)) {
        Ok(strategy)
    } else {
        Err(format!("{name} does not play with these settings"))
    }
}
