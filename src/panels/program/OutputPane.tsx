// What a program printed and what the runtime said about it. Virtualised, follows the end
// unless the user scrolled up to read.
// OWNER: ui-program.
import { IconArrowDown } from "@tabler/icons-react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ProgramId } from "../../api/types";
import { formatTime } from "../../components/format";
import { useT } from "../../i18n";
import { outputBuffer, useRing } from "../../store/buffers";

interface Props {
  program: ProgramId;
  /** Go to a line of the program (1-based). */
  onJump: (line: number) => void;
}

/** Closer than this to the end counts as "at the end". */
const STICK_PX = 28;

export function OutputPane({ program, onJump }: Props) {
  const t = useT();
  const ring = outputBuffer(program);
  const version = useRing(ring);
  const lines = ring.all();
  const count = lines.length;
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const [behind, setBehind] = useState(false);

  const virtualizer = useVirtualizer({
    count,
    getScrollElement: () => scroller.current,
    estimateSize: () => 20,
    overscan: 12,
  });

  // A different program: start at its end again.
  useEffect(() => {
    stick.current = true;
    setBehind(false);
  }, [program]);

  useLayoutEffect(() => {
    if (count === 0) {
      stick.current = true;
      setBehind(false);
      return;
    }
    if (stick.current) virtualizer.scrollToIndex(count - 1, { align: "end" });
    else setBehind(true);
    // `version` changes whenever lines arrive, also when the count stays at the ring's cap.
  }, [version, count, program]);

  const toEnd = () => {
    stick.current = true;
    setBehind(false);
    if (count > 0) virtualizer.scrollToIndex(count - 1, { align: "end" });
  };

  if (count === 0) {
    return <div className="pg-pane-empty">{t("program.output.empty")}</div>;
  }

  return (
    <div className="pg-output">
      <div
        className="pg-output-scroll"
        ref={scroller}
        role="log"
        aria-label={t("program.output.title")}
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          const atEnd = el.scrollHeight - el.scrollTop - el.clientHeight < STICK_PX;
          stick.current = atEnd;
          if (atEnd && behind) setBehind(false);
        }}
      >
        <div className="pg-output-size" style={{ height: virtualizer.getTotalSize() }}>
          {virtualizer.getVirtualItems().map((item) => {
            const line = lines[item.index];
            if (!line) return null;
            return (
              <div
                key={item.key}
                data-index={item.index}
                ref={virtualizer.measureElement}
                className={`pg-output-row ${line.level}`}
                style={{ transform: `translateY(${item.start}px)` }}
              >
                <span className="pg-output-time">{formatTime(line.ts, false)}</span>
                {line.line != null ? (
                  <button
                    type="button"
                    className="pg-output-line"
                    title={t("program.goToLine", { n: line.line })}
                    onClick={() => onJump(line.line!)}
                  >
                    {t("program.lineTag", { n: line.line })}
                  </button>
                ) : (
                  <span className="pg-output-line none" aria-hidden />
                )}
                <span className="pg-output-text selectable">{line.text}</span>
              </div>
            );
          })}
        </div>
      </div>
      {behind ? (
        <button type="button" className="pg-output-new" onClick={toEnd}>
          <IconArrowDown size={13} aria-hidden />
          {t("program.output.new")}
        </button>
      ) : null}
    </div>
  );
}
