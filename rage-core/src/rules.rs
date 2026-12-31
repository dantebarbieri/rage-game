use serde::{Deserialize, Serialize};

use crate::card::{Card, Color};
use crate::error::{GameError, Result};
use crate::trick::TrickState;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ruleset {
    /// Only legal plays are possible.
    #[default]
    FairPlay,
    /// Any card may be played, and others may challenge it.
    Challenges,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scoring {
    #[default]
    MissCostsFive,
    Classic,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionCards {
    #[default]
    WhenCannotFollow,
    AnyTime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeRage {
    #[default]
    Flip,
    Choose,
}

/// Who gets a trick of nothing but action cards, without a Wild.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionTricks {
    #[default]
    FirstCard,
    Nobody,
}

/// The table settings. Each is independent of the others, a missing one has its
/// default, and unknown names or values are refused.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuleOptions {
    pub ruleset: Ruleset,
    pub scoring: Scoring,
    pub action_cards: ActionCards,
    pub change_rage: ChangeRage,
    pub action_tricks: ActionTricks,
}

impl RuleOptions {
    pub fn parse(text: &str) -> Result<RuleOptions> {
        serde_json::from_str(text).map_err(|e| GameError::InvalidRules(e.to_string()))
    }

    /// Every combination, the default first.
    pub fn all() -> Vec<RuleOptions> {
        let mut all = Vec::new();
        for action_tricks in [ActionTricks::FirstCard, ActionTricks::Nobody] {
            for ruleset in [Ruleset::FairPlay, Ruleset::Challenges] {
                for scoring in [Scoring::MissCostsFive, Scoring::Classic] {
                    for action_cards in [ActionCards::WhenCannotFollow, ActionCards::AnyTime] {
                        for change_rage in [ChangeRage::Flip, ChangeRage::Choose] {
                            all.push(RuleOptions {
                                ruleset,
                                scoring,
                                action_cards,
                                change_rage,
                                action_tricks,
                            });
                        }
                    }
                }
            }
        }
        all
    }

    /// Only the default settings may be used for rated play.
    pub fn may_be_rated(&self) -> bool {
        *self == RuleOptions::default()
    }
}

/// A setting as shown at the table. The first choice is the default.
#[derive(Debug, Clone, Serialize)]
pub struct Setting {
    /// The field of [`RuleOptions`].
    pub id: &'static str,
    pub name: &'static str,
    pub choices: [SettingChoice; 2],
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingChoice {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
}

pub const SETTINGS: [Setting; 5] = [
    Setting {
        id: "ruleset",
        name: "Ruleset",
        choices: [
            SettingChoice {
                id: "fair_play",
                name: "Fair Play",
                summary: "Only legal cards can be played.",
            },
            SettingChoice {
                id: "challenges",
                name: "Challenges",
                summary: "Any card can be played, and others may challenge it. Being caught or \
                          challenging wrongly costs points.",
            },
        ],
    },
    Setting {
        id: "scoring",
        name: "Scoring",
        choices: [
            SettingChoice {
                id: "miss_costs_five",
                name: "Miss costs 5",
                summary: "10 points for an exact bid, zero included. A miss costs 5.",
            },
            SettingChoice {
                id: "classic",
                name: "Classic",
                summary: "10 points for an exact bid, but 5 for an exact zero. A miss costs \
                          nothing.",
            },
        ],
    },
    Setting {
        id: "action_cards",
        name: "Action cards",
        choices: [
            SettingChoice {
                id: "when_cannot_follow",
                name: "When you cannot follow",
                summary: "Play one only if you have no card of the led color. A Wild called as \
                          that color is always allowed.",
            },
            SettingChoice {
                id: "any_time",
                name: "Any time",
                summary: "Action cards can be played even if you could follow.",
            },
        ],
    },
    Setting {
        id: "change_rage",
        name: "Change Rage",
        choices: [
            SettingChoice {
                id: "flip",
                name: "Flip",
                summary: "Cards are turned up until a number card gives the new trump.",
            },
            SettingChoice {
                id: "choose",
                name: "Choose",
                summary: "The player names the new trump.",
            },
        ],
    },
    Setting {
        id: "action_tricks",
        name: "Only action cards in a trick",
        choices: [
            SettingChoice {
                id: "first_card",
                name: "First card wins",
                summary: "If there is no number card and no Wild in a trick, whoever played \
                          first wins it.",
            },
            SettingChoice {
                id: "nobody",
                name: "Nobody wins",
                summary: "The cards are discarded, and any +5 or -5 with them. The same player \
                          starts the next trick. So a round can have fewer tricks to win.",
            },
        ],
    },
];

/// Which end of its color a Wild goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Low,
    High,
}

/// What a player says as they play a card: the color and end of a Wild, or the
/// new trump for a Change if the settings let them choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Name {
    pub color: Color,
    /// Needed for a Wild, and never given for a Change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<End>,
}

impl Name {
    pub fn wild(color: Color, end: End) -> Name {
        Name {
            color,
            end: Some(end),
        }
    }

    pub fn trump(color: Color) -> Name {
        Name { color, end: None }
    }
}

/// One way to play a card from the hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayChoice {
    pub card: Card,
    pub named: Option<Name>,
    /// False only where the settings let a player break the rules.
    pub legal: bool,
    /// Whether others would be able to challenge it, legal or not.
    pub suspicious: bool,
}

/// How a challenged player answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The challenger saw the hand, and the play was judged.
    Shown,
    /// The hand stayed hidden, and so did whether the play was legal.
    GaveIn,
}

/// Points a challenge moves. These are part of the rules, not a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeValues {
    /// Lost by a player whose shown hand proves the play illegal.
    pub shown: i32,
    /// Lost by a player who gives in.
    pub gave_in: i32,
    /// Won by a challenger who was right, or whose target gave in.
    pub right: i32,
    /// Lost by a challenger who was wrong.
    pub wrong: i32,
}

pub const CHALLENGE_VALUES: ChallengeValues = ChallengeValues {
    shown: 5,
    gave_in: 10,
    right: 5,
    wrong: 5,
};

impl Default for ChallengeValues {
    fn default() -> Self {
        CHALLENGE_VALUES
    }
}

/// The outcome of a challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settlement {
    /// Points for the challenged player and for the challenger.
    pub player: i32,
    pub challenger: i32,
    /// The card goes back to the hand and a legal one takes its place.
    pub taken_back: bool,
}

/// What the settings allow. The engine and the bots ask this and never look at
/// the settings themselves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rules {
    options: RuleOptions,
    challenge_values: ChallengeValues,
}

impl From<RuleOptions> for Rules {
    fn from(options: RuleOptions) -> Self {
        Rules {
            options,
            ..Rules::default()
        }
    }
}

impl Rules {
    pub const MIN_PLAYERS: usize = 2;
    pub const MAX_PLAYERS: usize = 8;
    pub const NUM_ROUNDS: usize = 10;
    /// Each Bonus Rage in a trick is worth this to its winner, and each Mad Rage
    /// costs as much.
    pub const ACTION_POINTS: i32 = 5;

    pub fn options(&self) -> RuleOptions {
        self.options
    }

    /// Cards dealt to each player. `round` counts from 0.
    pub fn hand_size(&self, round: usize) -> usize {
        Self::NUM_ROUNDS - round
    }

    pub fn challenge_values(&self) -> ChallengeValues {
        self.challenge_values
    }

    /// Other values, for trials of the balance.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_challenge_values(self, challenge_values: ChallengeValues) -> Rules {
        Rules {
            challenge_values,
            ..self
        }
    }

    /// Whether illegal cards can be played, and challenged.
    pub fn has_challenges(&self) -> bool {
        self.options.ruleset == Ruleset::Challenges
    }

    pub fn change_names_color(&self) -> bool {
        self.options.change_rage == ChangeRage::Choose
    }

    /// Whether a trick of nothing but action cards goes to nobody.
    pub fn discards_action_tricks(&self) -> bool {
        self.options.action_tricks == ActionTricks::Nobody
    }

    /// Who wins a trick as it lies, if anyone does.
    pub fn trick_winner(&self, trick: &TrickState) -> Option<usize> {
        let first = || trick.first().filter(|_| !self.discards_action_tricks());
        trick.highest().or_else(first)
    }

    /// Whether this card may be played even by someone who could follow.
    pub fn always_allowed(&self, card: Card) -> bool {
        card.is_action() && self.options.action_cards == ActionCards::AnyTime
    }

    pub fn needs_name(&self, card: Card) -> bool {
        card == Card::WILD || (card == Card::CHANGE && self.change_names_color())
    }

    /// Whether a play leaves the led color in a way that is only allowed for
    /// someone who cannot follow.
    pub fn leaves_color(&self, card: Card, named: Option<Color>, led: Option<Color>) -> bool {
        led.is_some() && card.color_in_play(named) != led && !self.always_allowed(card)
    }

    pub fn is_legal(
        &self,
        hand: &[Card],
        card: Card,
        named: Option<Color>,
        led: Option<Color>,
    ) -> bool {
        !self.leaves_color(card, named, led) || !hand.iter().any(|c| c.color() == led)
    }

    /// What may be named with a card when `trump` is the present trump.
    pub fn names_for(&self, card: Card, trump: Option<Color>) -> Vec<Name> {
        if !self.needs_name(card) {
            return Vec::new();
        }
        Color::ALL
            .into_iter()
            .filter(|&color| card == Card::WILD || Some(color) != trump)
            .flat_map(|color| match card {
                Card::WILD => vec![Name::wild(color, End::High), Name::wild(color, End::Low)],
                _ => vec![Name::trump(color)],
            })
            .collect()
    }

    pub fn choice(
        &self,
        hand: &[Card],
        card: Card,
        named: Option<Name>,
        led: Option<Color>,
    ) -> PlayChoice {
        let color = named.map(|name| name.color);
        PlayChoice {
            card,
            named,
            legal: self.is_legal(hand, card, color, led),
            suspicious: self.has_challenges() && self.leaves_color(card, color, led),
        }
    }

    /// Every way to play each different card in the hand, legal or not.
    pub fn choices(
        &self,
        hand: &[Card],
        led: Option<Color>,
        trump: Option<Color>,
    ) -> Vec<PlayChoice> {
        let mut choices = Vec::with_capacity(hand.len() + 10);
        let mut add = |card, named| choices.push(self.choice(hand, card, named, led));
        for (at, &card) in hand.iter().enumerate() {
            if hand[..at].contains(&card) {
                continue;
            }
            if self.needs_name(card) {
                for name in self.names_for(card, trump) {
                    add(card, Some(name));
                }
            } else {
                add(card, None);
            }
        }
        choices
    }

    /// What the answer to a challenge leads to, when the play was legal or not.
    pub fn settle(&self, answer: Answer, legal: bool) -> Settlement {
        let values = self.challenge_values;
        let (player, challenger) = match (answer, legal) {
            (Answer::Shown, true) => (0, -values.wrong),
            (Answer::Shown, false) => (-values.shown, values.right),
            (Answer::GaveIn, _) => (-values.gave_in, values.right),
        };
        Settlement {
            player,
            challenger,
            taken_back: answer == Answer::GaveIn || !legal,
        }
    }

    /// Points for a finished round, before those from challenges.
    pub fn round_points(&self, bid: usize, tricks: usize, bonus: usize, mad: usize) -> i32 {
        let exact = bid == tricks;
        let bid_points = match (self.options.scoring, exact) {
            (Scoring::MissCostsFive, true) => 10,
            (Scoring::MissCostsFive, false) => -5,
            (Scoring::Classic, true) if bid == 0 => 5,
            (Scoring::Classic, true) => 10,
            (Scoring::Classic, false) => 0,
        };
        tricks as i32 + bid_points + Self::ACTION_POINTS * (bonus as i32 - mad as i32)
    }

    /// Highest total wins, and a tie is a shared win.
    pub fn winners(&self, totals: &[i32]) -> Vec<usize> {
        let best = totals.iter().max();
        (0..totals.len())
            .filter(|&p| Some(&totals[p]) == best)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::parse_cards;

    fn rules(text: &str) -> Rules {
        RuleOptions::parse(text).unwrap().into()
    }

    #[test]
    fn missing_settings_have_their_defaults_and_bad_ones_are_refused() {
        assert_eq!(RuleOptions::parse("{}").unwrap(), RuleOptions::default());
        let classic = RuleOptions::parse(r#"{"scoring":"classic"}"#).unwrap();
        assert_eq!(classic.scoring, Scoring::Classic);
        assert_eq!(classic.ruleset, Ruleset::FairPlay);
        assert!(!classic.may_be_rated() && RuleOptions::default().may_be_rated());
        for bad in [r#"{"scoring":"golf"}"#, r#"{"score":"classic"}"#, "3"] {
            assert!(RuleOptions::parse(bad).is_err(), "{bad}");
        }
        let all = RuleOptions::all();
        assert_eq!(all.len(), 32);
        assert_eq!(all[0], RuleOptions::default());
        let distinct: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(distinct.len(), 32);
    }

    #[test]
    fn every_setting_is_described() {
        let mut seen = std::collections::HashSet::new();
        for bits in 0..32 {
            let mut chosen = serde_json::Map::new();
            for (at, setting) in SETTINGS.iter().enumerate() {
                let choice = &setting.choices[bits >> at & 1];
                chosen.insert(setting.id.into(), choice.id.into());
            }
            let options = RuleOptions::parse(&serde_json::Value::Object(chosen).to_string());
            assert_eq!(options.clone().unwrap().may_be_rated(), bits == 0);
            seen.insert(options.unwrap());
        }
        assert_eq!(seen.len(), RuleOptions::all().len());
    }

    #[test]
    fn hands_shrink_from_ten_to_one() {
        let rules = Rules::default();
        assert_eq!((rules.hand_size(0), rules.hand_size(9)), (10, 1));
    }

    #[test]
    fn a_miss_costs_five_by_default() {
        let rules = Rules::default();
        assert_eq!(rules.round_points(3, 3, 0, 0), 13);
        assert_eq!(rules.round_points(0, 0, 0, 0), 10);
        assert_eq!(rules.round_points(2, 3, 0, 0), -2);
        assert_eq!(rules.round_points(1, 0, 0, 0), -5);
        assert_eq!(rules.round_points(2, 2, 2, 1), 17);
        assert_eq!(rules.round_points(0, 1, 0, 3), -19);
    }

    #[test]
    fn classic_scoring_forgives_a_miss_and_halves_a_zero() {
        let rules = rules(r#"{"scoring":"classic"}"#);
        assert_eq!(rules.round_points(3, 3, 0, 0), 13);
        assert_eq!(rules.round_points(0, 0, 0, 0), 5);
        assert_eq!(rules.round_points(2, 3, 0, 0), 3);
        assert_eq!(rules.round_points(1, 0, 0, 0), 0);
        assert_eq!(rules.round_points(1, 2, 1, 2), -3);
    }

    #[test]
    fn challenges_are_settled_by_the_answer() {
        let settle = |answer, legal| {
            let outcome = Rules::default().settle(answer, legal);
            (outcome.player, outcome.challenger, outcome.taken_back)
        };
        let ChallengeValues {
            shown,
            gave_in,
            right,
            wrong,
        } = CHALLENGE_VALUES;
        assert_eq!(settle(Answer::Shown, true), (0, -wrong, false));
        assert_eq!(settle(Answer::Shown, false), (-shown, right, true));
        assert_eq!(settle(Answer::GaveIn, true), (-gave_in, right, true));
        assert_eq!(settle(Answer::GaveIn, false), (-gave_in, right, true));
    }

    #[test]
    fn ties_share_the_win() {
        assert_eq!(Rules::default().winners(&[40, 90, -12, 90]), vec![1, 3]);
    }

    fn legal(rules: Rules, hand: &str, led: Option<Color>) -> Vec<String> {
        rules
            .choices(&parse_cards(hand).unwrap(), led, Some(Color::Green))
            .iter()
            .filter(|c| c.legal)
            .map(|c| match c.named {
                Some(Name { color, end }) => format!("{}:{color}:{end:?}", c.card),
                None => c.card.to_string(),
            })
            .collect()
    }

    #[test]
    fn a_number_card_of_the_led_color_must_follow() {
        let default = Rules::default();
        let led = Some(Color::Red);
        assert_eq!(legal(default, "3R 9R 4G Mad", led), ["3R", "9R"]);
        assert_eq!(
            legal(default, "3R Wild Bonus", led),
            ["3R", "Wild:red:Some(High)", "Wild:red:Some(Low)"]
        );
        assert_eq!(
            legal(default, "4G Mad Change", led),
            ["4G", "Mad", "Change"]
        );
        assert_eq!(legal(default, "4G Wild", led).len(), 13);
        assert_eq!(legal(default, "3R 4G Mad", None), ["3R", "4G", "Mad"]);
    }

    #[test]
    fn action_cards_can_be_free_at_any_time() {
        let free = rules(r#"{"action_cards":"any_time"}"#);
        let led = Some(Color::Red);
        assert_eq!(legal(free, "3R 4G Mad Out", led), ["3R", "Mad", "Out"]);
        assert_eq!(legal(free, "3R Wild", led).len(), 13);
        assert_eq!(legal(free, "4G Out", led), ["4G", "Out"]);
    }

    #[test]
    fn a_chosen_trump_must_be_new() {
        let choose = rules(r#"{"change_rage":"choose"}"#);
        let colors = choose.names_for(Card::CHANGE, Some(Color::Green));
        assert_eq!(colors.len(), 5);
        assert!(!colors.contains(&Name::trump(Color::Green)));
        assert_eq!(choose.names_for(Card::CHANGE, None).len(), 6);
        assert_eq!(choose.names_for(Card::WILD, Some(Color::Green)).len(), 12);
        assert!(Rules::default().names_for(Card::CHANGE, None).is_empty());
    }
}
