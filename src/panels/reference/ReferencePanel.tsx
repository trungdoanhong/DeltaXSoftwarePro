// GScript reference panel: short lessons to learn the language, and every keyword, command,
// function and device command to look up, each with an example to insert into the open
// program. The entries are the core's reference (the same the editor's hover help and AI
// assistants read), in the app's language.
// OWNER: ui-program.
import { IconArrowLeft, IconChevronRight, IconCopy, IconRowInsertBottom, IconSearch, IconX } from "@tabler/icons-react";
import { deviceInUse } from "../../store/inUse";
import { useEffect, useMemo, useState } from "react";
import type { Language, ReferenceCategory, ReferenceItem } from "../../api/types";
import { Segmented } from "../../components/Segmented";
import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { programInsert } from "../../store/programInsert";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { loadReference, summaryIn } from "../program/referenceData";
import { GUIDES, type Guide } from "./guides";
import "./ReferencePanel.css";

type View = "guides" | "entries";
const CATEGORIES: readonly ReferenceCategory[] = ["keyword", "primitive", "function", "deviceCommand"];

/** What the panel showed, kept while it is closed. */
const memory = { view: "guides" as View, query: "", guide: null as string | null, device: null as string | null };

const keyOf = (item: ReferenceItem) => `${item.category}:${item.name}`;

/** The entries that match a search, in the app's language or in English. */
export function matchEntries(items: readonly ReferenceItem[], query: string): ReferenceItem[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...items];
  const score = (item: ReferenceItem) => {
    const name = item.name.toLowerCase();
    if (name === q) return 0;
    if (name.startsWith(q)) return 1;
    if (name.includes(q) || item.signature.toLowerCase().includes(q)) return 2;
    return 3;
  };
  return items
    .filter((item) =>
      [item.name, item.signature, item.summary, item.summaryVi ?? ""].some((text) => text.toLowerCase().includes(q)),
    )
    .sort((a, b) => score(a) - score(b));
}

function insert(code: string, t: ReturnType<typeof useT>) {
  if (programInsert.insertLine(code.replace(/\n+$/, ""))) ui.toast("success", t("reference.inserted"));
  else ui.toast("warning", t("reference.noProgram"));
}

async function copy(code: string, t: ReturnType<typeof useT>) {
  try {
    await navigator.clipboard.writeText(code);
    ui.toast("success", t("reference.copied"));
  } catch (e) {
    ui.toastError(e);
  }
}

function CodeBlock({ code, label }: { code: string; label: string }) {
  const t = useT();
  return (
    <div className="ref-code">
      <pre aria-label={label}>{code.replace(/\n+$/, "")}</pre>
      <div className="ref-code-actions">
        <button type="button" className="btn sm" onClick={() => insert(code, t)}>
          <IconRowInsertBottom size={14} aria-hidden />
          {t("reference.insert")}
        </button>
        <button type="button" className="btn ghost sm" onClick={() => void copy(code, t)}>
          <IconCopy size={14} aria-hidden />
          {t("reference.copy")}
        </button>
      </div>
    </div>
  );
}

// ── lessons ──

function GuideList({ guides, onOpen }: { guides: readonly Guide[]; onOpen: (id: string) => void }) {
  const t = useT();
  return (
    <div className="ref-scroll">
      <p className="ref-intro">{t("reference.guides.intro")}</p>
      <ol className="ref-guides">
        {guides.map((guide) => (
          <li key={guide.id}>
            <button type="button" className="ref-guide" onClick={() => onOpen(guide.id)}>
              <span className="ref-guide-number">{GUIDES.indexOf(guide) + 1}</span>
              <span className="ref-guide-body">
                <span className="ref-guide-title">{t(`reference.guide.${guide.id}.title`)}</span>
                <span className="ref-guide-lead">{t(`reference.guide.${guide.id}.text`).split(/(?<=\.)\s/)[0]}</span>
              </span>
              <IconChevronRight size={15} aria-hidden />
            </button>
          </li>
        ))}
      </ol>
    </div>
  );
}

function GuideView({ guide, onBack, onEntry }: { guide: Guide; onBack: () => void; onEntry: (name: string) => void }) {
  const t = useT();
  const title = t(`reference.guide.${guide.id}.title`);
  return (
    <div className="ref-scroll">
      <button type="button" className="btn ghost sm ref-back" onClick={onBack}>
        <IconArrowLeft size={14} aria-hidden />
        {t("reference.back")}
      </button>
      <article className="ref-article">
        <h3>
          {GUIDES.indexOf(guide) + 1}. {title}
        </h3>
        {t(`reference.guide.${guide.id}.text`)
          .split("\n\n")
          .map((paragraph, i) => (
            <p key={i}>{paragraph}</p>
          ))}
        <CodeBlock code={t(`reference.guide.${guide.id}.code`)} label={title} />
        <div className="ref-related">
          <span className="ref-label">{t("reference.related")}</span>
          {guide.related.map((name) => (
            <button key={name} type="button" className="ref-chip" onClick={() => onEntry(name)}>
              {name}
            </button>
          ))}
        </div>
      </article>
    </div>
  );
}

// ── entries ──

function Entry({ item, open, onToggle, language }: { item: ReferenceItem; open: boolean; onToggle: () => void; language: Language }) {
  const t = useT();
  return (
    <li className={`ref-entry${open ? " open" : ""}`}>
      <button type="button" className="ref-entry-head" aria-expanded={open} onClick={onToggle}>
        <IconChevronRight size={13} className="ref-entry-chevron" aria-hidden />
        <span className="ref-entry-name">{item.name}</span>
        <span className="ref-entry-signature">{item.signature}</span>
      </button>
      {open ? (
        <div className="ref-entry-body">
          <code className="ref-entry-full">{item.signature}</code>
          <p>{summaryIn(item, language)}</p>
          {item.example ? <CodeBlock code={item.example} label={`${t("reference.example")}: ${item.name}`} /> : null}
        </div>
      ) : null}
    </li>
  );
}

export function ReferencePanel(_props: PanelProps) {
  const t = useT();
  const language = useApp((s) => s.settings?.language ?? "en");
  const devicesById = useApp((s) => s.devices);
  const deviceOrder = useApp((s) => s.deviceOrder);
  const activeDevice = useUi((s) => s.activeDevice);

  const [view, setViewState] = useState<View>(memory.view);
  const [query, setQueryState] = useState(memory.query);
  const [guideId, setGuideState] = useState<string | null>(memory.guide);
  const [chosen, setChosenState] = useState<string | null>(memory.device);
  const [openEntry, setOpenEntry] = useState<string | null>(null);
  const setView = (next: View) => setViewState((memory.view = next));
  const setQuery = (next: string) => setQueryState((memory.query = next));
  const setGuide = (next: string | null) => setGuideState((memory.guide = next));
  const setChosen = (next: string | null) => setChosenState((memory.device = next));

  const devices = deviceOrder.map((id) => devicesById[id]).filter(Boolean);
  const device = (chosen != null ? devicesById[chosen] : undefined) ?? deviceInUse(devices, activeDevice);
  const profile = device?.config.profile ?? null;

  const [items, setItems] = useState<ReferenceItem[] | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let current = true;
    setFailed(false);
    loadReference(profile).then(
      (next) => {
        if (current) setItems(next);
      },
      () => {
        if (current) setFailed(true);
      },
    );
    return () => {
      current = false;
    };
  }, [profile]);

  const matching = useMemo(() => matchEntries(items ?? [], query), [items, query]);
  const q = query.trim().toLowerCase();
  const guides = GUIDES.filter(
    (g) =>
      !q ||
      [`reference.guide.${g.id}.title`, `reference.guide.${g.id}.text`, `reference.guide.${g.id}.code`].some((key) =>
        t(key).toLowerCase().includes(q),
      ) ||
      g.related.some((name) => name.toLowerCase().includes(q)),
  );
  const guide = guideId ? GUIDES.find((g) => g.id === guideId) : undefined;

  const showEntry = (name: string) => {
    setView("entries");
    setQuery(name);
    const found = (items ?? []).find((item) => item.name.toLowerCase() === name.toLowerCase());
    setOpenEntry(found ? keyOf(found) : null);
  };

  return (
    <div className="ref-root">
      <div className="ref-toolbar">
        <label className="ref-search">
          <IconSearch size={14} aria-hidden />
          <input
            type="text"
            value={query}
            spellCheck={false}
            placeholder={t("reference.search")}
            aria-label={t("reference.search")}
            onChange={(e) => {
              setQuery(e.target.value);
              if (view === "guides") setGuide(null);
            }}
          />
          {query ? (
            <button type="button" className="ref-search-clear" aria-label={t("reference.clear")} onClick={() => setQuery("")}>
              <IconX size={13} />
            </button>
          ) : null}
        </label>
        <Segmented
          label={t("panel.reference.title")}
          options={[
            { value: "guides", label: t("reference.view.guides") },
            { value: "entries", label: t("reference.view.entries") },
          ]}
          value={view}
          onChange={setView}
        />
      </div>

      {view === "guides" ? (
        guide && !q ? (
          <GuideView guide={guide} onBack={() => setGuide(null)} onEntry={showEntry} />
        ) : guides.length ? (
          <GuideList guides={guides} onOpen={(id) => { setQuery(""); setGuide(id); }} />
        ) : (
          <div className="ref-empty">{t("reference.none", { q: query.trim() })}</div>
        )
      ) : (
        <>
          <div className="ref-device">
            <label className="label" htmlFor="ref-device">
              {t("reference.device")}
            </label>
            <select
              id="ref-device"
              className="select"
              value={device?.config.id ?? ""}
              onChange={(e) => setChosen(e.target.value || null)}
            >
              <option value="">{t("reference.device.none")}</option>
              {devices.map((d) => (
                <option key={d.config.id} value={d.config.id}>
                  {d.config.name} ({d.config.id})
                </option>
              ))}
            </select>
            {items ? <span className="ref-count">{t("reference.count", { n: matching.length })}</span> : null}
          </div>
          {failed ? (
            <div className="ref-empty">{t("reference.failed")}</div>
          ) : !items ? (
            <div className="ref-empty">
              <Spinner size={14} />
              {t("reference.loading")}
            </div>
          ) : matching.length === 0 && q ? (
            <div className="ref-empty">{t("reference.none", { q: query.trim() })}</div>
          ) : (
            <div className="ref-scroll">
              {CATEGORIES.map((category) => {
                const list = matching.filter((item) => item.category === category);
                if (category === "deviceCommand" && !profile) {
                  return q ? null : (
                    <section key={category} className="ref-section">
                      <h3 className="ref-label">{t("reference.cat.deviceCommand", { name: "…" })}</h3>
                      <p className="ref-note">{t("reference.noDevice")}</p>
                    </section>
                  );
                }
                if (!list.length) return null;
                return (
                  <section key={category} className="ref-section">
                    <h3 className="ref-label">
                      {category === "deviceCommand"
                        ? t("reference.cat.deviceCommand", { name: device?.config.name ?? "" })
                        : t(`reference.cat.${category}`)}
                    </h3>
                    {category === "deviceCommand" && language !== "en" ? <p className="ref-note">{t("reference.deviceNote")}</p> : null}
                    <ul className="ref-entries">
                      {list.map((item) => {
                        const key = keyOf(item);
                        return (
                          <Entry
                            key={key}
                            item={item}
                            language={language}
                            open={openEntry === key}
                            onToggle={() => setOpenEntry(openEntry === key ? null : key)}
                          />
                        );
                      })}
                    </ul>
                  </section>
                );
              })}
            </div>
          )}
        </>
      )}
    </div>
  );
}
