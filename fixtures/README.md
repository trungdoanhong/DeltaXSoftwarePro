# Fixtures

Test data that pins down the "hard truths" the app must match (see `docs/product-brief.md` §6).

| Folder | What | Used by |
|---|---|---|
| `gscript/legacy-examples/` | GScript / G-code programs copied unchanged from the legacy Delta X Software (`script-example/`). They are the language conformance set: every file must analyze the same way and, where it needs no vision/tracking, run against the simulators. **Do not edit these files** — add new cases next to them instead. | `deltax-gscript` tests |
| `transcripts/` | Recorded wire sessions (PortLab Monitor captures from real devices), added as the project owner records them. | `deltax-sim`, `deltax-protocol` tests |
| `paths/` | What the path tools write: a sample `logo.svg` and `plate.dxf`, the programs the app makes from them (`logo.gscript`, `logo-glue-belt.gscript`, `plate.gscript`) and a 4×6 tray (`tray.json`, `tray.gscript`). The `.gscript` and `.json` files are generated: `UPDATE_FIXTURES=1 npx vitest run src/features/paths/drawing.test.ts` writes them again. | `src/features/paths/drawing.test.ts` (the app still writes exactly these), `deltax-core` `tests/paths.rs` (they run on the simulated robot) |
| `templates/` | What the app templates of **New project** make for a simulated Delta X 3, in English: the taught points, the program and the operator screen of *Pick and place*, *Sort with a camera*, *Pick from a belt* and *Fill a tray*. Generated: `UPDATE_FIXTURES=1 npx vitest run src/features/templates/plan.test.ts` writes them again. | `src/features/templates/plan.test.ts` (the app still writes exactly these), `deltax-core` `tests/templates.rs` (each cell is built the way the wizard builds it and run from the operator screen on the simulated robot and the practice camera) |
