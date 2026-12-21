import type { ReactNode } from "react";
import { IconArrowLeft, IconArrowRight, IconEye, IconEyeOff, IconRefresh, IconSchool, IconX } from "@tabler/icons-react";
import { useT } from "../../i18n";

interface Props {
  title: string;
  status: string;
  lessons: { id: number; name: string }[];
  current: number;
  completed: number[];
  passed: boolean;
  locked: boolean;
  pointers: boolean;
  toggle?(): void;
  close(): void;
  go(step: number): void;
  retry(): void;
  tools?: ReactNode;
  children: ReactNode;
}

export function TaskGuide({ title, status, lessons, current, completed, passed, locked, pointers, toggle, close, go, retry, tools, children }: Props) {
  const t = useT();
  const index = lessons.findIndex(item => item.id === current);
  const next = passed && index === lessons.length - 1
    ? lessons.find(item => !completed.includes(item.id)) : lessons[index + 1];
  const visibility = t(pointers ? "guide.hideHints" : "guide.showHints");
  return <aside className="guide" aria-label={title}>
    <header>
      <div className="guide-head">
        <IconSchool size={18}/><strong>{title}</strong>
        {toggle && <button className="ws-icon-btn" title={visibility} aria-label={visibility} onClick={toggle}>
          {pointers ? <IconEye size={16}/> : <IconEyeOff size={16}/>}
        </button>}
        <button className="ws-icon-btn" title={t("guide.close")} aria-label={t("guide.close")} onClick={close}><IconX size={16}/></button>
      </div>
      <div className="guide-line"><span className="chip accent">{status}</span>
        <span>{t("guide.progress", { n: completed.length, total: lessons.length })}</span>
      </div>
      <progress aria-label={title} max={lessons.length} value={completed.length}/>
      <select className="input" aria-label={t("ac.course")} value={current} disabled={locked} onChange={e => go(Number(e.target.value))}>
        {lessons.map(({id, name}, i) => <option key={id} value={id}>
          {completed.includes(id) ? "✓ " : ""}{String(i + 1).padStart(2, "0")} · {name}
        </option>)}
      </select>
      {tools}
    </header>
    <div className="guide-body scroll">{children}</div>
    <footer>
      <button className="btn sm" disabled={locked || !index} onClick={() => go(lessons[index - 1].id)}
        title={t("guide.previous")} aria-label={t("guide.previous")}><IconArrowLeft size={15}/></button>
      <button className="btn ghost sm" title={t("guide.retryHint")} disabled={locked} onClick={retry}>
        <IconRefresh size={15}/>{t("guide.retry")}
      </button>
      {next && <button className={passed ? "btn primary sm" : "btn sm"} disabled={locked} onClick={() => go(next.id)}>
        {t(passed ? "ac.next" : "guide.skip")}<IconArrowRight size={15}/>
      </button>}
    </footer>
  </aside>;
}
