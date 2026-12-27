# Engineering decisions

[Module map](modules.md) · [Architecture](../../ARCHITECTURE.md) · [Review process](../../CONTRIBUTING.md)

These records describe decisions already implemented. When a change breaks
an assumption, add the reason, migration and new evidence in the same review.
Mark the old entry as superseded and link its successor.

### 01 · One engine behind all clients

Desktop, remote and AI clients share device state. Separate engines could
each believe they own a connection. The Rust Engine coordinates work and the
shell adapts commands. The UI uses a typed API with a separate browser mock.
The cost is keeping multiple adapters in sync. For every new command, review
the [frontend contract](../../ARCHITECTURE.md#frontend-contract), shell tests,
mock behaviour and its row in the [table of rights](../../crates/deltax-core/src/policy.rs).
Revisit before adding a transport or a second process that owns devices.

### 02 · An ambiguous reply stops progress

A timeout cannot distinguish a lost command from a completed move with a
lost acknowledgement. The broker serializes requests, avoids replaying
motion and quarantines the connection. A cell fault needs operator recovery.
This can interrupt a run even if the move succeeded. Keep STOP available,
including Esc. Exercise lost replies and disconnects in [device tests](../../crates/deltax-device/src/tests/).
Require new protocol evidence before changing retry or recovery semantics.

### 03 · Separate protocol and simulator implementations

A shared decoder could reproduce the same error on both ends. Simulators
work from device descriptions. They carry [explicit assumptions](../../crates/deltax-sim/ASSUMPTIONS.md)
that require independent review. Run loopback tests and track gaps in the
[hardware checklist](../hardware-checklist.md). Reconcile discrepancies
against owner recordings before revising a profile. A passing mock proves
UI behaviour only.

### 04 · Make generated work inspectable

Helpers generate visible GScript where a program is needed. Plugins consume
an SDK, the host checks rights and the shared renderer displays offline
poses. Changes to SDK behaviour can affect multiple tools. Review generated
[fixtures](../../fixtures/plugins/) and exercise denied operations before
expanding a permission. Weld preview is confined to simulation. A physical
process would require a separate decision and hardware validation.

### 05 · Separate observation from the answer

Using ground truth during fitting would hide calibration errors. Vision
Home Recovery estimates from observations and a supplied rig. An independent
fixture varies optics and mounts. Shared [print geometry](../../shared/vision/charuco.json)
keeps both clients consistent. One image cannot disambiguate all joint turns.
Keep the bound explicit and confirmation local to the review. Run the
[Elbot lab](elbot-lab.md) when changing the estimator, grid or viewer.
Physical reference recovery is outside this experiment.

### 06 · Separate publishing from building

A version tag builds a draft. Installed copies check the signed update feed
on GitHub's latest release. The beta suffix alone cannot select that channel.
This requires a deliberate publication choice and an asset review across
platforms. Verify version parity locally and follow the [release runbook](../release.md)
before changing channels, signing configuration or the distribution host.

### 07 · One gate decides whether anything may move

The emergency-stop signal used to be checked by the commands that remembered
to ask, so a program was refused while Home by hand was not. The check now
sits where every device line, program start and fault reset passes, in
`deltax-device`. A new door needs no check of its own. What cannot be read
counts as pressed: a lost module or a damaged `line.json` locks the cell
until someone repairs it. The cost is a cell that waits for its I/O module
each time a project opens. It remains a software watch and does not replace
the hardware circuit.

### 08 · Damaged or unsaved files are said, not only logged

Each part of the app had its own way to write a file, and some opened empty
after damage without a word. One module reads and writes them all. The file
as it was is kept, the app shows a line until someone has seen it, and a
save that fails is tried again. A setup that decides what moves is never
guessed: it stays "not known" until it is saved again.

### 09 · A program that ends early stops what it started

Only the device commanded last used to be stopped, so a Vision error after a
robot move left the belt running. The pool now keeps what each program
commanded and stops what still runs, whatever ended it, a crash of the
interpreter included. A program that reaches its last line leaves its belt
running, since start-up programs do that on purpose. An idle robot is not
stopped, which would ask for a needless Home, and outputs do not change.

### 10 · The check belongs to the program

`#Checked` was a variable of the project, so ticking the tray program opened
the guard of every other one, and any program could write it. A person now
ticks one program for one robot, and the tick goes when its text, a point it
goes to or the robot's setup changes. A variable that two programs write is
still shared on purpose, because programs coordinate that way; what the app
and its plugins write takes a name of its own in front. The cost is one more
tick after each edit of such a program.

### 11 · One table says who may do what

The window, the browser door, the AI tools and the plugin pages each kept a
list of what they let through, and the rights of an Elbot pendant were six
files made by hand. One [table](../../crates/deltax-core/src/policy.rs) now
has a row for every command and every door asks it. A command without a row is
refused, and a test names it. Changing methods of the Engine take their caller,
so the check that matters stays in the core. A pendant's rights live with its
pairing, are given in Settings and go when it is unpaired. A plugin that moves
a robot by phone does so in its own name. The cost is one more row for each
new command.

### 12 · One set of controls and one word for each thing

Dialogs, menus, number fields and segmented buttons existed two or three
times and behaved differently, and one notion had several names: a tool was
"đầu công tác", "đầu công cụ" and "dụng cụ". The controls now live in
[components](../../src/components/) and the words in the
[glossary](../../src/i18n/glossary.ts), and tests fail on a second copy or a
word that was given up. The cost: a new control goes through the shared folder
first, and a new notion gets its word there before its texts are written.

### 13 · The rules are checked, not only written

`types.ts` stays written by hand, because its comments are what people read,
but a [test](../../src/api/contract.test.ts) reads the core's Rust source and
compares every type, argument and answer. The order of the folders is a script
with a list of old exceptions that only shrinks: moving everything at once
would have broken more than it fixed. Recordings of the simulator that the
Academy and the browser mock replay are compared on every run. `npm run check`
is the one command, here and in CI, and it names its Clippy version so that a
new Rust release does not stop a release. The cost: a new serde form, folder
or toolchain must be taught to the check before it can be used.

### 14 · A set-up is a shared document, and a camera is not a device

The Vision set-up and the operator setup are edited from several windows,
from plugins and by AI tools. Each job, calibration and setup carries a
revision: a save names the one it started from and is refused when a newer
one exists. The core announces every change and the window keeps one copy, in
[vision.ts](../../src/store/vision.ts). While a program runs, a job accepts
only tuning, because the rest is read by the program as it goes. Cameras stay
out of the device list: they have no connection to keep, no STOP and no motion
to guard, and one camera serves several jobs. What a camera's id means is read
in one place in the core and one in the interface. The cost: a tool that saves
twice must use the answer of its first save.

### 15 · A bundled page on a phone uses the ordinary commands

The `plugin_*` commands stay at the computer, so a paired browser showed every
bundled plugin on a sample cell. Someone stacking boxes from a phone read "Saved"
and had nothing in the project. Bundled pages that only read the project and write
points, programs and variables now do it through the same commands as the
panels, in [remoteProject.ts](../../src/features/plugins/remoteProject.ts), and the
core's policy decides by the person's password as before. No command was opened to
the browser. Pages that need a helper, files or the machine keep the sample. The
cost: a design is kept by the browser that made it, not by the project.
