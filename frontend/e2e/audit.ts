/** One thing wrong with a layout: what kind, where, and how much. */
export interface Finding {
  kind: string;
  what: string;
  detail: string;
}

/**
 * Measures the page as it stands. Runs inside the browser, so it uses nothing from
 * outside itself. The page scrolls while it works and is put back afterward.
 */
export function audit(): Finding[] {
  const found: Finding[] = [];
  const vw = document.documentElement.clientWidth;
  const vh = window.innerHeight;
  const inset = (side: string) =>
    parseFloat(getComputedStyle(document.documentElement).getPropertyValue(`--inset-${side}`)) || 0;
  const add = (kind: string, el: Element, detail: string) => {
    const label = el.getAttribute('aria-label') ?? el.textContent?.trim().replace(/\s+/g, ' ') ?? '';
    found.push({ kind, what: `${el.tagName.toLowerCase()} "${label.slice(0, 40)}"`, detail });
  };
  const roots: (Document | ShadowRoot)[] = [document];
  for (const el of document.querySelectorAll('*')) if (el.shadowRoot) roots.push(el.shadowRoot);
  const all = (selector: string) => roots.flatMap((r) => [...r.querySelectorAll<HTMLElement>(selector)]);
  const parent = (el: Element): Element | null =>
    el.parentElement ?? ((el.getRootNode() as ShadowRoot).host as Element | undefined) ?? null;
  const up = (el: Element | null, test: (el: Element) => boolean): Element | null => {
    for (let at = el; at; at = parent(at)) if (test(at)) return at;
    return null;
  };
  const modal = document.querySelector('[role=dialog]') ?? all('dialog[open]')[0];
  const visible = (el: Element) => {
    const box = el.getBoundingClientRect();
    if (box.width < 2 || box.height < 2) return false;
    if (modal && !modal.contains(el)) return false;
    // Knows about closed <details> too.
    if (!el.checkVisibility()) return false;
    return !up(el, (at) => {
      const style = getComputedStyle(at);
      return style.visibility === 'hidden' || style.display === 'none' || style.clipPath === 'inset(50%)';
    });
  };
  const scrolls = (el: Element, axis: 'X' | 'Y') =>
    !!up(el, (at) => at !== document.documentElement && /auto|scroll/.test(getComputedStyle(at)[`overflow${axis}`]));

  // Past the sides of the window. The page itself clips them, so its width does not tell.
  const wide = all('body *').filter((el) => {
    if (el.closest('.sr-only, svg') || !visible(el) || scrolls(el, 'X')) return false;
    const box = el.getBoundingClientRect();
    return box.right > vw + 1 || box.left < -1;
  });
  const over = document.documentElement.scrollWidth - vw;
  if (over > 0) add('sideways', wide.at(-1) ?? document.body, `the page is ${over}px too wide`);
  else if (wide.length) add('sideways', wide.at(-1)!, 'past the edge of the window');

  // Text: size, overlap, cut off, contrast.
  const canvas = Object.assign(document.createElement('canvas'), { width: 1, height: 1 });
  const pen = canvas.getContext('2d', { willReadFrequently: true })!;
  const paint = (colors: string[]) => {
    pen.fillStyle = '#fff';
    pen.fillRect(0, 0, 1, 1);
    for (const color of colors) {
      pen.fillStyle = color;
      pen.fillRect(0, 0, 1, 1);
    }
    return [...pen.getImageData(0, 0, 1, 1).data].slice(0, 3);
  };
  const luminance = (rgb: number[]) => {
    const [r, g, b] = rgb.map((c) => (c / 255 <= 0.03928 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  /** What is left of `rect` after everything around it that clips or scrolls. */
  const shown = (el: Element, rect: DOMRect) => {
    let { left, top, right, bottom } = rect;
    up(el, (at) => {
      const style = getComputedStyle(at);
      if (at !== document.documentElement && at !== document.body && style.overflowX !== 'visible') {
        const box = at.getBoundingClientRect();
        left = Math.max(left, box.left);
        top = Math.max(top, box.top);
        right = Math.min(right, box.right);
        bottom = Math.min(bottom, box.bottom);
      }
      return false;
    });
    return right - left > 2 && bottom - top > 2 ? new DOMRect(left, top, right - left, bottom - top) : null;
  };
  const texts: { el: Element; box: DOMRect }[] = [];
  for (const root of roots) {
    const walker = document.createTreeWalker(root === document ? document.body : root, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const el = walker.currentNode.parentElement;
      if (!el || !walker.currentNode.textContent?.trim()) continue;
      if (el.closest('svg, script, style, noscript, select, .sr-only, .playing-card') || !visible(el)) continue;
      const style = getComputedStyle(el);
      const size = parseFloat(style.fontSize);
      if (size < 12) add('small text', el, `${size}px`);
      const range = document.createRange();
      range.selectNodeContents(walker.currentNode);
      for (const rect of range.getClientRects()) {
        const box = shown(el, rect);
        if (box) texts.push({ el, box });
      }
      const behind: string[] = [];
      up(el, (at) => {
        const color = getComputedStyle(at).backgroundColor;
        behind.unshift(color);
        return /^rgb\(/.test(color);
      });
      const faded = up(el, (at) => Number(getComputedStyle(at).opacity) < 0.9);
      if (!faded) {
        const back = luminance(paint(behind));
        const front = luminance(paint([...behind, style.color]));
        const ratio = (Math.max(back, front) + 0.05) / (Math.min(back, front) + 0.05);
        const large = size >= 24 || (size >= 18.5 && Number(style.fontWeight) >= 700);
        if (ratio < (large ? 3 : 4.5)) add('contrast', el, ratio.toFixed(2));
      }
    }
  }
  for (const el of all('*')) {
    if (!visible(el) || el.closest('svg, .playing-card, .sr-only')) continue;
    const style = getComputedStyle(el);
    const hidden = /hidden|clip/.test(style.overflowX);
    // Names end in an ellipsis and have the rest as a title.
    if (el.matches('.truncate[title]')) continue;
    if (hidden && el.scrollWidth > el.clientWidth + 2 && el.textContent?.trim() && el.clientWidth > 1) {
      // WebKit may still count where a card was before it moved, so look for what is there now.
      let right = 0;
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) {
        if (!visible(walker.currentNode.parentElement!)) continue;
        const range = document.createRange();
        range.selectNodeContents(walker.currentNode);
        right = Math.max(right, range.getBoundingClientRect().right);
      }
      if (right > el.getBoundingClientRect().right + 2)
        add('cut off', el, `shows ${el.clientWidth} of ${el.scrollWidth}px`);
    }
  }
  texts.forEach((a, i) => {
    for (const b of texts.slice(i + 1)) {
      if (a.el === b.el || a.el.contains(b.el) || b.el.contains(a.el)) continue;
      const x = Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left);
      const y = Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top);
      if (x < 3 || y < 5) continue;
      const layer = (el: Element) => up(el, (at) => /fixed|sticky/.test(getComputedStyle(at).position));
      if (layer(a.el) !== layer(b.el) || scrolls(a.el, 'Y') !== scrolls(b.el, 'Y')) continue;
      add('overlap', a.el, `with "${b.el.textContent?.trim().slice(0, 30)}" by ${x.toFixed(0)}x${y.toFixed(0)}px`);
    }
  });

  // Controls: size, fields that make iOS zoom, and whether a finger reaches them.
  const start = window.scrollY;
  const frames = all('*')
    .filter((el) => el.scrollTop > 0)
    .map((el) => [el, el.scrollTop] as const);
  const hit = (el: Element, x: number, y: number) => {
    let top = document.elementFromPoint(x, y);
    while (top?.shadowRoot) {
      const inner = top.shadowRoot.elementFromPoint(x, y);
      if (!inner || inner === top) break;
      top = inner;
    }
    return !!top && (el.contains(top) || !!up(top, (at) => at === el));
  };
  const seen = new Set<Element>();
  for (const control of all('a[href], button, input, select, textarea, summary, [role=button]')) {
    if ((control as HTMLInputElement).type === 'file') continue;
    if (
      control.matches('input:not([type=radio], [type=checkbox], [type=range]), select, textarea') &&
      visible(control)
    ) {
      const size = parseFloat(getComputedStyle(control).fontSize);
      if (size < 16) add('zooms on focus', control, `${size}px text`);
    }
    // A label is part of the target of the box or choice inside it.
    const el = control.matches('[type=radio], [type=checkbox]') ? (control.closest('label') ?? control) : control;
    if (seen.has(el) || !visible(el)) continue;
    seen.add(el);
    el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    const box = el.getBoundingClientRect();
    const inText =
      el.tagName === 'A' &&
      getComputedStyle(el).display === 'inline' &&
      (parent(el)?.textContent?.trim().length ?? 0) > (el.textContent?.trim().length ?? 0) + 5;
    // The first line of a link that wraps, or the middle.
    const line = [...el.getClientRects()][0] ?? box;
    const inHand = el.matches('.hand-card');
    const cx = inText ? line.left + line.width / 2 : box.left + box.width / 2;
    const cy = inHand ? box.top + box.height * 0.3 : inText ? line.top + line.height / 2 : box.top + box.height / 2;
    if (inHand) {
      let wide = 0;
      for (let x = box.left; x < box.right; x += 2) if (hit(el, x, cy)) wide += 2;
      if (wide < 32) add('card strip', el, `${wide}px to tap`);
    } else if (
      !inText && // An invisible border around a small thing counts, as it does for a finger.
      ((box.width < 43.5 && !(hit(el, cx - 21, cy) && hit(el, cx + 21, cy))) ||
        (box.height < 43.5 && !(hit(el, cx, cy - 21) && hit(el, cx, cy + 21))))
    ) {
      add('small target', el, `${box.width.toFixed(0)}x${box.height.toFixed(0)}`);
    }
    if (inHand || (el as HTMLButtonElement).disabled) continue;
    if (cx < 0 || cx > vw || cy < 0 || cy > vh) {
      add('off screen', el, `middle at ${cx.toFixed(0)},${cy.toFixed(0)}`);
    } else if (!hit(el, cx, cy)) {
      const top = document.elementFromPoint(cx, cy);
      add(
        'covered',
        el,
        `by ${top?.tagName.toLowerCase()} "${(top?.getAttribute('aria-label') ?? top?.textContent ?? '').trim().slice(0, 30)}"`,
      );
    }
    if (box.left < inset('left') - 1 || box.right > vw - inset('right') + 1) {
      if (!scrolls(el, 'X'))
        add('under the notch', el, `from ${box.left.toFixed(0)} to ${box.right.toFixed(0)} of ${vw}`);
    }
  }

  // At the end of the page nothing more can be scrolled out from under a bar.
  window.scrollTo(0, document.documentElement.scrollHeight);
  for (const bar of all('*').filter(
    (el) => getComputedStyle(el).position === 'fixed' && !el.matches('.pointer-events-none'),
  )) {
    if (modal || !visible(bar)) continue;
    const a = bar.getBoundingClientRect();
    if (a.height > vh * 0.8) continue;
    if (a.bottom > vh - inset('bottom') + 1) add('home indicator', bar, `reaches ${a.bottom.toFixed(0)} of ${vh}`);
    for (const el of all('a[href], button, input, select, p')) {
      if (bar.contains(el) || !visible(el)) continue;
      const b = el.getBoundingClientRect();
      if (b.top < a.bottom - 4 && b.bottom > a.top + 4 && b.left < a.right && b.right > a.left)
        add('under a bar', el, `at the end of the page`);
    }
  }
  const last = Math.max(
    ...[...document.querySelectorAll('main')].map(
      (m) => m.getBoundingClientRect().bottom - (parseFloat(getComputedStyle(m).paddingBottom) || 0),
    ),
  );
  if (!modal && last > vh - inset('bottom') + 1)
    add('home indicator', document.querySelector('main')!, `ends at ${last.toFixed(0)} of ${vh}`);

  // Dialogs fit, or scroll.
  if (modal) {
    const box = modal.getBoundingClientRect();
    const fills = box.width >= vw && box.height >= vh;
    if (
      !fills &&
      (box.top < inset('top') - 1 ||
        box.bottom > vh - inset('bottom') + 1 ||
        box.left < inset('left') ||
        box.right > vw - inset('right') + 1)
    ) {
      add(
        'dialog',
        modal,
        `${box.left.toFixed(0)},${box.top.toFixed(0)} to ${box.right.toFixed(0)},${box.bottom.toFixed(0)}`,
      );
    }
  }

  // Playing a turn should not need scrolling.
  window.scrollTo(0, start);
  for (const [el, top] of frames) el.scrollTop = top;
  const game = document.querySelector('main.bg-table');
  if (game?.querySelector('[data-part=seats]') && !modal) {
    const extra = document.documentElement.scrollHeight - vh;
    if (extra > 1) add('table does not fit', game, `${extra}px more than the ${vh}px window`);
  }
  return found;
}
