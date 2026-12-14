# Maintenance plan for Delta X Software Pro

All five sections were implemented locally on 2026-12-14. The plan below
records the baseline at `6dc246a` (Weld 0.4.3) and the acceptance checks.
See the [handoff](../handoff.md#maintenance) for commits, results and limitations.
The [product roadmap](../roadmap.md) and hardware gates still apply.

## 1. Capture current behaviour

Make the first commit tests only. Extend the existing [Weld tests](../../plugins/weld/src/model.test.ts),
[core integration test](../../crates/deltax-core/tests/plugin_weld.rs) and
[3D tests](../../src/features/robot3d/weld.test.ts). Add coverage for the
transitions currently checked by hand. Use distinct simulated robot IDs.

| Scenario | Required result |
| --- | --- |
| Simulated Elbot alone, 200 mm example | One robot, unchanged [GScript](../../fixtures/plugins/weld-elbot.gscript), joint samples along the seam, zero outputs, project tool unchanged. No source ID or source polling. |
| Optional source test | Missing, disconnected, faulted or unknown source blocks a run. Loss during replay stops it. A second ready source cannot take over silently. Turning the test off restores independent preview. |
| Esc, robot switch or project change during a pending preview | A late response cannot restart playback or put the wrong robot on screen. A physical or disconnected arm cannot be selected for simulation. |
| Reopen an older design, edit, undo, save and reload | Preserve seam order, dimensions, frames and options. Invalid saved data stays intact. |
| Woven arc and stitches | Keep the [job fixture](../../fixtures/plugins/weld-job.gscript), pass order, tool poses and gaps. Seek backward and verify both 3D views at the same timestamp. |

Use the isolated core report for the same program, robot ID and tool length.
The example previously took 8.15 simulated seconds with 489 samples. Compare
geometry and outputs first. Sample count and wall time can vary. If a new test
exposes a bug, keep the reproducer and fix it separately before moving the code.

## 2. Separate Weld responsibilities

Work from [main.ts](../../plugins/weld/src/main.ts), which currently combines
device reads, editing, persistence, DOM events and playback in 1,077 lines.
Keep the existing geometry, planning, inspection and GScript modules.

1. Extract robot and source selection, refresh and subscription cleanup. Test
   the source transitions in step 1 with delayed device reads.
2. Extract preview requests, cancellation and replay. Match each result to
   its job revision, selected robot and source mode. Keep Esc routed to the host.
3. Separate job edits, undo and saved data from rendering. Keep startup and
   event wiring in the entry point. Check old projects using scratch copies.

Each extraction should be independently reversible. Pass when selection,
editing and playback can each be tested without mounting the full WebGL editor,
and both fixtures and plugin permissions are unchanged.

## 3. Give the app and Weld a shared 3D interface

Weld imports app internals 11 times across `viewport.ts`, `handles.ts`,
`inspect.ts` and `teach.ts`. These are build dependencies. Runtime access still
goes through the SDK.

- Move only the shared frame math, arm pose, replay sampling and welding
  geometry behind a small shared interface. Keep React, application state,
  device access and STOP handling in the host. Keep editing tools in Weld.
- Use one torch definition for the temporary 150 mm tool, rendering and
  clearance approximation. Test agreement when the length changes in a fixture.
- Keep host validation independent of plugin assertions. Exercise the same
  source-state cases against both. Preserve the existing SDK 3 message format,
  older Workspace replay and the editor fallback without WebGL.
- Add an import check to the existing frontend tests. Start with the current
  exceptions, remove each as its code moves and finish with zero direct imports
  from app internals in shipped plugins. Exclude tests and the developer host.
  Check transitive imports so a re-export cannot hide a dependency on the host.

Pass when the app and packaged Weld render matching poses from the same
report, the plugin works offline, and the shared code depends on neither host
nor plugin internals. Preserve the existing Elbot mesh licence restriction.

## 4. Align plugin controls incrementally

Extend the [existing SDK controls](../../plugins/starter/sdk/ui.ts) using the
workbench tokens. Start with numeric inputs, labels, units, tabs, status and
bottom actions. Compare Weld with Print and Paint. Adopt each shared control
in Weld and one other plugin before rolling it out more widely. Keep the
starter kit usable outside this repository.

Pass when English and Vietnamese, light and dark, touch and keyboard work at
normal width and a 365 px panel. Confirm signed decimals, validation, focus,
visible actions and Esc. Build affected packages and verify the starter kit
against the host. Preserve Paint phone ownership and disarming on focus loss.

## 5. Reduce coupling in larger modules

Review change history, regressions and ownership after the Weld pilot. Use
file length as a prompt to inspect responsibilities. Select one boundary per
commit and keep public commands and serialized data stable.

| Candidate | First separation to evaluate | Evidence before moving on |
| --- | --- | --- |
| `deltax-vision/src/service.rs` | Practice scenes and cameras from detector and calibration work | Existing scene, camera and calibration tests agree on the same inputs. |
| `WorkspacePanel.tsx` and `Robot3DView.tsx` | Replay display and scene lifetime from panel interaction | Reopen, switch robots and stop replay without stale state or duplicate listeners. |
| `deltax-core/src/lib.rs` and protocol robot handling | Isolate a frequently changed responsibility only after identifying a concrete defect or maintenance cost | Device transcripts, command permissions, STOP and simulator recovery still pass. |

## Verification and rollback

Run focused tests at every commit. At each section boundary run the applicable
[repository checks](../../AGENTS.md), including offline Rust tests for affected
crates, frontend type checking, tests, build and packaging. Run the full
workspace checks before closing the maintenance work. Use the existing CI
workflow for repeatable checks. Keep English and Vietnamese keys in sync.

Record the commit, test results and remaining gaps in the handoff. If a
comparison fails, isolate or revert the last extraction and rerun its baseline.
Do not regenerate expected fixtures to make a refactor pass. Keep changes local.
Use isolated profiles with automatic port probing off. Physical hardware trials
remain with the owner and must be recorded separately from simulator results.
