//! What bots are called at a table. Records know them by their strategy.

/// Short, because a whole table shares a phone's width. The page has the same
/// list in `bot-names.ts`.
pub const BOT_NAMES: [&str; 16] = [
    "Mia", "Leo", "Zoe", "Max", "Eva", "Sam", "Ivy", "Kai", "Ben", "Ana", "Theo", "Nia", "Finn",
    "Lily", "Omar", "Ruby",
];

pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The first name nobody at the table has.
pub fn free_name(taken: &[&str]) -> &'static str {
    BOT_NAMES
        .into_iter()
        .find(|n| !taken.iter().any(|t| same_name(n, t)))
        .expect("there are more names than seats")
}
