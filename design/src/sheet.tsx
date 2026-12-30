import type { ReactNode } from 'react';
import { CardBack } from '../../frontend/src/components/cards/card-back';
import { PlayingCard, type CalledWild, type RageCard } from '../../frontend/src/components/cards/playing-card';
import { CARD_COLORS, COLOR_NAMES, MARK_NAMES, PALETTE, SuitIcon, type CardColor } from '../../frontend/src/components/cards/suits';

const n = (color: CardColor, value: number): RageCard => ({ kind: 'number', color, value });
const ACTIONS: RageCard[] = [{ kind: 'wild' }, { kind: 'change' }, { kind: 'out' }, { kind: 'bonus' }, { kind: 'mad' }];

export const CONCEPTS = [
  ['struck-card', 'Struck card (chosen)'],
  ['eye-of-the-storm', 'Eye of the storm'],
  ['called-flame', 'Called flame'],
  ['storm-letter', 'Storm letter'],
] as const;
const SIBLINGS = ['skyjo', 'sorry', 'fivecrowns', 'flip7', 'stratego', 'pandemic'];

const HAND: RageCard[] = [
  n('red', 15), n('red', 12), n('orange', 10), n('yellow', 6), n('yellow', 9),
  n('green', 11), n('blue', 0), n('purple', 13), { kind: 'wild' }, { kind: 'mad' },
];
const HAND_ACTIONS: RageCard[] = [
  { kind: 'wild' }, { kind: 'change' }, { kind: 'out' }, { kind: 'bonus' }, { kind: 'mad' },
  n('orange', 4), n('orange', 14), n('green', 8), n('blue', 7), n('purple', 1),
];
const w = (color: CardColor, number: number): [RageCard, CalledWild] => [{ kind: 'wild' }, { color, number }];
type Play = [string, RageCard, CalledWild?];
const TRICK: Play[] = [
  ['Anna', n('orange', 11)], ['Ben', n('orange', 14)], ['Cleo', { kind: 'change' }], ['Dev', n('yellow', 3)],
  ['Elif', ...w('orange', 16)], ['Finn', n('red', 8)], ['Gus', { kind: 'bonus' }], ['You', n('blue', 12)],
];

const TWO_WILDS: Play[] = [
  ['Anna', n('red', 15)], ['Ben', ...w('red', 16)], ['Cleo', ...w('red', 17)], ['You', n('red', 4)],
];
const CALLS = [-2, -1, 16, 17].flatMap((number) => CARD_COLORS.map((color) => ({ color, number })));

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section id={id}>
      <h2>{title}</h2>
      {children}
    </section>
  );
}

function IconRow({ size, icons }: { size: number; icons: readonly (readonly [string, string])[] }) {
  return (
    <div className="icons">
      {icons.map(([src, name]) => (
        <img key={src} src={src} width={size} height={size} alt={name} />
      ))}
      <i />
      {SIBLINGS.map((name) => (
        <img key={name} src={`icons/siblings/${name}.svg`} width={size} height={size} alt={name} />
      ))}
    </div>
  );
}

function Icons() {
  const icons = CONCEPTS.map(([file, name]) => [`icons/${file}.svg`, name] as const);
  return (
    <Section id="icons" title="App icon: four concepts, then the six siblings">
      {['light', 'dark'].map((theme) => (
        <div key={theme} className={`table ${theme}`}>
          <div className="names">{CONCEPTS.map(([file, name]) => <span key={file}>{name}</span>)}</div>
          {[128, 64, 32].map((size) => <IconRow key={size} size={size} icons={icons} />)}
        </div>
      ))}
    </Section>
  );
}

function Faces() {
  return (
    <Section id="faces" title="All faces">
      <div className="table felt">
        {CARD_COLORS.map((color) => (
          <div key={color} className="grid">
            {Array.from({ length: 16 }, (_, value) => <PlayingCard key={value} card={n(color, value)} />)}
          </div>
        ))}
        <div className="grid">
          {ACTIONS.map((card) => <PlayingCard key={card.kind} card={card} />)}
          {CARD_COLORS.map((color) => <PlayingCard key={color} card={{ kind: 'wild' }} called={{ color, number: 16 }} />)}
          <CardBack />
        </div>
      </div>
    </Section>
  );
}

function Large() {
  return (
    <Section id="large" title="Up close">
      <div className="table felt">
        <div className="large">
          {CARD_COLORS.map((color, i) => <PlayingCard key={color} card={n(color, [15, 9, 12, 13, 10, 14][i]!)} />)}
          {ACTIONS.map((card) => <PlayingCard key={card.kind} card={card} />)}
          <CardBack />
        </div>
      </div>
    </Section>
  );
}

function Hand({ cards }: { cards: RageCard[] }) {
  return (
    <div className="hand">
      {cards.map((card, i) => <PlayingCard key={i} card={card} />)}
    </div>
  );
}

function Trick({ plays }: { plays: Play[] }) {
  return (
    <div className="trick">
      {plays.map(([name, card, called]) => (
        <figure key={name}>
          <PlayingCard card={card} called={called} />
          <figcaption>{name}</figcaption>
        </figure>
      ))}
    </div>
  );
}

function Called() {
  const cards = (list: CalledWild[]) =>
    list.map((called, i) => <PlayingCard key={i} card={{ kind: 'wild' }} called={called} />);
  const mixed = CALLS.filter((_, i) => i % 5 === 0);
  return (
    <Section id="called" title="Wilds with a called color and number">
      <div className="table felt">
        {[-2, -1, 16, 17].map((number) => (
          <div key={number} className="called">
            {cards(CALLS.filter((called) => called.number === number))}
            <span className="strips">{cards(CALLS.filter((called) => called.number === number))}</span>
          </div>
        ))}
        <div className="called small">
          {cards(mixed)}
          <PlayingCard card={{ kind: 'wild' }} called={{ color: 'blue', number: -3 }} />
          <PlayingCard card={{ kind: 'wild' }} called={{ color: 'yellow', number: 18 }} />
          <PlayingCard card={n('red', 15)} />
          <PlayingCard card={{ kind: 'wild' }} called={{ color: 'red', number: 16 }} />
        </div>
      </div>
    </Section>
  );
}

function Phones() {
  return (
    <Section id="phone" title="Phone, 390 px wide">
      <div className="phones">
        {['light', 'dark'].map((theme) => (
          <div key={theme} id={`phone-${theme}`} className={`phone ${theme}`}>
            <p>Trick of 8, cards 74 px wide</p>
            <Trick plays={TRICK} />
            <p>Two Wilds of one color, 16 and 17, beside a real 15</p>
            <Trick plays={TWO_WILDS} />
            <p>Hand of 10, strips of 32 px</p>
            <Hand cards={HAND} />
            <p>Hand of 10, strips of 28 px</p>
            <div className="tight"><Hand cards={HAND_ACTIONS} /></div>
          </div>
        ))}
      </div>
    </Section>
  );
}

const VISIONS = [
  ['none', 'Typical vision'], ['deuteranopia', 'Deuteranopia'], ['protanopia', 'Protanopia'],
  ['tritanopia', 'Tritanopia'], ['grayscale', 'Grayscale'],
] as const;

function Vision({ matrices }: { matrices: Record<string, number[][]> }) {
  return (
    <Section id="vision" title="Color-blind simulation (Machado et al., full severity)">
      <svg width="0" height="0" style={{ position: 'absolute' }}>
        {Object.entries(matrices).map(([id, rows]) => (
          <filter key={id} id={id} colorInterpolationFilters="linearRGB">
            <feColorMatrix values={`${rows.map((row) => `${row.join(' ')} 0 0`).join(' ')} 0 0 0 1 0`} />
          </filter>
        ))}
      </svg>
      <div className="table felt">
        {VISIONS.map(([id, name]) => (
          <div key={id} className="vision">
            <h3>{name}</h3>
            <div style={{ filter: id === 'none' ? undefined : `url(#${id})` }}>
              {CARD_COLORS.map((color) => <PlayingCard key={color} card={n(color, 8)} />)}
              {ACTIONS.map((card) => <PlayingCard key={card.kind} card={card} />)}
              <PlayingCard card={{ kind: 'wild' }} called={{ color: 'red', number: 16 }} />
              <PlayingCard card={{ kind: 'wild' }} called={{ color: 'green', number: 16 }} />
              <span className="strips">{CARD_COLORS.map((color) => <PlayingCard key={color} card={n(color, 12)} />)}</span>
            </div>
          </div>
        ))}
      </div>
    </Section>
  );
}

function Marks() {
  return (
    <Section id="marks" title="Marks">
      <div className="marks">
        {CARD_COLORS.map((color) => (
          <div key={color} style={{ background: PALETTE[color].base, color: PALETTE[color].ink }}>
            {[56, 24, 14].map((size) => <span key={size} style={{ width: size }}><SuitIcon color={color} decorative /></span>)}
            {COLOR_NAMES[color]}, {MARK_NAMES[color]}
          </div>
        ))}
      </div>
    </Section>
  );
}

export function Sheet({ matrices }: { matrices: Record<string, number[][]> }) {
  return (
    <main>
      <h1>Rage: original artwork</h1>
      <Icons />
      <Large />
      <Faces />
      <Called />
      <Phones />
      <Vision matrices={matrices} />
      <Marks />
    </main>
  );
}

export function Social({ icon }: { icon: string }) {
  const cards: [RageCard, CalledWild?][] = [[n('blue', 7)], [n('green', 11)], [n('red', 15)], [n('yellow', 9)], [{ kind: 'wild' }]];
  return (
    <div className="social">
      <div className="fan">
        {cards.map(([card, called], i) => (
          <div key={i} style={{ transform: `rotate(${(i - 2) * 14}deg)`, zIndex: i }}><PlayingCard card={card} called={called} /></div>
        ))}
      </div>
      <div className="title">
        <span dangerouslySetInnerHTML={{ __html: icon }} />
        <h1>Rage</h1>
        <p>Call your tricks. Take exactly that many.</p>
        <small>An unofficial fan version</small>
      </div>
    </div>
  );
}
