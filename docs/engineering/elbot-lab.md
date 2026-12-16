# First change on a simulated Elbot

[Setup](setup.md) · [Module map](modules.md) · [Illustrated exercise](../vision-home-recovery/README.md)

Use a disposable clone with dependencies prepared. Keep the desktop closed.
No serial ports, phone, real camera, permissions or signing material are needed.

## Establish the baseline

```sh
git status -sb
git rev-parse HEAD
git switch -c codex/elbot-handover-drill
npm run handover
```

Stop if the starting tree has changes or the baseline fails. Keep the first
failure and follow [setup](setup.md#common-failures). Find one result from
each layer in the output.

| Evidence | What to look for |
| --- | --- |
| Vitest | [Print settings](../../src/panels/control/homePrint.test.ts), [review choices](../../src/panels/control/homeReview.test.ts), [replay selection](../../src/api/mock/vision/home/replay.test.ts), [plugin boundaries](../../plugins/devhost/boundaries.test.ts) and [Weld preview](../../plugins/weld/src/preview.test.ts) |
| Rust `elbot` | Engine and simulated device over loopback, including STOP and faults |
| Rust `plugin_weld` | Simulated Elbot preview and safeguards for the optional source |
| Rust `vision_home_recovery` | Synthetic observations, independent geometry, print files and rejection cases |

## Change one small piece

Each board row repeats the grid calculation for width and height in
[HomeBoards.tsx](../../src/panels/control/HomeBoards.tsx). Make one pure
`gridSideMm(squareMm: number)` helper responsible for this dimension.
The output should look identical. Work only on the disposable branch.

1. Add `gridSideMm` to the existing import from `./homePrint` in
   [homePrint.test.ts](../../src/panels/control/homePrint.test.ts). Add this
   case inside the existing suite.

   ```ts
   it("shows the grid side for both mounts and A4", () => {
     expect(gridSideMm(60)).toBe(480);
     expect(gridSideMm(31)).toBe(248);
     expect(gridSideMm(23)).toBe(184);
   });
   ```

2. Run `npm test -- src/panels/control/homePrint.test.ts`. Check that it fails
   because the helper is missing. An install error does not count.
3. Export the helper in [homePrint.ts](../../src/panels/control/homePrint.ts).
   Multiply the square side by `spec.grid` from the existing import. Keep the
   shared grid definition and all print and motion behaviour unchanged.
4. Import the helper in HomeBoards and use it for both dimensions. Run the
   same test again, then `npm run handover` and `git diff --check`.

## Inspect the result

Run `npm run dev -- --port 1420 --strictPort` in a separate terminal. Open
[the browser mock](http://localhost:1420). Choose **Elbot → Start**, then
**Control → Vision Home Recovery**. The browser replays fixtures. The Rust
tests above exercise the actual estimator and print generation.

1. Leave **Example · Lost references** selected. Expect 49 corners on each
   board and 4/4 possible solutions. Confirmation must be disabled.
2. Check **Assume each reading is within ±15°**. Expect 1/4. Confirm the
   simulation. This changes review state only.
3. Open **Download ChArUco boards**. Verify 480 × 480 mm and 248 × 248 mm.
   Choose A4 for **both** papers. Expect 23 mm squares and 184 × 184 mm twice.
   Close the picker. Check that changing dimensions cleared the previous review.
4. Try **Straight wrist** and **Hidden board**. Neither permits confirmation.
   Return to the example. Use Close to leave normally. Esc also invokes STOP.
5. Repeat the size check in Vietnamese, dark mode and a narrow viewport.
   A mixed or custom size can lack a browser replay. Use the default or A4
   pair to continue. Stop Vite with Ctrl+C.

## Hand the change to a reviewer

Run the [full local checks](setup.md#full-local-checks) before proposing a
merge. Inspect `git diff --stat` and `git diff`. Expect only the helper,
its test and the component. Fill the [PR template](../../.github/pull_request_template.md)
locally with the revision, failing assertion, passing rerun, before/after
dimensions, browser settings and untested platforms. Identify the UI reviewer
and the shared source of grid geometry. Record hardware as untested.

A reviewer should be able to reproduce both outcomes without asking for
your machine state. Keep the exercise out of main. Return to the original checkout after review. No push is needed.
