// The guide to the carton packing cell, beside the panels it talks about: one step at a
// time, from the Markdown files in guide/. It only shows text and never sends anything to a device.
// OWNER: ui-templates.
import "./guide.css";
import { IconAlertTriangle, IconArrowLeft, IconArrowRight } from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import type { Language } from "../../api/types";
import { Spinner } from "../../components/Spinner";
import cellPicture from "./guide/cell.svg";
import plcPicture from "./guide/plc.svg";
import { getLanguage, useT } from "../../i18n";
import { setGuideStep, useCellGuide } from "./guideStore";
import { inline, parseGuide, type Block, type GuideText } from "./guideText";

const PICTURES: Record<string, string> = { "cell.svg": cellPicture, "plc.svg": plcPicture };

const SOURCES: Record<Language, () => Promise<{ default: string }>> = {
  en: () => import("./guide/packing-cartons.md?raw"),
  vi: () => import("./guide/packing-cartons.vi.md?raw"),
};

function Line({ text }: { text: string }) {
  return <>{inline(text).map((part, i) =>
    part.kind === "strong" ? <strong key={i}>{part.text}</strong>
      : part.kind === "code" ? <code key={i}>{part.text}</code>
        : part.text)}</>;
}

function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case "heading": return <h3><Line text={block.text} /></h3>;
    case "text": return <p><Line text={block.text} /></p>;
    case "note": return <p className="cg-note"><IconAlertTriangle size={16} aria-hidden /><span><Line text={block.text} /></span></p>;
    case "code": return <pre className="mono" tabIndex={0}>{block.text}</pre>;
    case "image": return <img src={PICTURES[block.src]} alt={block.alt} />;
    case "list": {
      const List = block.ordered ? "ol" : "ul";
      return <List>{block.items.map((item) => <li key={item}><Line text={item} /></li>)}</List>;
    }
    case "table": return (
      <div className="cg-table" tabIndex={0}>
        <table>
          <thead><tr>{block.head.map((cell) => <th key={cell}><Line text={cell} /></th>)}</tr></thead>
          <tbody>{block.rows.map((row) => (
            <tr key={row[0]}>{row.map((cell, i) => <td key={i}><Line text={cell} /></td>)}</tr>
          ))}</tbody>
        </table>
      </div>
    );
  }
}

export function CellGuide() {
  const t = useT();
  const language = getLanguage();
  const [loaded, setLoaded] = useState<{ language: Language; guide: GuideText } | null>(null);
  const [failed, setFailed] = useState(false);
  const wanted = useCellGuide((s) => s.step);
  const body = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let alive = true;
    setFailed(false);
    SOURCES[language]().then(
      (file) => alive && setLoaded({ language, guide: parseGuide(file.default) }),
      () => alive && setFailed(true),
    );
    return () => { alive = false; };
  }, [language]);

  useEffect(() => { body.current?.scrollTo({ top: 0 }); }, [wanted]);

  if (failed) return <p className="cg-status">{t("cellGuide.failed")}</p>;
  if (!loaded) return <div className="cg-status"><Spinner /></div>;

  const { title, steps } = loaded.guide;
  const step = Math.min(wanted, steps.length - 1);
  const name = (i: number) => (i === 0 ? t("cellGuide.overview") : `${i}. ${steps[i].title}`);
  return (
    <section className="cg-root" aria-label={title} lang={loaded.language}>
      <header>
        <select className="input" aria-label={t("cellGuide.steps")} value={step}
          onChange={(e) => setGuideStep(Number(e.target.value))}>
          {steps.map((_, i) => <option key={i} value={i}>{name(i)}</option>)}
        </select>
      </header>
      <div className="cg-body scroll" ref={body}>
        <h2>{step === 0 ? title : steps[step].title}</h2>
        {steps[step].blocks.map((block, i) => <BlockView key={`${step}-${i}`} block={block} />)}
      </div>
      <footer>
        <button type="button" className="btn sm" disabled={step === 0} onClick={() => setGuideStep(step - 1)}>
          <IconArrowLeft size={15} aria-hidden />{t("cellGuide.back")}
        </button>
        <span>{t("cellGuide.progress", { n: step, total: steps.length - 1 })}</span>
        <button type="button" className="btn sm" disabled={step === steps.length - 1} onClick={() => setGuideStep(step + 1)}>
          {t("cellGuide.next")}<IconArrowRight size={15} aria-hidden />
        </button>
      </footer>
    </section>
  );
}
