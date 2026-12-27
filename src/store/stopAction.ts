// STOP for the parts below the features (a dialog covers the top bar's button): the stop
// feature says here how to stop everything. OWNER: ui-workspace.

let action: (() => void) | null = null;

export function setStopAction(run: () => void) {
  action = run;
}

/** Stop every device and program, as the top bar's STOP does. */
export function stopNow() {
  action?.();
}
