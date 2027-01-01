use rage_core::{
    rules::RuleOptions, save::SavedGame, simulator::play_game, strategies::strategies_for,
};

fn main() {
    let rules = RuleOptions::default();
    let mut bots = strategies_for(&rules);
    for n in 2..=8 {
        for seed in 0..56 {
            bots.rotate_left(1);
            let mut seats = strategies_for(&rules);
            seats.rotate_left(seed % 7);
            if n == 8 {
                seats.push(rage_core::strategies::strategy_by_name(bots[2].name()).unwrap());
            }
            let game = play_game(rules, &seats[..n], (seed + 1000 * n) as u64).unwrap();
            let save = SavedGame::from_simulation(&game);
            for (i, seat) in seats[..n].iter().enumerate() {
                let r = save.review(i).unwrap().unwrap();
                println!(
                    "{n},{seed},{},{},{}",
                    seat.name(),
                    r.loss,
                    r.decisions.len()
                );
            }
        }
    }
}
