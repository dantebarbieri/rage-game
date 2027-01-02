/** What the engine sends, as JSON. See `rage-core` and `rage-wasm`. */
import type { CardColor } from '@/components/cards/suits';

export type Color = CardColor;
/** Card text from the engine: number and color letter ("7R"), or "Wild". */
export type CardCode = string;

export interface RuleOptions {
  ruleset: 'fair_play' | 'challenges';
  scoring: 'miss_costs_five' | 'classic';
  action_cards: 'when_cannot_follow' | 'any_time';
  change_rage: 'flip' | 'choose';
  /** Who wins a trick without a number card or a Wild. */
  action_tricks: 'first_card' | 'nobody';
}

export interface Setting {
  id: keyof RuleOptions;
  name: string;
  /** The first is the default. */
  choices: { id: string; name: string; summary: string }[];
}

export interface GameInfo {
  min_players: number;
  max_players: number;
  num_rounds: number;
  /** How many of each are in the deck. */
  bonus_cards: number;
  mad_cards: number;
  defaults: RuleOptions;
  settings: Setting[];
}

/** What a challenge costs and earns, all above zero. Sent in Fair Play too, where it means nothing. */
export interface ChallengeValues {
  /** Lost by a caught player who showed their hand. */
  shown: number;
  /** Lost by a player who gave in. */
  gave_in: number;
  /** Won by a challenger who was right. */
  right: number;
  /** Lost by a challenger who was wrong. */
  wrong: number;
}

export type End = 'low' | 'high';

/** What a player says as they play a card. */
export interface Name {
  color: Color;
  end?: End;
}

/** What was said with a card on the table. */
export interface Named {
  color: Color;
  number?: number;
}

export interface PlayChoice {
  card: CardCode;
  named: Name | null;
  /** False only where the settings let a player break the rules. */
  legal: boolean;
  suspicious: boolean;
}

export interface PublicPlay {
  player: number;
  /** Null only while a caught card waits to be replaced. */
  card: CardCode | null;
  named: Named | null;
  turned_up: CardCode[];
  trump_after: Color | null;
  suspicious: boolean;
  /** Null unless this viewer may know. Never draw anything from it: a player's own lies show here. */
  legal: boolean | null;
  challenged_by: number | null;
  /** Null until the challenged player answers. */
  answer: 'shown' | 'gave_in' | null;
  /** The card a challenge took back. `legal` is null after a give-in, except for the player who gave in. */
  returned: { card: CardCode; named: Named | null; legal: boolean | null } | null;
}

export interface PublicTrick {
  leader: number;
  plays: PublicPlay[];
  led: Color | null;
  trump: Color | null;
  /** Null if the cards were discarded. */
  winner: number | null;
}

export interface PlayerResult {
  bid: number;
  tricks: number;
  bonus: number;
  mad: number;
  /** Won and lost with challenges. */
  challenge_points: number;
  /** Everything together. */
  points: number;
}

export type Phase = 'bid' | 'play' | 'challenge_window' | 'answer' | 'replace' | 'round_over' | 'game_over';

/** The game as one player, or someone watching, may see it. */
export interface GameView {
  rules: RuleOptions;
  viewer: number | null;
  player_names: string[];
  phase: Phase;
  current_player: number | null;
  waiting_for: number[];
  round: number;
  num_rounds: number;
  hand_size: number;
  dealer: number;
  hand: CardCode[] | null;
  hand_sizes: number[];
  bids: (number | null)[];
  tricks_won: number[];
  bonus_won: number[];
  mad_won: number[];
  challenge_points: number[];
  challenge_values: ChallengeValues;
  trump: Color | null;
  led: Color | null;
  leader: number;
  trick: PublicPlay[];
  winning: number | null;
  tricks: PublicTrick[];
  choices: PlayChoice[];
  wild_numbers: { color: Color; low: number; high: number }[];
  can_challenge: number[];
  /** The challenge that waits for an answer. */
  challenge: { challenger: number; target: number } | null;
  /** Hands this viewer was shown in a challenge this round, less the cards played since. */
  seen_hands: (CardCode[] | null)[];
  turned_up: CardCode[];
  stock_known: CardCode[];
  stock_count: number;
  known_cards: CardCode[][];
  totals: number[];
  results: PlayerResult[][];
  winners: number[];
}

/** A number, or 64 hex characters for online games. */
export type GameSeed = number | string;

export interface Seat {
  name: string;
  /** The bot playing this seat, or null for a person. */
  strategy: string | null;
}

export type PlayerAction =
  | { type: 'bid'; player: number; tricks: number }
  | { type: 'play' | 'replace'; player: number; card: CardCode; named?: Name }
  | { type: 'challenge'; player: number; target: number }
  | { type: 'answer'; player: number; show: boolean }
  | { type: 'pass'; player: number }
  | { type: 'continue_to_next_round' };

export interface StrategyInfo {
  name: string;
  summary: string;
  complexity: 'trivial' | 'low' | 'medium' | 'high';
  bidding: string;
  playing: string;
  honesty: string;
  strengths: string[];
  weaknesses: string[];
  /** Null until it has been measured with these settings. */
  rating: number | null;
}

export interface RuleInfo {
  rules: RuleOptions;
  may_be_rated: boolean;
  challenge_values: ChallengeValues;
  has_challenges: boolean;
  /** Cards in each hand, round by round. */
  hand_sizes: number[];
  /** The bots that play with these settings. */
  strategies: StrategyInfo[];
}

export interface SaveInfo {
  rules: RuleOptions;
  seats: Seat[];
  engine_rev: number;
  current: boolean;
  actions: number;
  problem: string | null;
  round: number;
  finished: boolean;
  totals: number[];
}

export interface ReplayInfo {
  reviewable: boolean;
  rules: RuleOptions;
  seats: Seat[];
  actions: number;
  rounds: number[];
}

export interface Forecast {
  action: Extract<PlayerAction, { type: 'bid' | 'play' | 'replace' }>;
  margin: number;
  exact: number;
}

export interface Review {
  decisions: {
    grade: 'Brilliant' | 'Great' | 'Best' | 'Close' | 'Inaccuracy' | 'Mistake' | 'Blunder';
    index: number;
    round: number;
    actual: Forecast;
    alternative: Forecast;
    samples: number;
    options: number;
  }[];
  trumps_and_wilds: number;
  expected: number;
  skipped_bluffs: number;
  loss: number;
  estimate: { rating: number; lower: number; upper: number } | null;
}

export interface ReplayFrame {
  view: GameView;
  hands: { player: number; cards: CardCode[] }[];
  /** Players whose card in this trick is illegal, as far as the viewer knows. */
  illegal: number[];
  /** The same for cards that were taken back. Only here can one learn whether someone who gave in had lied. */
  illegal_returned: number[];
  next: PlayerAction | null;
}

export interface SimulationConfig {
  rules: RuleOptions;
  strategies: string[];
  num_games: number;
  base_seed: number;
}

/** A mean and its 95% margin of error. */
export interface Estimate {
  mean: number;
  margin: number;
}

export interface SimulationSummary {
  num_games: number;
  seats: {
    win_rate: Estimate;
    score: Estimate;
    min_score: number;
    max_score: number;
    exact_rate: Estimate;
    over_rate: number;
    under_rate: number;
    bid: number;
    tricks: number;
    illegal_plays: number;
    caught: number;
    challenges: number;
  }[];
  points_per_round: Estimate;
}

export interface GameRow {
  index: number;
  scores: number[];
  winners: number[];
  exact: number[];
}
