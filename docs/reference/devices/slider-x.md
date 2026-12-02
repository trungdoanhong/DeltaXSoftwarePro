# Slider X — protocol reference

The maker's page for this device is very thin: five commands with syntax and a one-line description each. It gives **no replies, no serial settings, no detection command and no limits**. Everything marked "not stated" below must be measured on real hardware before a simulator can be called faithful.

---

## 1. Source

Read on 2026-12-02 with a browser (full page text, plus the dimension drawing).

| URL | Page title |
|---|---|
| https://docs.deltaxrobot.com/reference/gcodes/gc_slider/ | "Slider X — G-code reference" |
| https://docs.deltaxrobot.com/reference/specifications/accessories/delta_x2_accessories/slider_x/ | "Slider X Specifications" |

---

## 2. Identity & specs

| Item | Value |
|---|---|
| Product | Slider X — linear axis that extends the robot's working space; for Delta X 1 and Delta X 2 |
| Travel ("working space") | 300 mm |
| Max payload | 8 kg |
| Max speed | 80 mm/s |
| Max acceleration | 900 mm/s² (page prints "mm/s2") |
| Position accuracy | ±0.1 mm |
| Weight | 2 kg |
| Power supply | 12 VDC / 3 A |
| Communication | UART |
| Control method | G-code |
| Body / motion / belts | Aluminium / V-wheel / GT2 |
| Drawing dimensions (units not printed, mm implied) | 580 × 216 |
| Motor | "Stepper motor" (from the `M323` description); type and driver not stated |
| Steps per mm, homing sensor, encoder, I/O | Not stated |
| Baud rate, data format, connector | Not stated |
| Ethernet | Not mentioned |
| Firmware / mainboard version | Not stated |

---

## 3. Transport & framing

| Item | Value |
|---|---|
| Physical layer | UART (specification page) |
| Baud rate / data format | Not stated |
| Line terminator | Not stated |
| Case sensitivity | Not stated (all examples are uppercase) |
| Separator | One space between command and value in every example |
| Comments | Examples carry `;` comments (`M320    ;slider homing`). Whether the device accepts them is not stated |
| Max line length, commands in flight, queueing | Not stated |

---

## 4. Handshake & identification

Not stated. The pages document no detection command, no firmware-version query and no address.

---

## 5. Completion & errors

Not stated. No reply text is given for any command — not for success, not for completion of a move, not for errors.

---

## 6. Command reference

| Command | Syntax (as printed) | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| M320 Homing | `M320` | None | Not stated | — | Slider returns to its original (home) position "at the default speed". The default speed value is not stated |
| M321 Set Moving Speed | `M321 [<value>]` | Speed in mm/s. Range and default not stated (specification: max 80 mm/s) | Not stated | Not stated | |
| M322 Set Desired Position | `M322 [<value>]` | Position in mm, measured from the home point. Range not stated (specification: 300 mm travel) | Not stated | — | Moves to that point. Absolute with respect to home |
| M323 Disable Stepper Motor | `M323` | None | Not stated | — | Normally the motor holds position. After this command the motor releases and the slider can be moved by hand |
| M324 Set Acceleration | `M324 [<value>]` | Acceleration. Unit printed as "mm/m^2" in the parameter text and "mm/s2" in the example. Range and default not stated (specification: max 900 mm/s²) | Not stated | Not stated | |

Examples from the page:

```text
M320
M321 60
M322 150
M323
M324 500
```

---

## 7. Modal state & defaults

| State | Value |
|---|---|
| Speed at power-up | Not stated |
| Homing speed ("default speed") | Not stated |
| Acceleration at power-up | Not stated |
| Position reference | Home point; the page does not say whether homing is required before `M322` |
| Motor state at power-up | Not stated. Page: "normally, the stepper motor will hold the position" |
| What persists across power cycles | Not stated |
| Units | mm, mm/s; acceleration unit inconsistent (see section 9) |

---

## 8. Unsolicited messages

Not stated. No boot text, position reports or other device-originated messages are documented.

---

## 9. Not stated / unclear

1. **All replies.** Whether commands answer `Ok`, when the answer to `M320`/`M322` is sent (on receipt or on completion), and any error text.
2. **Detection.** No identification command is documented, so nothing on the page supports telling a slider apart from another serial device.
3. Baud rate, data format, line terminator.
4. Whether `M322` before homing is allowed, and what position the device assumes at power-up.
5. Behaviour beyond travel (negative values, values above 300 mm) and above the rated speed/acceleration.
6. Whether a new `M322` during a move is queued, ignored or replaces the target.
7. How the motor is re-enabled after `M323`, and whether the position reference survives `M323`.
8. Whether `M321`/`M324` values are saved.
9. Whether the square brackets in `M321 [<value>]` mean the value is optional; no example omits it.

10. Whether `M321` changes the homing speed: `M320` homes "at the default speed", which is not defined.

Inconsistencies and loose wording on the page:

- `M324`: parameter text says "acceleration in mm/m^2", the example comment says "set accel is 500 mm/s2".
- `M322` is titled "Set Desired Position" and its example comment reads "set slider position is 150mm"; the description is what says the slider moves to that point.
