// What the tracking holds now (parts on belts, places on lists), in one robot's coordinates,
// asked of the core ten times a second while it is wanted. It only reads. OWNER: ui-cellmap.
import { useEffect, useState } from "react";
import { api } from "../../api";
import type { TrackedList } from "../../api/types";

/** How often the tracking is asked, ms. */
const EVERY_MS = 100;

export interface TrackedFeed {
  lists: TrackedList[];
  /** When the answer came, ms on the page's performance clock. */
  at: number;
}

export function useTracked(robot: string, on: boolean): TrackedFeed | null {
  const [feed, setFeed] = useState<TrackedFeed | null>(null);
  useEffect(() => {
    if (!on) {
      setFeed(null);
      return;
    }
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = () => {
      api.trackedObjects(robot).then(
        (lists) => {
          if (!alive) return;
          setFeed({ lists, at: performance.now() });
          timer = setTimeout(ask, EVERY_MS);
        },
        () => {
          // An app without the call (or a passing error): ask again a little later.
          if (alive) timer = setTimeout(ask, EVERY_MS * 10);
        },
      );
    };
    ask();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [robot, on]);
  return feed;
}
