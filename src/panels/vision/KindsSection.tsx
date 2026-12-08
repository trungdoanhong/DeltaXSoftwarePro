// The kinds of one part: parts that look alike, all found as this part, told apart by
// examples named on the picture, then trained. OWNER: ui-vision.
import { IconTrash } from "@tabler/icons-react";
import { useState } from "react";
import type { FoundPart, PartKinds, VisionPart } from "../../api/types";
import { Collapsible } from "../../components/Collapsible";
import { useT } from "../../i18n";
import { CommitText } from "./fields";

interface Props {
  jobId: string;
  part: VisionPart;
  /** The parts found on the picture shown. */
  found: readonly FoundPart[];
  /** The kind whose examples the next clicks on the picture name; null: none. */
  naming: string | null;
  setNaming: (kind: string | null) => void;
  onChange: (kinds: PartKinds | null) => void;
  train: () => void;
  /** The practice camera of look-alikes: lay its parts out anew. */
  layOut: (() => void) | null;
}

/** The most kinds a part is sorted into (as the core takes). */
const MAX_KINDS = 12;

export function KindsSection({ jobId, part, found, naming, setNaming, onChange, train, layOut }: Props) {
  const t = useT();
  const kinds = part.kinds ?? null;
  const names = kinds?.names ?? [];
  const samples = kinds?.samples ?? [];
  const [draft, setDraft] = useState("");
  const count = (kind: string) => samples.filter((s) => s.kind === kind).length;
  const taken = (name: string) => names.some((n) => n.toLowerCase() === name.trim().toLowerCase());
  const save = (next: PartKinds) => onChange(next.names.length ? next : null);
  const empty: PartKinds = { names: [], samples: [], trained: null, minAgree: 0.66 };

  const add = () => {
    const name = draft.trim();
    if (!name || taken(name) || names.length >= MAX_KINDS) return;
    save({ ...(kinds ?? empty), names: [...names, name] });
    setDraft("");
  };
  const rename = (old: string, name: string) =>
    kinds &&
    save({
      ...kinds,
      names: names.map((n) => (n === old ? name : n)),
      samples: samples.map((s) => (s.kind === old ? { ...s, kind: name } : s)),
    });
  const remove = (kind: string) => {
    if (!kinds) return;
    if (naming === kind) setNaming(null);
    save({ ...kinds, names: names.filter((n) => n !== kind), samples: samples.filter((s) => s.kind !== kind), trained: null });
  };

  // What the picture shows of this part: by kind, and those not sure.
  const mine = found.filter((f) => f.part === part.id);
  const seen = names.map((n) => [n, mine.filter((f) => !f.unclear && f.kind === n).length] as const).filter(([, n]) => n > 0);
  const unsure = mine.filter((f) => f.unclear === "kind").length;
  const ready = names.length >= 2 && names.every((n) => count(n) >= 2);
  const model = kinds?.trained ?? null;

  return (
    <Collapsible
      id={`vision.kinds.${jobId}.${part.id}`}
      title={kinds ? t("vision.kinds.titleCount", { n: names.length }) : t("vision.kinds.title")}
      defaultOpen={Boolean(kinds)}
    >
      <div className="vis-kinds">
        <p className="vis-note">{t("vision.kinds.hint")}</p>
        {names.length ? (
          <ul className="vis-kind-list">
            {names.map((name) => (
              <li key={name} className="row">
                <CommitText
                  className="input grow"
                  value={name}
                  label={t("vision.kinds.name")}
                  valid={(text) => text === name || !taken(text)}
                  onCommit={(text) => rename(name, text)}
                />
                <span className={count(name) >= 2 ? "chip" : "chip warn"}>{t("vision.kinds.examples", { n: count(name) })}</span>
                <button
                  type="button"
                  className="btn sm"
                  aria-pressed={naming === name}
                  title={t("vision.kinds.nameHint", { kind: name })}
                  onClick={() => setNaming(naming === name ? null : name)}
                >
                  {t("vision.kinds.nameOn")}
                </button>
                <button type="button" className="btn icon ghost" title={t("vision.kinds.remove")} aria-label={t("vision.kinds.remove")} onClick={() => remove(name)}>
                  <IconTrash size={15} aria-hidden />
                </button>
              </li>
            ))}
          </ul>
        ) : null}
        {naming ? <p className="vis-note">{t("vision.kinds.clicking", { kind: naming })}</p> : null}
        {names.length < MAX_KINDS ? (
          <form
            className="row"
            onSubmit={(e) => {
              e.preventDefault();
              add();
            }}
          >
            <input
              className="input grow"
              value={draft}
              placeholder={t("vision.kinds.newPlaceholder")}
              aria-label={t("vision.kinds.new")}
              onChange={(e) => setDraft(e.target.value)}
            />
            <button type="submit" className="btn sm" disabled={!draft.trim() || taken(draft)}>
              {t("vision.kinds.add")}
            </button>
          </form>
        ) : null}

        {names.length ? (
          <div className="row vis-wrap">
            <button type="button" className={model ? "btn sm" : "btn sm primary"} disabled={!ready} onClick={train}>
              {t("vision.kinds.train")}
            </button>
            {layOut ? (
              <button type="button" className="btn sm" onClick={layOut}>
                {t("vision.kinds.layOut")}
              </button>
            ) : null}
          </div>
        ) : null}
        {names.length && !ready ? <p className="vis-note">{t("vision.kinds.needExamples")}</p> : null}
        {model ? (
          <p className={model.error > 0.1 ? "vis-note warn" : "vis-note"}>
            {t("vision.kinds.trained", { n: model.samples, pct: (model.error * 100).toFixed(1) })}
          </p>
        ) : names.length && ready ? (
          <p className="vis-note warn">{t("vision.kinds.untrained")}</p>
        ) : null}
        {model && (seen.length || unsure) ? (
          <p className="small">
            {t("vision.kinds.seen", { list: seen.map(([n, k]) => `${n} ${k}`).join(" · ") || "—" })}
            {unsure ? ` · ${t("vision.kinds.unsure", { n: unsure })}` : ""}
          </p>
        ) : null}
      </div>
    </Collapsible>
  );
}
