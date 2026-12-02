# Delta X 3 v2 (firmware > 2.0.0) — protocol reference

**Status: the maker has not published this reference yet.** The page for Delta X 3 firmware > 2.0.0 says only that the reference "is being prepared". Almost everything below is therefore "not stated".

Do **not** copy the firmware < 2.0.0 commands from `robot-x3.md` into a v2 driver or simulator and treat them as confirmed: the maker's guide says to use "the commands provided with that firmware" until the new reference exists.

Conventions: **"not stated"** = the pages read do not say. Source tags: **[G2]** v2 G-code page, **[C]** control guide, **[T]** Termite guide, **[U]** Useful Commands page.

## 1. Source

Read on **2026-12-02**.

| Tag | URL | Page title | Note |
|---|---|---|---|
| [G2] | https://docs.deltaxrobot.com/reference/gcodes/gc_x3_v2/ | Delta X 3 — G-code reference · Firmware > 2.0.0 | Read completely. Body is a single "Coming soon" section; no commands. |
| [C] | https://docs.deltaxrobot.com/tutorials/control_guides/control_delta_x3/ | Delta X 3 — Control guide | Short stub; labels this firmware "reference being prepared". |
| [T] | https://docs.deltaxrobot.com/tutorials/control_guides/termite/ | Control Delta X 3 and Delta X S with Termite | Linked from [C]. Its examples "follow the existing X3 reference", i.e. firmware < 2.0.0. |
| [U] | https://docs.deltaxrobot.com/reference/gcodes/useful_commands/ | Useful G-code commands | Linked from [T]. Does not separate X3 firmware versions; its X3 example shows firmware 1.08. |

## 2. Identity & specs

| Item | Value | Source |
|---|---|---|
| What "v2" means here | Delta X 3 hardware running firmware **> 2.0.0** (the docs present it as a firmware choice on the Delta X 3 page, not as a new robot model) | [G2][C] |
| How to tell which firmware a robot runs | Send `Infor` and read the model and firmware version before choosing commands | [C][T] |
| Model string, firmware string format for v2 | not stated (the only `Infor` example for X3 shows `Firmware_version: 1.08`, `Model: DELTA_X_3`) | [U] |
| Axes, workspace, payload, speed, acceleration, repeatability | not stated | — |
| End effectors | not stated | — |
| I/O counts (digital, analog, PWM) | not stated | — |
| Communication ports, Ethernet defaults, electrical levels | not stated | — |
| Controller / board version | not stated | — |

## 3. Transport & framing

| Item | Value | Source |
|---|---|---|
| USB serial settings in the shared guide | 115200 baud, 8 data bits, 1 stop bit, no parity, no flow control, host appends CR-LF | [T] — written for X3 and XS in general; not confirmed specifically for firmware > 2.0.0 |
| Line terminator, case sensitivity, separators, line length | not stated | — |
| TCP details | not stated | — |
| Commands allowed before waiting, queueing | not stated | — |

## 4. Handshake & identification

| Command | Reply | Status for firmware > 2.0.0 |
|---|---|---|
| `IsDelta` | `YesDelta` | Listed on [U] for "Delta X 3" without a firmware split; not confirmed for > 2.0.0. |
| `Infor` | four lines (vendor, main board version, firmware version, model) | [C] tells the user to send `Infor` to find out the firmware, so the command is expected to exist on both firmware lines. Exact v2 reply text: not stated. |
| Any other identification query | not stated | — |

## 5. Completion & errors

| Topic | Value |
|---|---|
| Success reply text | not stated |
| When it is sent | not stated |
| Commands that reply with data | not stated |
| Error strings | not stated |

## 6. Command reference

No commands are documented for firmware > 2.0.0.

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| (none published) | not stated | not stated | not stated | not stated | [G2] contains no command sections. |

Guidance from the maker: "For the new X3 firmware, use the commands provided with that firmware until its reference is available" [T].

## 7. Modal state & defaults

| Item | Value |
|---|---|
| Units, absolute/relative default | not stated |
| Default velocity, acceleration, jerk, begin/end velocity | not stated |
| What persists across power cycles | not stated |
| `M500` / `M501` / `M502` | not stated |

## 8. Unsolicited messages

not stated.

## 9. Differences

X3 v2 (firmware > 2.0.0) vs X3 (firmware < 2.0.0):

| Topic | X3 fw < 2.0.0 | X3 fw > 2.0.0 |
|---|---|---|
| Published reference | Full page, 41 command sections (see `robot-x3.md`) | "Coming soon" |
| Commands, parameters, replies, ranges | documented | not stated |
| Which commands changed, were added or removed | — | not stated |

XS v5 vs XS v4, and XS vs X3: see `robot-xs-v4.md`, `robot-xs-v5.md` and `robot-x3.md`. Nothing on the pages compares XS with X3 firmware > 2.0.0.

## 10. Not stated / unclear

1. The entire command set, reply formats, error strings, parameter ranges and defaults for firmware > 2.0.0.
2. Whether the text commands on [U] (`IsDelta`, `Infor`, `Position`, `PositionOffset`, `Angle`, `HTs`, `IMEI`, `DeltaState`, `FEEDBACK:`, `Emergency:…`, `Disconnect`) behave the same on firmware > 2.0.0. [U] labels them "Delta X 3" with no firmware split.
3. Whether the Termite steps (115200 8N1, CR-LF, `G28` then `Position`, `Emergency:Stop` → `Delta:Stop`) hold for firmware > 2.0.0. [T] says its examples follow "the existing X3 reference".
4. The exact `Infor` text that identifies firmware > 2.0.0 (needed so the app can pick the right driver).
5. Firmware exactly **2.0.0**: the labels are "Firmware < 2.0.0" and "Firmware > 2.0.0", so 2.0.0 itself is assigned to neither.
6. Whether "Delta X 3 v2" also implies different hardware (board, I/O count, ports). The docs only speak of firmware.

Recommendation for the app and simulator until the maker publishes the reference: detect the firmware version from `Infor`, and treat firmware ≥ 2.0.0 as "unsupported / unverified" rather than reusing the < 2.0.0 command table silently.
