// Capture before editors, menus and dialogs can consume Escape. Leave the event
// intact so the topmost overlay can still dismiss itself after requesting STOP.
export function installStopShortcut(target: Window, stop: () => void) {
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Escape" && !event.repeat) stop();
  };
  target.addEventListener("keydown", onKey, { capture: true });
  return () => target.removeEventListener("keydown", onKey, { capture: true });
}
