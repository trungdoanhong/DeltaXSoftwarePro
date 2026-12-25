// The step-by-step guides in guide/ are Markdown, so the same file reads well on GitHub
// and inside the app. This reads the small part of Markdown those files use.
// OWNER: ui-templates.

export type Inline = { kind: "text" | "strong" | "code"; text: string };

export type Block =
  | { kind: "heading" | "text" | "note"; text: string }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "table"; head: string[]; rows: string[][] }
  | { kind: "code"; text: string }
  | { kind: "image"; alt: string; src: string };

export interface GuideStep {
  /** The "## " heading. The first step is the introduction and has none. */
  title: string;
  blocks: Block[];
}

export interface GuideText {
  title: string;
  steps: GuideStep[];
}

const LIST = /^(?:(-)|\d+\.) +(.*)$/;
const IMAGE = /^!\[([^\]]*)\]\(([^)]+)\)$/;

const cells = (line: string) => line.trim().replace(/^\||\|$/g, "").split("|").map((cell) => cell.trim());

/** `**bold**` and `` `code` `` inside a line. */
export function inline(text: string): Inline[] {
  return text.split(/(\*\*.+?\*\*|`[^`]+`)/).filter(Boolean).map((part) =>
    part.startsWith("**") ? { kind: "strong", text: part.slice(2, -2) }
      : part.startsWith("`") ? { kind: "code", text: part.slice(1, -1) }
        : { kind: "text", text: part });
}

export function parseGuide(source: string): GuideText {
  const guide: GuideText = { title: "", steps: [{ title: "", blocks: [] }] };
  const lines = source.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const blocks = guide.steps[guide.steps.length - 1].blocks;
    /** The lines from here on that match, without moving past the last one. */
    const take = (same: (line: string) => boolean) => {
      const from = i;
      while (i + 1 < lines.length && same(lines[i + 1])) i++;
      return lines.slice(from, i + 1);
    };
    const image = line.match(IMAGE);
    const list = line.match(LIST);
    if (!line.trim()) continue;
    if (line.startsWith("# ")) guide.title = line.slice(2);
    else if (line.startsWith("## ")) guide.steps.push({ title: line.slice(3), blocks: [] });
    else if (line.startsWith("### ")) blocks.push({ kind: "heading", text: line.slice(4) });
    else if (line.startsWith("```")) {
      const from = i + 1;
      while (i + 1 < lines.length && !lines[++i].startsWith("```"));
      blocks.push({ kind: "code", text: lines.slice(from, i).join("\n") });
    } else if (image) blocks.push({ kind: "image", alt: image[1], src: image[2] });
    else if (line.startsWith(">")) {
      const text = take((next) => next.startsWith(">")).map((row) => row.replace(/^> ?/, "")).join(" ");
      blocks.push({ kind: "note", text });
    } else if (line.startsWith("|")) {
      const [head, , ...rows] = take((next) => next.startsWith("|")).map(cells);
      blocks.push({ kind: "table", head, rows });
    } else if (list) {
      const ordered = !list[1];
      const items = take((next) => { const m = next.match(LIST); return !!m && !m[1] === ordered; });
      blocks.push({ kind: "list", ordered, items: items.map((item) => item.match(LIST)![2]) });
    } else {
      const text = take((next) => !!next.trim() && !/^(#|>|\||```|!\[)/.test(next) && !LIST.test(next)).join(" ");
      blocks.push({ kind: "text", text });
    }
  }
  return guide;
}
