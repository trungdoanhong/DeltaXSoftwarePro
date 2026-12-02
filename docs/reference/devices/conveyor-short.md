# Short Conveyor — protocol reference

A small stepper conveyor with four positional commands, no handshake and no error replies. It is **not** the XConveyor board (`conveyor-encoder-x.md`): the same M-numbers mean different things here.

Naming hazard: the specification page slug is `conveyor_x` and the firmware repository is named "Conveyor-X-Firmware", but the product is called "Short Conveyor". "X Conveyor" / "XConveyor" is the industrial controller.

---

## 1. Source

Read on 2026-12-02 with a browser (full page text, plus the dimension drawing).

| URL | Page title |
|---|---|
| https://docs.deltaxrobot.com/reference/gcodes/gc_short_conveyor/ | "Short Conveyor — G-code reference" |
| https://docs.deltaxrobot.com/reference/specifications/accessories/delta_x2_accessories/conveyor_x/ | "Short Conveyor Specifications" |

The G-code page links to the firmware source (`github.com/deltaxrobot/Conveyor-X-Firmware`, file `Conveyor-X-Firmware.ino`). That file was not read; nothing here comes from it.

---

## 2. Identity & specs

| Item | Value |
|---|---|
| Product | Short Conveyor, for Delta X 1 and Delta X 2 |
| Belt length | 500 or 1000 mm |
| Belt width | 120 mm |
| Drawing dimensions (units not printed, mm implied) | Length L500/1000; overall width 216; height 45 |
| Max speed | 200 mm/s |
| Positioning accuracy | ±0.2 mm |
| Load capacity | Not stated |
| Motor | NEMA 17 stepper |
| Transmission | 1:3 GT2 belt-drive gearbox |
| Steps per mm | 84 (fixed in firmware; one step ≈ 0.0119 mm) |
| Belt / rollers / frame | PVC / 3D printed / 2020 aluminium profile |
| Control board | ATmega328P MCU |
| Motor driver | Not stated |
| Power supply | 12 VDC / 3 A |
| Encoder | None (position is counted from commanded steps) |
| Digital I/O | None |
| Ethernet | None |
| Manual control | Potentiometer (knob), 0–200 mm/s, one direction |
| Communication | Serial, 115200 baud, 8 data bits, no parity, 1 stop bit. Connector type not stated |
| Firmware version | Not stated; no version query exists |

---

## 3. Transport & framing

| Item | Value |
|---|---|
| Serial | 115200 8N1 |
| TCP | None |
| Line terminator (host → device) | `\n`. CRLF is also accepted for the four numeric commands |
| Line terminator (device → host) | Not stated |
| Command form | Uppercase command name at the very start of the line, one space, one numeric value: `M311 50` |
| Parameters | Positional only. `M311 S50` is wrong. All four commands are setters; there are no queries |
| Missing or non-numeric value | May be parsed as zero |
| Case | "Use uppercase"; behaviour of lowercase not stated |
| Max line length | Not stated |
| Commands in flight | One. Send a line, wait for `Ok`, then send the next |
| Queueing | None. Commands sent during a position move can alter that move's step count, direction or speed |

---

## 4. Handshake & identification

| Item | Value |
|---|---|
| Detection command | None. `IsXConveyor` is not implemented and produces no error reply |
| Version / date / address queries | None |
| Boot text | `Begin:` printed at startup |
| Reply to unsupported commands | No error reply (page wording). Whether anything else is printed: not stated |

Consequence: the only device-originated identification is `Begin:` after power-on or reset. Probing with a real command changes state (see `M310`).

---

## 5. Completion & errors

| Situation | Reply |
|---|---|
| `M310`, `M311`, `M313` | `Ok` immediately |
| `M312` with a nonzero distance | `Ok` when the requested step count is complete. The firmware then stops the step timer and disables the motor driver |
| `M312 0` | `Ok` immediately (does not cancel a running move) |
| `M312` with a distance that rounds to zero steps | No reply |
| Unsupported command | No error reply |
| Error strings | None documented |

`Ok` is an acknowledgement only. In potentiometer mode the movement commands do not immediately drive the motor, even when `Ok` is returned.

---

## 6. Command reference

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| M310 Select Control Mode | `M310 <mode>` | `0` potentiometer mode (**startup default**): the knob sets speed 0–200 mm/s in one direction. `1` serial mode: `M311` for continuous motion, `M312` for relative moves | `Ok` | No (RAM) | Selecting `1` sets the continuous speed request to zero; it does not clear an active position move. The knob is ignored in serial mode. `M310 0` hands the belt back to the current knob setting. Change mode only after a position move has finished |
| M311 Set Continuous Speed | `M311 <speed>` | Signed mm/s; sign selects direction; `0` stops. Magnitude limited to 200 mm/s; magnitude below 0.01 mm/s is treated as zero | `Ok` | No | Needs serial mode (`M310 1`). No acceleration ramp: step timing changes directly. `M311 0` does not cancel an active `M312` |
| M312 Move Relative Distance | `M312 <distance>` | Signed mm, **relative** to the current belt position. Converted at 84 steps/mm, rounded to the nearest whole step | `Ok` on completion (see section 5) | No | Needs serial mode. Speed from `M313`. Not an absolute position, not homing. **Positive `M312` moves opposite to positive `M311`**; negative likewise. No cancel command |
| M313 Set Position Move Speed | `M313 <speed>` | mm/s, positive, at most 200. Startup default 30 | `Ok` | No | Value is taken as-is: not validated and not clamped (unlike `M311`). Zero or negative must not be used. Set while stopped. Does not start a move |

Examples:

```text
> M310 1        < Ok
> M311 50       < Ok        (runs at 50 mm/s)
> M311 -50      < Ok        (other direction)
> M311 0        < Ok        (stop)
> M313 30       < Ok
> M312 100      < Ok        (sent when the 100 mm move ends)
> M312 -100     < Ok        (sent when the move ends)
```

---

## 7. Modal state & defaults

| State | Power-up value | Persists? |
|---|---|---|
| Control mode | `0` potentiometer — **the knob can start the belt right after power-on or reset** | No |
| Continuous speed request | Not stated for power-up; forced to zero when `M310 1` is selected | No |
| Position-move speed | 30 mm/s | No |
| Steps per mm | 84, fixed | Firmware constant |
| Units | mm, mm/s | — |
| Saved settings | None. All settings are in RAM; there is no save command | — |

---

## 8. Unsolicited messages

| Message | When |
|---|---|
| `Begin:` | Startup (power-on or reset) |
| `Ok` (delayed) | End of a nonzero `M312` move |

No position, encoder or input reports exist.

---

## 9. Not stated / unclear

1. Reply line terminator, and whether `Begin:` is followed by anything.
2. Firmware version and any way to identify the device on request.
3. Behaviour of `M310` with a value other than 0 or 1.
4. What exactly happens to `M311`/`M312` sent in potentiometer mode. The page says they "do not immediately drive the motor, even when a command returns Ok"; whether the request is kept and applied later, and whether an `M312` in that mode ever sends a completion `Ok`, is not stated.
5. Whether the motor driver is enabled or released while idle in serial mode after `M311 0` (it is disabled after an `M312` completes).
6. Result of `M313` above 200, zero or negative — only "do not use".
7. Maximum line length and behaviour of lowercase commands.
8. Maximum `M312` distance.
9. Which physical direction "positive" is.

Oddities on the pages:

- The G-code page's Quick Start shows the commands as `text M310 1`, `text M311 50`, `text M311 0`. The word `text` is a rendering artefact of the page, not part of the command.
- Direction convention is inverted between `M311` and `M312` (stated by the page as a firmware fact).
- The specification says speed is adjusted by "G-code / Potentiometer" and gives 200 mm/s as maximum; `M313` is not clamped to that maximum by the firmware.
- Specification table spells the frame material "Alumium".
