/**
 * The search palette's engine: query → matcher. Pure functions, no DOM.
 *
 * Two modes, decided from the query text alone (there is no toggle button):
 *  - regex — a `/pattern/flags` literal or an unterminated `/pattern` prefix.
 *    `i` is added unless the flags say otherwise; matching always runs with
 *    `g` so every occurrence can be walked for highlighting.
 *  - fuzzy — everything else: space-separated terms are AND-ed, each matched
 *    as an in-order subsequence that prefers word starts and runs of
 *    consecutive letters. Smart case: a capital in a term makes it case-sensitive.
 *
 * Every match returns the matched character indices so the UI can highlight
 * in place (`toParts`).
 */

import { errorMessage } from '@/lib/utils';

interface Term {
  text: string;
  caseSensitive: boolean;
}

/** A `cat:<name>` filter peeled off the query; `''`/`general` means uncategorised. */
interface Scoped {
  category?: string;
}

export type Plan =
  | ({ mode: 'empty'; ok: true } & Scoped)
  | ({ mode: 'fuzzy'; ok: true; terms: Term[] } & Scoped)
  | ({ mode: 'regex'; ok: true; re: RegExp } & Scoped)
  | ({ mode: 'regex'; ok: false; error: string } & Scoped);

/**
 * Splits `cat:health` / `cat:"two words"` tokens (case-insensitive) out of a
 * query; the last one wins. Returns the query without them.
 */
export function peelCategory(raw: string): { rest: string; category?: string } {
  let category: string | undefined;
  const rest = raw
    .replace(/(^|\s)cat:(?:"([^"]*)"|(\S*))/gi, (_m, lead: string, quoted?: string, bare?: string) => {
      category = (quoted ?? bare ?? '').trim();
      return lead;
    })
    .replace(/\s+/g, ' ')
    .trim();
  return category === undefined ? { rest } : { rest, category };
}

interface TermMatch {
  score: number;
  /** Matched character indices in the text (ascending). */
  positions: number[];
}

export interface MatchResult {
  score: number;
  /** One entry per input field, each the matched indices in that field (may be unsorted). */
  positions: number[][];
}

export interface Part {
  text: string;
  hit: boolean;
}

/** A hit that starts a word is worth more than one buried in it. */
function startBonus(text: string, i: number): number {
  return i === 0 || !/[\p{L}\p{N}]/u.test(text[i - 1]) ? 2 : 0;
}

/**
 * `pattern` as an in-order subsequence of `text`: tried from every place the
 * first letter occurs, scoring word starts and consecutive letters up and
 * the span's gaps down, keeping the best. Null when the letters aren't there.
 */
function fuzzyMatch(pattern: string, text: string, caseSensitive: boolean): TermMatch | null {
  const T = caseSensitive ? text : text.toLowerCase();
  const P = caseSensitive ? pattern : pattern.toLowerCase();
  let best: TermMatch | null = null;
  for (let start = T.indexOf(P[0]); start !== -1; start = T.indexOf(P[0], start + 1)) {
    const positions = [start];
    let score = 1 + startBonus(text, start);
    let j = start;
    for (let i = 1; i < P.length; i++) {
      j = T.indexOf(P[i], j + 1);
      if (j === -1) return best; // nothing later can complete either
      score += 1 + (j === positions[i - 1] + 1 ? 3 : startBonus(text, j));
      positions.push(j);
    }
    score -= (j - start + 1 - P.length) / 2;
    if (!best || score > best.score) best = { score, positions };
  }
  return best;
}

function regexFrom(pattern: string, flags: string): Plan {
  let f = flags;
  if (!f.includes('i')) f += 'i';
  if (!f.includes('g')) f += 'g';
  try {
    return { mode: 'regex', ok: true, re: new RegExp(pattern, f) };
  } catch (e) {
    return { mode: 'regex', ok: false, error: errorMessage(e) };
  }
}

/** Parse the raw query into a plan. */
export function parseQuery(raw: string): Plan {
  const { rest, category } = peelCategory(raw);
  const plan = parseTerms(rest);
  return category === undefined ? plan : { ...plan, category };
}

function parseTerms(raw: string): Plan {
  const q = raw.trim();
  if (!q) return { mode: 'empty', ok: true };
  const lit = /^\/(.*)\/([a-z]*)$/i.exec(q);
  if (lit) return regexFrom(lit[1], lit[2]);
  if (q.startsWith('/')) return regexFrom(q.slice(1), '');
  const terms = q
    .split(/\s+/)
    .filter(Boolean)
    .map((text): Term => ({ text, caseSensitive: /[A-Z]/.test(text) }));
  return { mode: 'fuzzy', ok: true, terms };
}

function regexRanges(re: RegExp, s: string): [number, number][] {
  const out: [number, number][] = [];
  re.lastIndex = 0;
  let m: RegExpExecArray | null = re.exec(s);
  while (m) {
    const start = m.index;
    const end = Math.min(start + Math.max(m[0].length, 1), s.length);
    out.push([start, end]);
    if (re.lastIndex <= start) re.lastIndex = start + 1;
    m = re.exec(s);
  }
  return out;
}

/**
 * Match one item. `fields` is ordered, title first — it carries full weight,
 * secondary fields 0.85×. Regex mode scores by match count.
 */
export function matchItem(plan: Plan, fields: string[]): MatchResult | null {
  if (plan.mode === 'empty' || !plan.ok) return null;
  const positions: number[][] = fields.map(() => []);
  let score = 0;
  if (plan.mode === 'regex') {
    let any = false;
    fields.forEach((f, fi) => {
      const ranges = regexRanges(plan.re, f);
      if (ranges.length === 0) return;
      any = true;
      score += ranges.length;
      for (const [s, e] of ranges) for (let k = s; k < e; k++) positions[fi].push(k);
    });
    return any ? { score, positions } : null;
  }
  for (const term of plan.terms) {
    let best: TermMatch | null = null;
    let bi = -1;
    fields.forEach((f, fi) => {
      const r = fuzzyMatch(term.text, f, term.caseSensitive);
      if (r && (!best || r.score > best.score)) {
        best = r;
        bi = fi;
      }
    });
    if (!best) return null;
    const b: TermMatch = best;
    score += b.score * (bi === 0 ? 1 : 0.85);
    positions[bi].push(...b.positions);
  }
  return { score, positions };
}

/** Split `text` into runs for highlighting: `[{text, hit}]` with matched indices merged. */
export function toParts(text: string, positions: number[] | undefined): Part[] {
  if (!positions?.length) return [{ text, hit: false }];
  const set = new Set(positions);
  const parts: Part[] = [];
  let cur = '';
  let hit = set.has(0);
  for (let i = 0; i < text.length; i++) {
    const h = set.has(i);
    if (h !== hit) {
      if (cur) parts.push({ text: cur, hit });
      cur = '';
      hit = h;
    }
    cur += text[i];
  }
  if (cur) parts.push({ text: cur, hit });
  return parts;
}
