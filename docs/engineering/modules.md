# Module map and review responsibilities

[Start here](../../CONTRIBUTING.md) · [Detailed architecture](../../ARCHITECTURE.md) · [Decisions](decisions.md)

Pick the row closest to the behaviour, then follow its dependencies. Roles
describe expertise. One engineer may cover several rows. The maintainer routes
reviews through [CODEOWNERS](../../.github/CODEOWNERS) and requests a second
area's review when the contract crosses a boundary. Only the owner operates
physical equipment.

## Where to change behaviour

| Work | Start here | Reviewer and evidence |
| --- | --- | --- |
| Public types, engine state, orchestration | [contract](../../crates/deltax-contract/src/), [core](../../crates/deltax-core/src/lib.rs) | Platform · engine [integration tests](../../crates/deltax-core/tests/) |
| Desktop IPC and window integration | [shell](../../src-tauri/src/), [commands](../../src-tauri/src/commands.rs), [command tests](../../src-tauri/src/commands/tests.rs) | Platform + Frontend · command coverage and desktop build |
| Browser access, roles, AI tools | [table of rights](../../crates/deltax-core/src/policy.rs), [remote dispatch](../../crates/deltax-remote/src/dispatch.rs), [MCP](../../crates/deltax-mcp/src/), [access UI](../../src/features/access/) | Platform · role denials, local-only calls, disconnect |
| Projects, saved data and migrations | [project](../../crates/deltax-project/src/), [project UI](../../src/features/project/) | Platform · round trip a temporary copy and an old fixture |
| Device identity, transport, wire format | [profiles](../../profiles/), [link](../../crates/deltax-link/src/), [protocol](../../crates/deltax-protocol/src/) | Robotics · compare [device evidence](../reference/devices/README.md) and protocol tests |
| Command ordering, faults and STOP | [device](../../crates/deltax-device/src/), [STOP UI](../../src/features/stop/) | Robotics + Platform · dropped replies and recovery |
| Language, runtime and operator programs | [GScript](../../crates/deltax-gscript/src/), [editor](../../src/panels/program/), [fixtures](../../fixtures/gscript/) | Robotics + Frontend · diagnostics and conformance tests |
| Independent device behaviour | [simulator](../../crates/deltax-sim/src/), [assumptions](../../crates/deltax-sim/ASSUMPTIONS.md) | Robotics · loopback and fault injection |
| Imaging, calibration and detection | [vision](../../crates/deltax-vision/src/), [panel](../../src/panels/vision/), [detector samples](../../examples/detectors/) | Vision/QA · known images, measurement errors and rejected inputs |
| App startup, state and UI | [screens](../../src/screens/), [store](../../src/store/), [workspace](../../src/workspace/), [panels](../../src/panels/), [features](../../src/features/) | Frontend · mock, narrow width, both themes and languages |
| UI contract and presentation | [API](../../src/api/), [mock](../../src/api/mock/), [components](../../src/components/), [styles](../../src/styles/), [text](../../src/i18n/), [glossary](../../src/i18n/glossary.ts) | Frontend · typecheck, [contract test](../../src/api/contract.test.ts), mock parity, dictionary, glossary and shared-control tests |
| Extensions and 3D | [plugins](../../plugins/README.md), [SDK](../../plugins/sdk/), [host](../../src/features/plugins/), [shared renderer](../../shared/robot3d/) | Frontend + Platform · plugin build, import boundaries and core permission checks |
| Phone teaching | [page](../../web/phone/), [client](../../src/features/phone/), [engine](../../crates/deltax-core/src/phone.rs), [Paint](../../plugins/paint/src/) | Frontend + Robotics · pose loss, access, frame and playback tests |
| Elbot pendant | [firmware](../../tools/elbot-pendant/), [door](../../crates/deltax-remote/src/server/pendant.rs) | Robotics + Platform · `tools/elbot-pendant/tests/check.sh` and the `deltax-remote` tests |
| Build, distribution and docs | [scripts](../../scripts/), [workflows](../../.github/workflows/), [release](../release.md), [handoff](../handoff.md) | Platform + Vision/QA · clean build, version check and documented test gaps |

## Trace a change

### A vision review or print setting

Follow [VisionHome](../../src/panels/control/VisionHome.tsx) through
[commands.ts](../../src/api/commands.ts) and the desktop commands into
[vision_home](../../crates/deltax-core/src/vision_home/mod.rs). Keep scene
generation in [simulation](../../crates/deltax-core/src/vision_home/simulation/)
and estimation in [fit.rs](../../crates/deltax-core/src/vision_home/fit.rs).
The [board spec](../../shared/vision/charuco.json) feeds both UI and native code.
For geometry changes run the [independent tests](../../crates/deltax-core/tests/vision_home_recovery/)
and regenerate [mock replays](../../src/api/mock/vision/home/) as described
in the [handoff](../handoff.md#local-vision-home-recovery-work-after-beta6).
Check that the table of rights still keeps both commands at the computer.

### A simulated Elbot move

Start at the [loopback test](../../crates/deltax-core/tests/elbot.rs).
Trace the [runtime](../../crates/deltax-gscript/src/runtime/) for programmed moves,
[session](../../crates/deltax-device/src/session.rs), [broker](../../crates/deltax-device/src/broker.rs)
and [arm protocol](../../crates/deltax-protocol/src/arm.rs). The other end of the
link is the [Elbot simulator](../../crates/deltax-sim/src/robot_elbot.rs).
Check [cell](../../crates/deltax-device/src/cell.rs) for the effect on other devices.

### A Weld preview

[Editor](../../plugins/weld/src/editor.ts) owns the design.
[Device selection](../../plugins/weld/src/devices.ts) and [preview](../../plugins/weld/src/preview.ts)
prepare the request. Check [rights](../../crates/deltax-core/src/plugin_rights.rs)
and [dry run](../../crates/deltax-core/src/dry_run.rs) in the host.
Review the [program fixture](../../fixtures/plugins/weld-elbot.gscript) alongside
[Weld integration tests](../../crates/deltax-core/tests/plugin_weld.rs) and
[import checks](../../plugins/devhost/boundaries.test.ts). Edit SDK sources
before rebuilding plugin packages. Do not patch generated host bundles.
