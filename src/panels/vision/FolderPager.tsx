// A folder of pictures as the camera: which picture it shows, and the one before or after.
// OWNER: ui-vision.
import { IconChevronLeft, IconChevronRight } from "@tabler/icons-react";
import type { FolderPlace } from "../../api/types";
import { useT } from "../../i18n";

interface Props {
  place: FolderPlace | null;
  /** Show the picture `by` places on (back when negative). */
  step: (by: number) => void;
}

export function FolderPager({ place, step }: Props) {
  const t = useT();
  const none = !place || place.count === 0;
  return (
    <span className="vis-pager">
      <button
        type="button"
        className="btn icon sm ghost"
        title={t("vision.folder.previous")}
        aria-label={t("vision.folder.previous")}
        disabled={none}
        onClick={() => step(-1)}
      >
        <IconChevronLeft size={16} aria-hidden />
      </button>
      <span className="small mono" aria-live="polite">
        {none ? t("vision.folder.empty") : t("vision.folder.place", { at: place.at + 1, count: place.count, name: place.name })}
      </span>
      <button
        type="button"
        className="btn icon sm ghost"
        title={t("vision.folder.next")}
        aria-label={t("vision.folder.next")}
        disabled={none}
        onClick={() => step(1)}
      >
        <IconChevronRight size={16} aria-hidden />
      </button>
    </span>
  );
}
