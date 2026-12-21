// A hint may reveal an existing control. It never presses it or steals focus.
import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import "./taskCue.css";

export function TaskCue({ target, label, reveal, fallback }: {
  target?: string; label: string; reveal: number; fallback?: { target: string; label: string };
}) {
  const hint = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const tip = hint.current;
    const root = document.querySelector(".wb");
    if (!tip || !target || !root) return;
    const find = (name: string) => Array.from(root.querySelectorAll<HTMLElement>('[data-task="' + CSS.escape(name) + '"]'))
      .find(el => el.getClientRects().length && !el.closest('[aria-hidden="true"]'));
    let current: HTMLElement | undefined;
    let frame = 0;
    let deferred = false;
    const update = () => {
      frame = 0;
      // A jog can change the goal while the pointer is still held.
      // Wait for release before moving the scroll position under it.
      if (root.querySelector('[data-task][data-active="true"]')) {
        deferred = true;
        tip.hidden = true;
        return;
      }
      const next = document.querySelector('[role="dialog"],dialog[open],[aria-modal="true"]') ? undefined :
        find(target) ?? (fallback && find(fallback.target));
      if (current !== next || deferred) {
        deferred = false;
        current?.removeAttribute("data-cued");
        if (current) size.unobserve(current);
        current = next;
        if (current) {
          current.setAttribute("data-cued", "");
          size.observe(current);
          if (!current.closest(".wb-top")) current.scrollIntoView({ block: "nearest", inline: "nearest" });
        }
      }
      tip.hidden = true;
      if (!current || !label || current.closest(".guide")) return;
      const r = current.getBoundingClientRect();
      const cx = (r.left + r.right) / 2;
      const cy = (r.top + r.bottom) / 2;
      if (!current.contains(document.elementFromPoint(cx, cy))) return;
      const text = current.dataset.task === target ? label : fallback?.label ?? "";
      if (tip.textContent !== text) tip.textContent = text;
      tip.hidden = false;
      const w = tip.offsetWidth, h = tip.offsetHeight;
      const above = r.top > h + 72;
      const x = Math.max(8, Math.min(cx - w / 2, window.innerWidth - w - 8));
      const y = above ? r.top - h - 10 : r.bottom + 10;
      const stop = root.querySelector(".wb-top .danger, .wb-stop")?.getBoundingClientRect();
      if (y + h > window.innerHeight || (stop && x + w > stop.left && x < stop.right && y < stop.bottom && y + h > stop.top)) {
        tip.hidden = true;
        return;
      }
      tip.style.left = x + "px";
      tip.style.top = y + "px";
      tip.style.setProperty("--tip-x", (cx - x) + "px");
      tip.dataset.side = above ? "above" : "below";
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(update); };
    const size = new ResizeObserver(schedule);
    size.observe(root);
    const changes = new MutationObserver(schedule);
    changes.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-task", "data-active", "aria-expanded", "aria-hidden", "open"] });
    window.addEventListener("scroll", schedule, true);
    window.addEventListener("resize", schedule);
    schedule();
    return () => {
      if (frame) cancelAnimationFrame(frame);
      changes.disconnect();
      size.disconnect();
      window.removeEventListener("scroll", schedule, true);
      window.removeEventListener("resize", schedule);
      current?.removeAttribute("data-cued");
      tip.hidden = true;
    };
  }, [target, label, reveal, fallback?.target, fallback?.label]);
  return createPortal(<span ref={hint} className="ui-task-cue" hidden aria-hidden/>, document.body);
}
