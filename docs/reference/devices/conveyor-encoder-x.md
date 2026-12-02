# XConveyor / XEncoder controller board — protocol reference

Covers every controller that answers `IsXConveyor` with `YesXConveyor`. The maker documents **two firmware variants on two pages**; both are in this file because they share the handshake and most commands, and a driver or simulator must tell them apart.

| Tag used below | Product name on the page | Firmware | Page |
|---|---|---|---|
| **XC 2.1.1** | "XConveyor XEncoder" (one board, used as XConveyor or as XEncoder) | 2.1.1, mainboard 2.1 | `gc_industrial_conveyor` |
| **DC 1.1.3** | "Desktop Conveyor" | 1.1.3 | `gc_conveyor` |

Rule for this file: a statement without a tag applies to both variants because both pages state it. "Not stated" means the page is silent — do not fill it in.

---

## 1. Source

Read on 2026-12-02 with a browser (full page text, no truncation).

| # | URL | Page title | What it documents |
|---|---|---|---|
| 1 | https://docs.deltaxrobot.com/reference/gcodes/gc_conveyor/ | "Desktop Conveyor — G-code reference" | DC 1.1.3: 20 M-codes (M310–M319, M389–M398) |
| 2 | https://docs.deltaxrobot.com/reference/gcodes/gc_encoder/ | redirects to page 3, landing on `…/gc_industrial_conveyor/#encoder-commands` | Nothing of its own. Main text identical to page 3 (same length, same hash) |
| 3 | https://docs.deltaxrobot.com/reference/gcodes/gc_industrial_conveyor/ | "XConveyor XEncoder — G-code reference" | XC 2.1.1: 25 M-codes (XConveyor group 21, XEncoder group 4) |

How the pages relate:

- Page 3 says XConveyor and XEncoder are **the same controller board**; every command in either group works on either product. The two groups are only a functional grouping.
- Page 1 is a **different, older-numbered firmware** for a product called Desktop Conveyor. It refers to "X Conveyor" as another product ("the `B` parameter from X Conveyor is not implemented here"). It has no dedicated I/O commands, no `M399`, no `Reset`, no `MainboardVersion`, and its mode 3 means something else.
- XC 2.1.1 is taken to be the industrial conveyor's controller: its page slug is `gc_industrial_conveyor` and the industrial conveyor specification page is filed under "X Conveyor". Neither page says so outright — see `conveyor-industrial.md`. No specification page for the Desktop Conveyor was among the pages read.
- The Short Conveyor (`conveyor-short.md`) is unrelated: different board, four commands, no handshake.

---

## 2. Identity & specs

| Item | XC 2.1.1 | DC 1.1.3 |
|---|---|---|
| Firmware version (reply value) | `2.1.1` | `1.1.3` |
| Firmware date (reply value) | `27/10/2026` | `27/10/2026` |
| Mainboard version | `2.1` | Not stated (no such query documented) |
| Motor interface | Step/dir: PUL, DIR, EN pins | Same |
| Max step rate | 20000 pulses/s (speed limit = `20000 / pulses_per_mm` mm/s) | Not stated |
| Motor pulses/mm | Set with `M315 S`; factory value not stated (`31.83` is only an example) | Same |
| Encoder input | One encoder, channels A and B, reported as channel `P0` | Same |
| Encoder resolution | Not fixed: pulses/mm loaded from nonvolatile memory, counting scale 1, 2 or 4. Page warns not to assume the old reference's 5.12 pulses/mm | Same wording, without the 5.12 remark |
| Dedicated digital inputs | 4 (command index 0–3 = Input 1–4) | None documented |
| Dedicated digital outputs | 4 (command index 0–3 = Output 1–4) | None documented |
| Onboard potentiometer | Not mentioned; page says mode 3 "is not potentiometer mode" | Yes, used in mode 3 for speed and direction |
| Serial | 115200 baud, 8N1 | 115200 baud (data/parity/stop not stated) |
| Ethernet | TCP server; reset defaults: port 8844, IP 0.0.0.0 (= DHCP), DNS/gateway/subnet 0.0.0.0, MAC DE:AD:BE:EF:FE:32 | TCP server; "initial port" 8844 per page, other defaults not stated |
| USB connector, electrical levels, input polarity, supply voltage | Not stated on the G-code page | Not stated |
| Mechanical specs (belt, speed rating, load) | See `conveyor-industrial.md` | Not stated |

---

## 3. Transport & framing

| Item | Value |
|---|---|
| Serial | 115200 baud. XC 2.1.1: 8N1. DC 1.1.3: format not stated |
| TCP | Connect to the configured Ethernet IP and port. Number of simultaneous clients: not stated |
| Line terminator (host → device) | LF (`\n`). CRLF also accepted |
| Line terminator (device → host) | Not stated |
| One command per line | Yes |
| Case | Command names and parameter letters are case-sensitive. Text command `Reset` is explicitly case-sensitive |
| Separator | Spaces between parameters. `<…>` in syntax is a placeholder, never sent |
| Max line length | 128 printable characters on serial. Longer line is discarded and answered with `Unknown:UART line too long!`. Limit for TCP: not stated |
| Commands in flight | One. Wait for the expected reply before sending the next command |
| Queueing | Position moves are not queued. Any other queueing: not stated |
| Multiple options on one line | `M315`, `M317`, `M318`, `M319` (and `M331` on XC 2.1.1) act on the **first option only**; the rest of the line is ignored. `M332` and `M333` (XC 2.1.1) accept pin, function and value together, in any order |
| Interleaving | XC 2.1.1 page: automatic position or input reports can arrive between command responses. DC 1.1.3 page does not say this, but documents the same periodic reports |
| Address prefix | None. The stored device address is an identifier only |

---

## 4. Handshake & identification

Text commands (no M-code). Queries return data with no trailing `Ok`.

| Send | Reply | XC 2.1.1 | DC 1.1.3 | Notes |
|---|---|---|---|---|
| `IsXConveyor` | `YesXConveyor` | yes | yes | Detection |
| `IsXEncoder` | `YesXEncoder` | yes | yes | Same firmware answers both |
| `FirmwareVersion` | `FirmwareVersion:2.1.1` / `FirmwareVersion:1.1.3` | yes | yes | Only way documented to tell the variants apart |
| `Date` | `FirmwareDate:27/10/2026` | yes | yes | Query word is `Date`, reply key is `FirmwareDate`. Date format not stated (looks like DD/MM/YYYY) |
| `MainboardVersion` | `MainboardVersion:2.1` | yes | not documented | |
| `Address` | `Address:<value>` (example `Address:1`) | yes | yes | Unsigned 16-bit, 0–65535 |
| `Address:<value>` | `Ok` | yes | yes | Saved to nonvolatile memory. Not an IP address or port |
| `IP` | Same lines as `M398` | yes, no echo line on serial or TCP | yes; over TCP an extra first line containing `IP` is echoed, over serial there is no echo | |
| `Reset` | `XConveyor Reset` on the serial port, then restart after about 100 ms; no `Ok` | yes | not documented | Text goes to serial even when the command came over TCP. Restart only; configuration is kept |

---

## 5. Completion & errors

| Situation | Reply |
|---|---|
| Setting command accepted | `Ok` |
| Query | Data line(s), no trailing `Ok` |
| `M312` accepted | `Ok` **when the move finishes** |
| `M312` to the position already held | `Ok` immediately |
| `M312` in the wrong mode, or while a position move is running | No reply at all (ignored) |
| Serial line longer than 128 printable characters | `Unknown:UART line too long!` (line discarded) |
| Unrecognised M-code | XC 2.1.1: `Unknown:Gcode!`. DC 1.1.3: not stated |
| `M330` on an output that has function F1 or F2 (XC 2.1.1) | `Unknown:Output has function!` (output untouched) |
| `Reset` (XC 2.1.1) | No `Ok`; `XConveyor Reset` on serial |

Commands that reply with data instead of `Ok`: `M315` (no option), `M317` (no option), `M318` (no option), `M319 V`, `M397`, `M398`, all text queries in section 4, and on XC 2.1.1 also `M331 V`, `M332` (no option or pin only), `M333` (no option or pin only), `M399`.

Commands that reply `Ok` but do nothing:

| Command | When it is silently ineffective |
|---|---|
| `M311` | Modes 0 and 1. XC 2.1.1 also: any time a position move is running. DC 1.1.3 mode 3: accepted, then overwritten by the next potentiometer reading |
| `M314` | Any mode other than 0 |

---

## 6. Command reference

### 6A. XC 2.1.1 — "XConveyor XEncoder" page, in page order

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| M310 Set Motion Mode | `M310 <mode>` | `0` output-pin mode (PUL/DIR/EN driven by `M314`). `1` position mode (`M312`, `M313`). `2` velocity mode (`M311`). `3` input-control mode (functions assigned with `M332`; also required for encoder-button control `M316 3`). Factory default: not stated | `Ok` | Yes | Changing to a **different** mode stops motion and resets motor position, input-speed target and position-reached state. Re-sending the active mode resets nothing. Mode 3 is explicitly not a potentiometer mode |
| M311 Set Speed In Velocity Mode | `M311 <speed>` | Signed mm/s; sign selects direction; `0` requests a stop. Limited to `20000 / pulses_per_mm` mm/s. Default: not stated | `Ok` at once (acknowledges the request, not that speed is reached) | Not stated | Acts in mode 2 or 3. Acceleration is applied; a reversal decelerates to zero first. Never interrupts a position move. In modes 0/1 or during a position move: ignored, still `Ok` |
| M312 Set Position | `M312 <position>` | Absolute motor position, mm, measured from startup or the last actual mode change. Range: not stated | `Ok` when the move finishes; immediately if already there; nothing if ignored | No | Needs mode 1. Not queued. Speed from `M313`. Re-sending `M310 1` does not move the origin. Differs from the relative move of `M332 F3` |
| M313 Set Speed In Position Move | `M313 <speed>` | mm/s; absolute value used; limited to the max step rate for the configured pulses/mm. Default 50 mm/s when no valid stored value exists | `Ok` | Yes | Applies to later position moves, including relative moves triggered by `M332 F3` |
| M314 Set Motor Pins Level | `M314 P<pin> V<level>` | `P`: 0 = PUL, 1 = DIR, 2 = EN. `V`: 0 = LOW, 1 = HIGH. Order must be `P` then `V` | `Ok` | Not stated | Works only in mode 0. In other modes the pins are not changed but `Ok` is still returned |
| M315 (read) | `M315` | — | `M:<mode> S:<pulses_per_mm> R:<reverse>` | — | Reports only M, S, R (not acceleration, encoder flag or button-start speed) |
| M315 S | `M315 S<pulses_per_mm>` | Motor pulses per mm; positive calibrated value. Factory value: not stated | `Ok` | Yes | One option per line |
| M315 R | `M315 R<reverse>` | `0` normal, `1` reversed | `Ok` | Yes | Configure while stopped |
| M315 E | `M315 E<enable>` | `0` or `1`, run-with-encoder flag | `Ok` | Yes | Stored only. Not used by the motion loop; no closed-loop positioning |
| M315 P | `M315 P` | No value | Not explicitly stated | — | Stops an active position move immediately and updates the estimated motor position from pulses already sent. Move counter is cleared, so a new `M312` can follow without a mode change |
| M315 A | `M315 A<acceleration>` | mm/s²; nonnegative; `0` = no ramp. Default: not stated | `Ok` | Yes | |
| M315 B | `M315 B<button_start_speed>` | Start speed used when encoder button A is held in `M316 3` + `M310 3`. Unit not stated (other speeds are mm/s) | `Ok` | No (RAM only; `B` does not save itself) | Not the speed step of the `M332` inputs |
| M330 Set Output Pin | `M330 P<pin> V<state>` | `P`: 0–3 (Output 1–4). `V`: 0 = off, 1 = on. Order must be `P` then `V` | `Ok`, or `Unknown:Output has function!` | Not stated | Output must be in function F0 (`M333`). With F1/F2 assigned the request is rejected and the output stays automatic |
| M331 V | `M331 V<pin>` | pin 0–3 (Input 1–4) | `I<pin> V<state>`, no `Ok` | — | Reads current state |
| M331 T | `M331 T<pin>` | pin 0–3 | `Ok` | No (lost on restart) | Enables `I<pin> V<state>` reports on every raw logic change (not the debounced `M332` trigger) |
| M331 S | `M331 S<pin>` | pin 0–3 | `Ok` | No | Disables change reports |
| M332 (read all) | `M332` | — | Four lines, `I0` … `I3`, no `Ok` | — | |
| M332 (read one) | `M332 I<pin>` | pin 0–3 | `I<pin> F<function> V<value>` | — | Value printed with two decimals in the example |
| M332 (set) | `M332 I<pin> F<function> V<value>` | `F0` none (value ignored). `F1` raise speed target, value = step in mm/s. `F2` lower speed target, value = step in mm/s. `F3` relative move, value = signed distance in mm. `F4` stop (value ignored). `V` optional; order of parameters is free | `Ok` | Yes | Functions act only in mode 3. Trigger: input logic becomes 1 after being stable for more than 25 ms. F1/F2 held longer than 1.5 s repeat about every 100 ms. F1/F2 ignored during a position move. F3 accepted only when stopped with no pending reversal or position move; uses `M313` speed. F4 stops a position move at once, or requests zero velocity for a speed run. Input-speed target is zero after every mode change |
| M333 (read all) | `M333` | — | Four lines, `O0` … `O3`, no `Ok` | — | |
| M333 (read one) | `M333 P<pin>` | pin 0–3 | `O<pin> F<function> V<value>` | — | Reply prefix is `O` although the command uses `P` |
| M333 (set) | `M333 P<pin> F<function> V<value>` | `F0` manual (`M330`). `F1` on while the position-reached flag is set. `F2 V0` on when a nonzero requested velocity has been reached in a velocity run. `F2 V>0` on when signed motor speed ≥ threshold (mm/s). `F2 V<0` on when signed motor speed ≤ threshold (mm/s). Order of parameters is free | `Ok` | Yes | Assigning a function first turns the output off; the next control update applies the condition. F1 flag is set by a completed position move or an already-reached `M312` target, is maintained (not a pulse), and is cleared by a new move or a mode change. `F2 V0` never fires for position moves or a zero target. Signed thresholds work in velocity and position moves. Outputs follow the firmware's motion state, not encoder feedback |
| M389 Enable Ethernet | `M389 <enable>` | `1` enable at startup and initialise now with the current configuration. `0` disable at next startup | `Ok` | Yes (flag and current Ethernet configuration are saved immediately) | `0` does not close a running server or client connection. When enabling, initialisation status and the assigned IP are also printed on serial |
| M390 Set Ethernet Port | `M390 <port>` | TCP server port. Reset value 8844 | `Ok` | When saved: `M396` (`M389` and `M399` also save) | Startup uses the stored port |
| M391 Set Ethernet IP Address | `M391 <o1> <o2> <o3> <o4>` | Four decimal octets. `0 0 0 0` = DHCP at the next initialisation | `Ok` | When saved: `M396` (`M389` and `M399` also save) | |
| M392 Set Ethernet DNS Address | `M392 <o1> <o2> <o3> <o4>` | Four decimal octets | `Ok` | When saved: `M396` (`M389` and `M399` also save) | |
| M393 Set Ethernet Gateway Address | `M393 <o1> <o2> <o3> <o4>` | Four decimal octets | `Ok` | When saved: `M396` (`M389` and `M399` also save) | |
| M394 Set Ethernet Subnet Address | `M394 <o1> <o2> <o3> <o4>` | Four decimal octets | `Ok` | When saved: `M396` (`M389` and `M399` also save) | |
| M395 Set Ethernet MAC Address | `M395 <b1> <b2> <b3> <b4> <b5> <b6>` | Six **decimal** bytes, 0–255 each | `Ok` | When saved: `M396` (`M389` and `M399` also save) | Hex MAC must be converted to decimal first |
| M396 Save and Init Ethernet Port | `M396` | — | `Ok` | Saves settings and enable flag | Then initialises the server, even if the enable flag is 0; does not change the flag. Status and assigned IP are printed on serial. Use serial: applying settings can drop the TCP link |
| M397 Get Ethernet Port Parameters | `M397` | — | Six lines (below), no `Ok` | — | Configured values held in RAM; may be unsaved or unapplied |
| M398 Get Ethernet Local Port Parameters | `M398` | — | Same six fields, no `Ok` | — | IP, DNS, gateway, subnet come from the live network stack; port and MAC from the configured values. With DHCP, `M397` can show 0.0.0.0 while `M398` shows the assigned IP |
| M399 Reset Ethernet Parameters | `M399` | — | Six lines with the reset values, no `Ok` | Yes (saved) | Restores port 8844, IP 0.0.0.0 (DHCP), DNS/gateway/subnet 0.0.0.0, MAC 222.173.190.239.254.50; re-initialises Ethernet at once. Enable flag, motor, encoder and I/O settings are untouched. Status also printed on serial |
| M316 Set Encoder Mode | `M316 <mode>` | `0` absolute position since last encoder reset. `1` change since the previous position report. `2` channels A/B as digital inputs (`M319`). `3` channels A/B as buttons (motion also needs `M310 3`) | `Ok` | Yes | Setting a mode clears the encoder position counters. Modes 2 and 3 replace pulse decoding |
| M317 (read) | `M317` | — | `P0:<position>`, two decimals, no `Ok` | — | Value follows the mode chosen with `M316` |
| M317 T | `M317 T<period_ms>` | ms. 50–65535 enables periodic reports; below 50, including 0, stops them | `Ok`, then `P0:<position>` every period | Not stated | Current period is shown as `T:` in the `M318` reply |
| M317 R | `M317 R` | — | `Ok` | — | Zeroes the encoder position. Does not touch the motor position used by `M312` |
| M318 (read) | `M318` | — | `M:<mode> C:<scale> S:<pulses_per_mm> R:<reverse> T:<period>` | — | |
| M318 S | `M318 S<pulses_per_mm>` | Positive calibrated pulses per mm for the selected scale | `Ok` | Yes | Clears encoder counters |
| M318 R | `M318 R<reverse>` | `0` normal, `1` reversed | `Ok` | Yes | Clears encoder counters |
| M318 C | `M318 C<scale>` | `1`, `2` or `4` (pulse-counting scale) | `Ok` | Yes | Clears encoder counters. Does not rescale `S` |
| M319 V | `M319 V<pin>` | `0` = channel A, `1` = channel B | `I<pin> V<state>`, no `Ok` | — | Needs `M316 2` |
| M319 T | `M319 T<pin>` | 0 or 1 | `Ok` | Not stated | Enables `I<pin> V<state>` reports on change |
| M319 S | `M319 S<pin>` | 0 or 1 | `Ok` | Not stated | Disables change reports |

Encoder-button behaviour in `M316 3` (XC 2.1.1 only). HIGH = pressed.

| Channel | Active longer than 150 ms | Held longer than 2 s |
|---|---|---|
| A | Button-speed target +5 mm/s | Target = start speed from `M315 B` |
| B | Button-speed target −5 mm/s | Target = zero speed |

Button actions only request velocity changes; they never interrupt a position move. They are separate from the four `M332` inputs.

### 6B. DC 1.1.3 — "Desktop Conveyor" page, in page order

| Command | Syntax | Parameters (unit, range, default) | Reply | Persisted? | Notes / restrictions |
|---|---|---|---|---|---|
| M310 Set Motion Mode | `M310 <mode>` | `0` output-pin mode. `1` position mode. `2` velocity mode. `3` **potentiometer mode**: the onboard potentiometer sets speed and direction (not a button mode). Factory default: not stated | `Ok` | Yes | Changing to a different mode stops the current motion and resets the motor position to zero. Re-sending the active mode leaves the position unchanged |
| M311 Set Speed In Velocity Mode | `M311 <speed>` | Signed mm/s; `0` requests a stop. Maximum: not stated | `Ok` at once (not "speed reached") | Not stated | Speed changes and reversals use the configured acceleration. Mode 2: acts. Mode 3: accepted, then replaced by the next potentiometer update. Modes 0/1: ignored, still `Ok` |
| M312 Set Position | `M312 <position>` | Absolute motor position, mm, from the origin set at startup or the last mode change. Range: not stated | `Ok` when the move finishes; immediately if already there; nothing if ignored | No | Needs mode 1 and no position move in progress; otherwise ignored with no completion reply. Re-sending `M310 1` does not reset the origin |
| M313 Set Speed In Position Move | `M313 <speed>` | mm/s; absolute value used. Default: not stated | `Ok` | **No** | Direction comes from the target, not from this value |
| M314 Set Motor Pins Level | `M314 P<pin> V<level>` | `P`: 0 = PUL, 1 = DIR, 2 = EN. `V`: 0 = LOW, 1 = HIGH. Order `P` then `V` | `Ok` | Not stated | Only in mode 0; elsewhere no pin change but still `Ok` |
| M315 (read) | `M315` | — | `M:<mode> S:<pulses_per_mm> R:<reverse>` | — | Does not report acceleration or the encoder flag |
| M315 S | `M315 S<pulses_per_mm>` | Positive calibrated motor pulses per mm | `Ok` | Yes | One option per line |
| M315 R | `M315 R<reverse>` | `0` normal, `1` reversed | `Ok` | Yes | |
| M315 E | `M315 E<enable>` | `0` or `1` | `Ok` | Yes | Stored only; unused by the motion loop |
| M315 P | `M315 P` | No value | Not explicitly stated | — | Stops an active position move immediately and updates the estimated motor position. **Move counter stays set**: switch to another mode and back before the next `M312` (which also resets the origin). Use only during an active position move |
| M315 A | `M315 A<acceleration>` | mm/s²; absolute value used. Default: not stated | `Ok` | Yes | |
| M315 B | — | — | — | — | Not implemented in this firmware |
| M316 Set Encoder Mode | `M316 <mode>` | `0` absolute since last reset. `1` change since previous report. `2` channels A/B as input pins (`M319`). Mode 3 not implemented | `Ok` | Yes | Changing the setting clears the encoder position counters |
| M317 (read) | `M317` | — | `P0:<position>`, two decimals, no `Ok` | — | |
| M317 T | `M317 T<period_ms>` | ms. 50–65535 enables; below 50, including 0, stops | `Ok`, then periodic `P0:<position>` | Not stated | |
| M317 R | `M317 R` | — | `Ok` | — | Zeroes encoder position only |
| M318 (read) | `M318` | — | `M:<mode> C:<scale> S:<pulses_per_mm> R:<reverse> T:<period>` | — | |
| M318 S | `M318 S<pulses_per_mm>` | Positive | `Ok` | Yes | Clears encoder counters |
| M318 R | `M318 R<reverse>` | `0` / `1` | `Ok` | Yes | Clears encoder counters |
| M318 C | `M318 C<scale>` | `1`, `2` or `4` | `Ok` | Yes | Clears encoder counters; does not rescale `S` |
| M319 V | `M319 V<pin>` | `0` = A, `1` = B | `I<pin> V<state>`, no `Ok` | — | Needs `M316 2` |
| M319 T | `M319 T<pin>` | 0 or 1 | `Ok` | Not stated | Enables change reports |
| M319 S | `M319 S<pin>` | 0 or 1 | `Ok` | Not stated | Disables change reports |
| M389 Enable Ethernet | `M389 <enable>` | `1` set the startup flag and initialise Ethernet now. `0` clear the flag | `Ok` | Page: the flag is saved with `M396` | `0` does not close a running server or client connection. Initialisation also prints status messages on serial |
| M390 Set Ethernet Port | `M390 <port>` | TCP server port. Page: the source defines 8844 as the initial port, but startup loads the stored value | `Ok` | Only after `M396` | |
| M391 Set Ethernet IP Address | `M391 <o1> <o2> <o3> <o4>` | Four decimal octets; `0 0 0 0` = DHCP | `Ok` | Only after `M396` | |
| M392 Set Ethernet DNS Address | `M392 <o1> <o2> <o3> <o4>` | Four decimal octets | `Ok` | Only after `M396` | |
| M393 Set Ethernet Gateway Address | `M393 <o1> <o2> <o3> <o4>` | Four decimal octets | `Ok` | Only after `M396` | |
| M394 Set Ethernet Subnet Address | `M394 <o1> <o2> <o3> <o4>` | Four decimal octets | `Ok` | Only after `M396` | |
| M395 Set Ethernet MAC Address | `M395 <b1> … <b6>` | Six decimal bytes, 0–255 | `Ok` | Only after `M396` | |
| M396 Save and Init Ethernet Port | `M396` | — | `Ok` | Saves settings and enable flag | Initialises Ethernet regardless of the flag. A cleared flag takes effect only after a restart. Status printed on serial |
| M397 Get Ethernet Port Parameters | `M397` | — | Six lines, no `Ok` | — | Configured values, possibly unsaved |
| M398 Get Ethernet Local Port Parameters | `M398` | — | Same six fields, no `Ok` | — | Live IP/DNS/gateway/subnet; configured port and MAC. Text command `IP` returns the same; over TCP it is preceded by an echoed `IP` line |

### 6C. Examples (reply values are illustrative unless they are a firmware version or date)

```text
> IsXConveyor            < YesXConveyor
> M310 1                 < Ok
> M313 300               < Ok
> M312 123               < Ok          (sent when the move ends)
> M311 200               < Ok          (velocity mode; speed not yet reached)
> M314 P2 V1             < Ok          (order P then V; mode 0 only)
> M315                   < M:1 S:31.83 R:0
> M315 S31.83            < Ok          (one option per line)
> M317                   < P0:5.32
> M317 T500              < Ok          then  P0:<position>  every 500 ms
> M318                   < M:1 C:2 S:10.24 R:1 T:500
> M319 V1                < I1 V1
> M395 18 52 86 120 171 5   < Ok       (MAC 12:34:56:78:AB:05 in decimal)
> M397                   < E_port:8844
                         < E_ip:192.168.0.2
                         < E_dns:192.168.0.1
                         < E_gateway:192.168.0.1
                         < E_subnet:255.255.255.0
                         < E_mac:18.52.86.120.171.5
```

XC 2.1.1 only:

```text
> M333 P0 F0             < Ok
> M330 P0 V1             < Ok          (or  Unknown:Output has function!)
> M331 V0                < I0 V1
> M332 I0 F1 V50         < Ok
> M332 I0                < I0 F1 V50.00
> M333 P1 F2 V50         < Ok
> M333 P1                < O1 F2 V50.00
> M399                   < E_port:8844
                         < E_ip:0.0.0.0
                         < E_dns:0.0.0.0
                         < E_gateway:0.0.0.0
                         < E_subnet:0.0.0.0
                         < E_mac:222.173.190.239.254.50
> Reset                  < XConveyor Reset      (on serial, no Ok, restarts)
```

### 6D. Variant differences at a glance

| Topic | XC 2.1.1 | DC 1.1.3 |
|---|---|---|
| `M310 3` | Input-control mode | Potentiometer mode |
| `M311` in mode 3 | Acts (subject to motion state) | Overwritten by the next potentiometer update |
| `M311` speed limit | `20000 / pulses_per_mm` mm/s | Not stated |
| `M313` | Saved; fallback 50 mm/s | Not saved; power-up value not stated |
| `M315 A` | Nonnegative; 0 = no ramp | Absolute value used |
| `M315 B` | Supported (RAM only) | Not implemented |
| After `M315 P` | Next `M312` works directly | Must change mode and back first |
| `M316 3` | Button mode | Not implemented |
| `M330`–`M333`, `M399`, `Reset`, `MainboardVersion` | Present | Not documented |
| `M389` | Saves flag and configuration at once | Page: flag is saved with `M396` |
| `IP` over TCP | No echo line | Echoes an `IP` line first |
| Unknown M-code | `Unknown:Gcode!` | Not stated |
| Serial format | 8N1 stated | Not stated |

---

## 7. Modal state & defaults

| State | XC 2.1.1 | DC 1.1.3 |
|---|---|---|
| Motion mode at power-up | Saved value. Factory default: not stated | Same |
| Motor position origin | Zero at startup and at each actual mode change | Same |
| Position-move speed (`M313`) | Saved; 50 mm/s if nothing valid is stored | Not saved; power-up value not stated |
| Velocity target at power-up | Not stated. Input-speed target is zero after a mode change | Not stated |
| Acceleration (`M315 A`) | Saved; factory value not stated | Saved; factory value not stated |
| Motor pulses/mm, direction reversal, encoder-run flag | Saved; factory values not stated | Same |
| Button-start speed (`M315 B`) | RAM only; power-up value not stated | n/a |
| Encoder mode, scale, pulses/mm, reversal | Saved; factory values not stated | Same |
| Encoder report period (`M317 T`) | Persistence not stated | Same |
| Encoder position counters | Cleared by `M316`, by any valid `M318` setting, and by `M317 R` | Same |
| Input change reports (`M331 T`) | Off after restart | n/a |
| Input functions (`M332`), output functions (`M333`) | Saved | n/a |
| Ethernet settings | In RAM until `M396`; `M389` and `M399` also save | In RAM until `M396` |
| Device address | Saved | Saved |
| Units | mm, mm/s, mm/s², ms; motor and encoder calibration in pulses/mm | Same |

---

## 8. Unsolicited messages

| Message | Format | Trigger | Variant |
|---|---|---|---|
| Encoder position report | `P0:<position>` (two decimals) | Every `M317 T<period_ms>` period, until `M317 T0` | both |
| Encoder-channel change | `I0 V<state>` or `I1 V<state>`, state 0/1 | `M319 T<pin>` enabled, in `M316 2` | both |
| Dedicated-input change | `I<0–3> V<state>` | `M331 T<pin>` enabled | XC 2.1.1 |
| Delayed move completion | `Ok` | End of an `M312` move | both |
| Reset notice | `XConveyor Reset` | `Reset` command; printed on the serial connection even if the command came over TCP | XC 2.1.1 |
| Ethernet initialisation status | Text not given on the page; XC 2.1.1 also prints the assigned IP | `M389 1`, `M396`, `M399`; printed on the serial connection | both (`M399` XC only) |
| Boot banner | Not stated | — | — |

Migration notes printed on the XC 2.1.1 page: position reports are `P0:<position>`, not the `P:<position>` of the old reference; do not assume 5.12 pulses/mm; `M319` needs `M316 2` and a channel number.

---

## 9. Not stated / unclear

Gaps a simulator author has to decide on (none of these are answered by the pages):

1. Line terminator of replies (LF or CRLF).
2. Whether `M315 P` itself replies `Ok`, and whether the interrupted `M312` still sends its completion `Ok`.
3. Whether a pending `M312` completion `Ok` is sent or dropped when the mode is changed, an `M332 F4` input fires, or the controller resets mid-move.
4. Reply to invalid input: unknown text command, non-M G-code, out-of-range mode or pin, missing value, negative pulses/mm. Only `Unknown:Gcode!` (unrecognised M-code, XC 2.1.1) and the over-length message are given. The DC 1.1.3 page gives no unknown-command reply.
5. Factory defaults: motion mode, acceleration, motor pulses/mm, encoder mode/scale/pulses/mm, Ethernet enable flag, device address, and (DC 1.1.3) position-move speed and IP settings.
6. Range limits for `M312` position, `M311`/`M313` speed on DC 1.1.3, acceleration, pulses/mm.
7. Number formats of replies beyond the examples (`S:31.83`, `V50.00`, `P0:5.32`); only the position is explicitly "two decimal places".
8. What `M317` returns while the encoder is in mode 2 or 3, and whether a one-shot `M317` counts as a "report" for the relative mode (`M316 1`).
9. Which port receives periodic and change reports when both serial and TCP are connected; how many TCP clients are served; TCP line-length limit.
10. Unit of the encoder position (mm is implied by pulses/mm, not stated) and sign convention relative to motor direction.
11. Whether `M317 T` and `M319 T` settings survive a restart.
12. Exact text of the Ethernet initialisation status lines and of any boot banner.
13. Electrical details: input/output levels and polarity, motor driver type, encoder type.
14. Old "hub" style commands (`M421`, `M422`, `M423`) and multi-channel replies `P<n>:` with n ≥ 1 appear on none of these pages. Only channel `P0` is documented.

Ambiguities and oddities on the pages:

- XC 2.1.1: encoder-channel reports (`M319`) and dedicated-input reports (`M331`) use the **same** format. `I0 V1` and `I1 V1` cannot be attributed to one source when both kinds of report are enabled.
- XC 2.1.1: `M333` is addressed with `P<pin>` but answers with `O<pin>`; `M332` uses `I<pin>` for both.
- The query is `Date` but the reply key is `FirmwareDate`.
- DC 1.1.3 `M312`: the page says to set the speed with `M313` first, yet gives no default and says the speed is not saved, so the power-up speed is unknown.
- DC 1.1.3: after `M315 P`, recovery needs a mode change, which also zeroes the position origin — an absolute position reference is lost on every stop.
- Both pages print a literal `?` where a dash or superscript was meant: "0?65535", "mm/s?", "M330?M333", "0?3". Read here as 0–65535, mm/s², M330–M333, 0–3.
- Both pages give the same firmware date for two different firmware versions.
- Heading "Set Speed In Velocity Mode" (`M311`) is narrower than the behaviour on XC 2.1.1, where it also acts in mode 3.
