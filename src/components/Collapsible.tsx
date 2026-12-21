// A section that opens on demand ("depth on demand"). The open state is remembered per
// `id` for the session, so a panel that is re-mounted comes back as it was left.
// OWNER: ui-core.
import { IconChevronRight } from "@tabler/icons-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import "./components.css";

const remembered = new Map<string, boolean>();

interface Props {
  /** Stable key used to remember whether the section is open. */
  id: string;
  title: string;
  /** Short text at the right of the header (e.g. the current values). */
  hint?: string;
  defaultOpen?: boolean;
  reveal?: boolean;
  task?: string;
  children: ReactNode;
}

export function Collapsible({ id, title, hint, defaultOpen = false, reveal, task, children }: Props) {
  const [open, setOpen] = useState(() => remembered.get(id) ?? defaultOpen);
  const bodyId = useId();
  const head = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!reveal) return;
    remembered.set(id, true);
    setOpen(true);
    head.current?.focus({ preventScroll: true });
    head.current?.scrollIntoView({ block: "start" });
  }, [id, reveal]);
  const toggle = () => {
    remembered.set(id, !open);
    setOpen(!open);
  };
  return (
    <section className="ui-collapsible">
      <button data-task={task} ref={head} type="button" className="ui-collapsible-head" aria-expanded={open} aria-controls={bodyId} onClick={toggle}>
        <IconChevronRight className="ui-chevron" size={14} aria-hidden />
        <span>{title}</span>
        {hint && !open ? <span className="ui-collapsible-hint">{hint}</span> : null}
      </button>
      {open ? (
        <div className="ui-collapsible-body" id={bodyId}>
          {children}
        </div>
      ) : null}
    </section>
  );
}
