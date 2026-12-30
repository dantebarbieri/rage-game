//! What fixes every shuffle of a game.

use std::fmt;

use chacha20::ChaCha12Rng;
use rand::SeedableRng;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// Anyone who learns the seed of a running game knows every hidden card.
///
/// A number is easy to type and to repeat, but few enough exist that a player
/// could search them for one that deals the cards they have seen. Games between
/// people on different devices must use a [`GameSeed::Key`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameSeed {
    Number(u64),
    Key([u8; 32]),
}

impl GameSeed {
    pub(crate) fn shuffler(self) -> ChaCha12Rng {
        match self {
            GameSeed::Number(seed) => ChaCha12Rng::seed_from_u64(seed),
            GameSeed::Key(key) => ChaCha12Rng::from_seed(key),
        }
    }

    /// Randomness for one bot decision, apart from the stream that shuffles, so
    /// bots never disturb the cards and a resumed game continues identically.
    pub(crate) fn decision(self, action_index: u64, seat: usize) -> ChaCha12Rng {
        match self {
            GameSeed::Number(seed) => {
                ChaCha12Rng::seed_from_u64(mix(&[seed, STRATEGY, action_index, seat as u64]))
            }
            // Streams of one key tell nothing about each other. Stream 0 shuffles.
            GameSeed::Key(key) => {
                let mut rng = ChaCha12Rng::from_seed(key);
                rng.set_stream(1 + action_index * 8 + seat as u64);
                rng
            }
        }
    }
}

const STRATEGY: u64 = u64::from_le_bytes(*b"strategy");

/// Derive an unrelated number from a seed and what it is for.
pub(crate) fn mix(parts: &[u64]) -> u64 {
    fn step(mut z: u64) -> u64 {
        z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    let (seed, rest) = parts.split_first().expect("a seed to mix");
    let (tag, rest) = rest.split_first().expect("a purpose to mix in");
    rest.iter().fold(step(seed ^ tag), |z, part| step(z ^ part))
}

impl From<u64> for GameSeed {
    fn from(seed: u64) -> Self {
        GameSeed::Number(seed)
    }
}

/// Never prints a key, so one cannot reach a log by accident.
impl fmt::Debug for GameSeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GameSeed::Number(seed) => write!(f, "Number({seed})"),
            GameSeed::Key(_) => write!(f, "Key(hidden)"),
        }
    }
}

/// A number, or 64 hexadecimal digits.
impl Serialize for GameSeed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            GameSeed::Number(seed) => serializer.serialize_u64(*seed),
            GameSeed::Key(key) => {
                let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
                serializer.serialize_str(&hex)
            }
        }
    }
}

impl<'de> Deserialize<'de> for GameSeed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = GameSeed;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a whole number or 64 hexadecimal digits")
            }

            fn visit_u64<E: de::Error>(self, seed: u64) -> Result<GameSeed, E> {
                Ok(GameSeed::Number(seed))
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<GameSeed, E> {
                let bad = || E::custom("a seed key is 64 hexadecimal digits");
                if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(bad());
                }
                let mut key = [0; 32];
                for (i, byte) in key.iter_mut().enumerate() {
                    *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
                }
                Ok(GameSeed::Key(key))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::Rng;

    #[test]
    fn seeds_survive_json_and_stay_out_of_logs() {
        for seed in [GameSeed::Number(7), GameSeed::Key([0xab; 32])] {
            let text = serde_json::to_string(&seed).unwrap();
            assert_eq!(serde_json::from_str::<GameSeed>(&text).unwrap(), seed);
        }
        assert_eq!(format!("{:?}", GameSeed::Key([0xab; 32])), "Key(hidden)");
        for bad in ["\"ab\"", "-1", "null", &format!("\"{}\"", "é".repeat(32))] {
            assert!(serde_json::from_str::<GameSeed>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_stream_differs() {
        let seed = GameSeed::Key([3; 32]);
        let mut first = vec![seed.shuffler().next_u64()];
        for action in 0..20 {
            for seat in 0..8 {
                first.push(seed.decision(action, seat).next_u64());
            }
        }
        let distinct: std::collections::HashSet<_> = first.iter().collect();
        assert_eq!(distinct.len(), first.len());
    }
}
