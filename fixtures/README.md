# Fixtures

Test data that pins down the "hard truths" the app must match (see `docs/product-brief.md` §6).

| Folder | What | Used by |
|---|---|---|
| `gscript/legacy-examples/` | GScript / G-code programs copied unchanged from the legacy Delta X Software (`script-example/`). They are the language conformance set: every file must analyze the same way and, where it needs no vision/tracking, run against the simulators. **Do not edit these files** — add new cases next to them instead. | `deltax-gscript` tests |
| `transcripts/` | Recorded wire sessions (PortLab Monitor captures from real devices), added as the project owner records them. | `deltax-sim`, `deltax-protocol` tests |
