// What the Vision panel shows while the project has no job, and on "+": a new job on the user's own
// camera first, then the ready-made practice scenes, grouped by what they teach, each with
// a picture of its scene. OWNER: ui-vision.
import { IconArrowLeft, IconEye, IconPlus } from "@tabler/icons-react";
import { useT } from "../../i18n";
import belt from "./practice/belt.jpg";
import bin from "./practice/bin.jpg";
import checks from "./practice/checks.jpg";
import codes from "./practice/codes.jpg";
import kinds from "./practice/kinds.jpg";
import shiny from "./practice/shiny.jpg";
import table from "./practice/table.jpg";
import text from "./practice/text.jpg";
import wide from "./practice/wide.jpg";

/** A ready-made practice job. The pictures are the core's own practice cameras
 * (`crates/deltax-core/tests/practice_pictures.rs` takes them). */
export type PracticeKind = "table" | "belt" | "bin" | "wide" | "checks" | "codes" | "text" | "shiny" | "kinds";

const PICTURES: Record<PracticeKind, string> = { table, belt, bin, wide, checks, codes, text, shiny, kinds };

/** The practice scenes, grouped by what they teach. */
export const PRACTICE_GROUPS: { id: "find" | "check" | "hard"; kinds: PracticeKind[] }[] = [
  { id: "find", kinds: ["table", "belt", "bin", "wide"] },
  { id: "check", kinds: ["checks", "codes", "text"] },
  { id: "hard", kinds: ["shiny", "kinds"] },
];

export function PracticeStart({
  busy,
  onNew,
  onPractice,
  onBack,
}: {
  busy: boolean;
  /** Back to the jobs the project has; absent when it has none. */
  onBack?: () => void;
  onNew(): void;
  onPractice(kind: PracticeKind): void;
}) {
  const t = useT();
  return (
    <div className="vis vis-start">
      {onBack ? (
        <div className="row">
          <button type="button" className="btn sm" onClick={onBack}>
            <IconArrowLeft size={15} aria-hidden />
            {t("vision.empty.back")}
          </button>
        </div>
      ) : null}
      <header className="vis-start-head">
        <IconEye size={30} stroke={1.4} aria-hidden />
        <h2>{t("vision.empty.title")}</h2>
        <p>{t("vision.empty.text")}</p>
        <div className="vis-start-actions">
          <button type="button" className="btn primary" disabled={busy} onClick={onNew}>
            <IconPlus size={15} aria-hidden />
            {t("vision.empty.new")}
          </button>
          <button type="button" className="btn" disabled={busy} onClick={() => onPractice("table")}>
            {t("vision.empty.first")}
          </button>
        </div>
        <p className="vis-note">{t("vision.empty.newHint")}</p>
      </header>
      <section className="vis-start-practice" aria-labelledby="vis-start-practice">
        <h3 id="vis-start-practice">{t("vision.empty.practiceTitle")}</h3>
        <p className="vis-note">{t("vision.empty.practiceHint")}</p>
        {PRACTICE_GROUPS.map((group) => (
          <div key={group.id} className="vis-start-group" role="group" aria-labelledby={`vis-start-${group.id}`}>
            <h4 id={`vis-start-${group.id}`}>{t(`vision.empty.group.${group.id}`)}</h4>
            <div className="vis-start-cards">
              {group.kinds.map((kind) => (
                <button
                  key={kind}
                  type="button"
                  className="vis-start-card"
                  disabled={busy}
                  onClick={() => onPractice(kind)}
                >
                  <img src={PICTURES[kind]} alt="" width={160} height={120} loading="lazy" />
                  <span className="vis-start-card-text">
                    <span className="vis-start-card-title">{t(`vision.empty.card.${kind}`)}</span>
                    <span className="vis-start-card-line">{t(`vision.empty.card.${kind}.line`)}</span>
                  </span>
                </button>
              ))}
            </div>
          </div>
        ))}
      </section>
    </div>
  );
}
