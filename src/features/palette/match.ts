// Palette search: accent-insensitive (Vietnamese typed without diacritics matches),
// multi-word, ranked prefix > word start > substring > keyword > fuzzy subsequence.
// Pure and unit-tested. Adapted from PortLab (MIT, same author).
// OWNER: ui-workspace.

export function normalize(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{M}+/gu, "")
    .replace(/đ/g, "d")
    .replace(/Đ/g, "D")
    .toLowerCase()
    .replace(/\s+/g, " ")
    .trim();
}

export interface Searchable {
  title: string;
  group?: string;
  keywords?: string[];
  /** Exact navigation terms take precedence over partial matches in unrelated titles. */
  aliases?: string[];
  /** An exact stop request must stay ahead of any plugin name or alias. */
  safety?: boolean;
}

function isSubsequence(needle: string, hay: string): boolean {
  let i = 0;
  for (let j = 0; j < hay.length && i < needle.length; j++) if (hay[j] === needle[i]) i++;
  return i === needle.length;
}

function tokenScore(token: string, title: string, words: string[], keywords: string[], group: string): number {
  if (title.startsWith(token)) return 10;
  if (words.some((w) => w.startsWith(token))) return 8;
  if (title.includes(token)) return 6;
  if (keywords.some((k) => k.startsWith(token))) return 5;
  if (keywords.some((k) => k.includes(token))) return 4;
  if (group.includes(token)) return 2;
  if (token.length >= 2 && isSubsequence(token, title.replace(/ /g, ""))) return 1;
  return 0;
}

/** 0 = no match; higher is better. An empty query matches everything with score 1. */
export function scoreItem(query: string, item: Searchable): number {
  const q = normalize(query);
  if (!q) return 1;
  const title = normalize(item.title);
  if (item.safety && (title === q || item.keywords?.some((term) => normalize(term) === q))) return Infinity;
  const words = title.split(/[\s:·/,.()…-]+/).filter(Boolean);
  const aliases = (item.aliases ?? []).map(normalize);
  // A title prefix is worth at most ten points per token. Reserve the same
  // bonus as an exact title for navigation aliases (e.g. "hàn" vs "vận hành").
  if (aliases.includes(q)) return 20 + q.split(" ").length * 10;
  const keywords = [...(item.keywords ?? []).map(normalize), ...aliases];
  const group = normalize(item.group ?? "");
  let total = 0;
  for (const token of q.split(" ")) {
    const score = tokenScore(token, title, words, keywords, group);
    if (score === 0) return 0;
    total += score;
  }
  // An exact title wins; shorter titles are slightly preferred.
  if (title === q) total += 20;
  return total + 1 / (1 + title.length / 40);
}

/** Items that match, best first; the original order breaks ties and is kept for an empty query. */
export function filterAndRank<T extends Searchable>(items: T[], query: string): T[] {
  if (!normalize(query)) return items;
  return items
    .map((item, index) => ({ item, index, score: scoreItem(query, item) }))
    .filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score || a.index - b.index)
    .map((x) => x.item);
}

/** Cluster ranked items by group, groups ordered by their best item. */
export function groupRanked<T extends { group: string }>(items: T[]): [string, T[]][] {
  const groups = new Map<string, T[]>();
  for (const item of items) {
    const list = groups.get(item.group);
    if (list) list.push(item);
    else groups.set(item.group, [item]);
  }
  return [...groups.entries()];
}
