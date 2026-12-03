// Lets other panels add a line to the program open in the Program panel (for example a taught
// point from the control panel). The Program panel registers its editor while it shows one.
// OWNER: lead (contract).

type Target = (line: string) => boolean;

let target: Target | null = null;

export const programInsert = {
  /** Called by the Program panel; returns the function that unregisters it. */
  register(next: Target): () => void {
    target = next;
    return () => {
      if (target === next) target = null;
    };
  },
  /** Add a line below the cursor of the open program. False when no program can take it. */
  insertLine(line: string): boolean {
    return target ? target(line) : false;
  },
};
