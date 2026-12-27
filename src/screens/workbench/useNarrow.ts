import { useEffect, useState } from "react";

/** Below this window width the rail shows icons only, whatever was chosen by hand. */
export const NARROW_QUERY = "(max-width: 960px)";

/** A phone: the device rail waits behind a button of the top bar. Same width as in workbench.css. */
const PHONE_QUERY = "(max-width: 620px)";

export const useNarrow = () => useQuery(NARROW_QUERY);
export const usePhone = () => useQuery(PHONE_QUERY);

function useQuery(media: string): boolean {
  const [narrow, setNarrow] = useState(() => typeof window !== "undefined" && window.matchMedia(media).matches);
  useEffect(() => {
    const query = window.matchMedia(media);
    const onChange = () => setNarrow(query.matches);
    onChange();
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, [media]);
  return narrow;
}
