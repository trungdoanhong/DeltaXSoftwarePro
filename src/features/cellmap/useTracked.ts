// What the tracking holds now (parts on belts, places on lists), in one robot's coordinates,
// and what the practice world's simulated robots truly hold, asked of the core ten times a
// second while it is wanted. It only reads. OWNER: ui-cellmap.
import { useEffect, useState } from "react";
import { api } from "../../api";
import type { PracticeWorld, TrackedList } from "../../api/types";

/** How often the tracking is asked, ms. */
const EVERY_MS = 100;

export interface TrackedFeed {
  lists: TrackedList[];
  /** When the answer came, ms on the page's performance clock. */
  at: number;
  /** What the simulated robots truly did to the practice parts; null when not known. */
  world: PracticeWorld | null;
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
      Promise.all([api.trackedObjects(robot), api.practiceWorld().catch(() => null)]).then(
        ([lists, world]) => {
          if (!alive) return;
          setFeed({ lists, at: performance.now(), world });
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
