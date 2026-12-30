pub mod common;
pub mod counter;
pub mod liars;
pub mod mastermind;
pub mod sampling;
pub mod simple;
pub mod spoiler;

pub use counter::Counter;
pub use liars::{Fibber, Skeptic};
pub use mastermind::Mastermind;
pub use simple::{Hothead, Monk, Random, Steady};
pub use spoiler::Spoiler;

use crate::error::{GameError, Result};
use crate::rules::{RuleOptions, Rules};
use crate::strategy::Strategy;

/// Every strategy, roughly from weakest to strongest.
pub fn all_strategies() -> Vec<Box<dyn Strategy>> {
    vec![
        Box::new(Random),
        Box::new(Hothead),
        Box::new(Monk),
        Box::new(Steady),
        Box::new(Fibber),
        Box::new(Skeptic),
        Box::new(Spoiler),
        Box::new(Counter),
        Box::new(Mastermind::default()),
    ]
}

/// The strategies that may be offered with these settings. Bot pickers, the
/// simulator and calibration all start from this list.
pub fn strategies_for(options: &RuleOptions) -> Vec<Box<dyn Strategy>> {
    let rules = Rules::from(*options);
    all_strategies()
        .into_iter()
        .filter(|s| s.supports(&rules))
        .collect()
}

pub fn strategy_by_name(name: &str) -> Result<Box<dyn Strategy>> {
    all_strategies()
        .into_iter()
        .find(|s| s.name() == name)
        .ok_or_else(|| GameError::UnknownStrategy(name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_descriptions_complete() {
        let mut names: Vec<&str> = Vec::new();
        for strategy in all_strategies() {
            assert!(!names.contains(&strategy.name()));
            names.push(strategy.name());
            let text = strategy.describe();
            assert_eq!(text.name, strategy.name());
            for part in [&text.summary, &text.bidding, &text.playing, &text.honesty] {
                assert!(!part.is_empty());
            }
            assert!(!text.strengths.is_empty() && !text.weaknesses.is_empty());
            assert_eq!(
                strategy_by_name(strategy.name()).unwrap().name(),
                strategy.name()
            );
        }
    }

    #[test]
    fn liars_and_skeptics_are_only_offered_where_lying_is_possible() {
        for options in RuleOptions::all() {
            let names: Vec<_> = strategies_for(&options).iter().map(|s| s.name()).collect();
            let challenges = Rules::from(options).has_challenges();
            for name in ["Fibber", "Skeptic"] {
                assert_eq!(names.contains(&name), challenges);
            }
            assert!(names.len() >= 7);
        }
    }
}
