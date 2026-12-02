# Industrial conveyor (X Conveyor) — pointer and specifications

**There is no separate command set.** The maker's "industrial conveyor" G-code page *is* the "XConveyor XEncoder" page. The full protocol is in [`conveyor-encoder-x.md`](conveyor-encoder-x.md), variant **XC 2.1.1** (sections 6A and 6D there). This file only adds the hardware specifications and the points where the mechanical data and the protocol meet.

---

## 1. Source

Read on 2026-12-02 with a browser (full page text, plus the dimension drawing).

| URL | Page title | Used for |
|---|---|---|
| https://docs.deltaxrobot.com/reference/specifications/accessories/delta_xs_accessories/industrial_conveyor_belts/ | "Industrial Conveyor Belts (D120/200/300/400 L1200) Specification" (breadcrumb label: "X Conveyor") | Hardware specifications |
| https://docs.deltaxrobot.com/reference/gcodes/gc_industrial_conveyor/ | "XConveyor XEncoder — G-code reference" | Protocol (documented in `conveyor-encoder-x.md`) |

Why the two are treated as one device:

| Evidence | Where |
|---|---|
| The G-code page with slug `gc_industrial_conveyor` is titled "XConveyor XEncoder" | G-code page URL and title |
| The specification page is filed under the label "X Conveyor" | Specification page breadcrumb |
| Specification lists "G-Code Control" and "Button Controls"; the G-code page has a button mode (`M316 3`) and input functions (`M332`) | Both pages |

Neither page links to the other or states the pairing in a sentence. The specification page gives no firmware or mainboard version.

---

## 2. Identity & specs

| Item | Value |
|---|---|
| Product | Industrial Conveyor Belts D120 / D200 / D300 / D400, L1200 |
| Robot family | Filed under Delta X S accessories (URL path `delta_xs_accessories`) |
| Belt length | 1200 mm |
| Belt width (D) | 120 / 200 / 300 / 400 mm |
| Maximum speed | 400 mm/s |
| Positioning accuracy | ±0.2 mm |
| Load capacity | Not stated |
| Motor | Hybrid servo motor, 2.2 Nm |
| Gearbox | 1:6 |
| Controller | Custom STM32-based controller circuit |
| Power supply | 24 VDC / 15 A |
| Cable supplied | 3 m USB-B |
| Frame | Aluminium profile |
| Control methods | G-code; manual buttons |
| Drawing dimensions (units not printed, mm implied) | Length L1200; widths D+66 and D+138 (the larger includes the motor); side view shows 60 and 50 (frame and leg, as drawn) and leg spacing 168 / 460 / 460 |
| Motor driver, encoder type and resolution, pulses/mm | Not stated |
| I/O count, Ethernet, serial settings | Not on the specification page. From the G-code page: 4 inputs, 4 outputs, TCP server (reset port 8844), serial 115200 8N1 |
| Firmware / mainboard version | Not on the specification page. G-code page: firmware 2.1.1, mainboard 2.1 |

---

## 3. Transport & framing

Same as `conveyor-encoder-x.md` section 3 (XC 2.1.1): serial 115200 8N1 or TCP, one LF-terminated command per line, case-sensitive, 128-character serial line limit, wait for each reply.

## 4. Handshake & identification

Same as `conveyor-encoder-x.md` section 4: `IsXConveyor` → `YesXConveyor`, `FirmwareVersion` → `FirmwareVersion:2.1.1`, `MainboardVersion` → `MainboardVersion:2.1`.

## 5. Completion & errors

Same as `conveyor-encoder-x.md` section 5.

## 6. Command reference

Same as `conveyor-encoder-x.md` section 6A (XC 2.1.1). No command is specific to the industrial conveyor.

Points where the specification and the protocol meet:

| Topic | Specification page | G-code page |
|---|---|---|
| Speed limit | 400 mm/s maximum (mechanical rating) | `M311`/`M313` are limited to `20000 / pulses_per_mm` mm/s; the page says this firmware limit is not the mechanical rating |
| Manual control | "Button Controls" | Button mode on encoder channels (`M316 3` + `M310 3`) and input functions on the four dedicated inputs (`M332`). Which of these the factory buttons use: not stated |
| Motor | Hybrid servo | Controller drives motor pins PUL/DIR/EN. `M315 E` (run-with-encoder flag) is stored but, per the page, is not used by the motion loop and does not enable closed-loop positioning |

## 7. Modal state & defaults

Same as `conveyor-encoder-x.md` section 7. Factory calibration for this conveyor (motor pulses/mm, encoder pulses/mm, acceleration, default mode) is not given on either page.

## 8. Unsolicited messages

Same as `conveyor-encoder-x.md` section 8.

## 9. Not stated / unclear

- The pairing "industrial conveyor = XConveyor XEncoder board, firmware 2.1.1" rests on page naming, not on an explicit statement.
- No factory pulses/mm, so the firmware speed limit (`20000 / pulses_per_mm`) cannot be compared with the 400 mm/s rating.
- Whether belt width variants differ in any setting: not stated.
- Whether the "Desktop Conveyor" (firmware 1.1.3, `conveyor-encoder-x.md` variant DC 1.1.3) has any relation to this product: not stated; no specification page for it was read.
- Acceleration rating and load capacity: not stated.
