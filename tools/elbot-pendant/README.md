# Elbot pendant · Waveshare ESP32-S3-Touch-LCD-1.83

This firmware uses the [Waveshare 1.83](https://docs.waveshare.com/ESP32-S3-Touch-LCD-1.83)
240 × 284 ST7789P display, CST816D touchscreen and BOOT button. It connects to the existing
Delta X Software Pro Remote service at `192.168.1.36:8787`. It uses a single Elbot with the
`elbot` profile and a serial or simulated link on that host. It does not connect to the
arm directly. Use a trusted, isolated 2.4 GHz WPA2 or WPA3 personal network. The Remote protocol
uses plain HTTP. Wi-Fi credentials and the pairing cookie are stored in device flash.
The Engineer password is entered on the device and is never saved as a setting.

## Update this pendant on the Mac

With the pendant idle, connect only the intended Waveshare. Open `4-Update.command`
and type `UPDATE`. This option is packaged when a previous image is available. It
requires the matching backed-up board, previous application and partition layout.
It writes just the app and verifies it. Wi-Fi and pairing stay in place. If the
checks fail, stop and check the board and bundle. The full installer resets settings.

## Install on this Mac

1. Check the board label. Connect only the intended Espressif USB JTAG device with a data cable.
   Close serial monitors. If the USB device is missing, hold BOOT while connecting the
   USB cable and release BOOT after enumeration. Each utility resets the board.
2. In the prepared bundle, open `1-Backup.command` and enter `BACKUP`. Wait for verification.
   The utility stores all 16 MiB locally under
   `~/Library/Application Support/Elbot Pendant/Backups`, keyed by the chip identity.
   Keep the file private. It can contain network credentials. The utility refuses to
   replace an existing backup or work on a protected chip.
3. Open `2-Install.command` and enter `INSTALL`. This replaces the firmware and resets
   the active configuration. Do not disconnect power until verification completes.
   Restart with BOOT released. To return to the saved image, open `3-Restore.command`
   and enter `RESTORE` on that same board. Restoring overwrites the whole flash.
4. The display starts in English. Choose your network after the first scan, or tap
   Hidden to type its name. Enter the Wi-Fi password (8–63 characters), then tap Connect.
   Use Settings → Scan Wi-Fi to change networks. A different SSID requires pairing again.
5. From a paired Engineer browser,
   open Settings → Access → Show a code. Tap Pair and enter the six digits on the pendant.
   Use Settings to switch languages. Hold Forget for two seconds and lift to erase Wi-Fi
   and pairing. Remove the client under
   Settings → Access on the Pi as well if the pendant was lost or reset while offline.

## Check touch and BOOT

Open Settings → Touch test. Hold the blue area for a few seconds. The timer should
advance smoothly and the tap count should increase once on release. Touch drops
counts interrupted samples and invalid readings during a contact. BOOT OK indicates
the physical button state. This page sends no control requests.

## Keypad

Tap a number repeatedly to cycle its letters. For example, tap 2 three times for c.
Wait 0.85 seconds before entering another letter on the same key. A different key
commits the previous letter immediately. Use # for abc, ABC and 123. Use * to select
symbols and tap * again to return. 0 enters a space in letter mode. Del deletes one
character. Pairing codes use direct digits. Password characters are briefly visible
while being composed and then masked.

## Operation

Start with a simulated Elbot on an isolated test system. Pairing grants Operator access.
A host administrator can allow Jog for one existing pairing by putting its public
paired device ID alone in `elbot-pendant.id` in the host data directory. Verify the
pairing on the host first. Never use a display name, password, cookie or pairing code.
Keep this file writable only by the service owner. Reconnect the pendant to pick up
the grant. Removing the file or unpairing revokes it. A new pairing needs a new grant.

With the grant, a ready Elbot can be jogged directly at 1, 2, 5, 10 or 20 mm/s on
X, Y and Z. Rotations and joint jogs remain limited to 1, 2 or 5 degrees/s.
The higher speeds and live readout require the updated Remote host.

To grant direct digital output control to the same Operator, put the same paired
device ID alone in `elbot-pendant-io.id` in the host data directory. Protect it
like the Jog file and reconnect the pendant. Both files must match this pairing.
The host checks them on each request. Removing the I/O file revokes only this
extra access. Unpairing revokes both grants. The I/O grant allows ON, OFF and
Read M12 on a connected, homed and ready Elbot. Mode changes, analog outputs
and arbitrary commands are outside the grant.

To allow motor control without Engineer, place that same device ID alone in
`elbot-pendant-motors.id` next to the Jog file, writable only by the service
owner. Reconnect the pendant. Both the Jog and motor files must match the
current pairing. The I/O grant is independent. Removing the motor file blocks
further Operator motor requests, including a pending release. Removing a grant
does not change the physical motor state.

For direct Teach and Elbot link control, use `elbot-pendant-teach.id` and
`elbot-pendant-link.id` respectively. Each optional file must contain the same
public device ID as the Jog file. Protect them like the Jog file and reconnect
the pendant. Removing either file revokes that Operator permission. These
permissions do not grant access to arbitrary variables, ports or device setup.

To grant saved program control, put the same paired device ID alone in
`elbot-pendant-programs.id` alongside the Jog file. Restrict writes to the service
owner and reconnect the pendant. Both files must match this pairing. This grants
Dry run, Run and graceful finish in the active project. Review the saved programs
before granting access. They can control other devices and outputs. Removing the
grant prevents further Operator requests and does not end a running program.

Manual drive queries still require Engineer. The pendant locks
Engineer after two minutes without an accepted action and on loss of the session.
Keep the hardware E-stop accessible.
The Wi-Fi link, BOOT switch and touchscreen are ordinary controls, not safety devices.
Network latency and controller braking mean the arm can continue moving after a release.
Do not use multiple control clients simultaneously.

- With the link grant, tap Connect Elbot on the dashboard when offline. Tap
  Menu → Disconnect Elbot when idle and the arm and load are supported. The
  pendant stays paired to the Pi. Both actions use the single Elbot already
  configured in the current project. For faults or lost links, check Remote.
- A paired Operator can use Menu → Home & motors → Go Home.
  Clear the path first. Lifting your finger inside the button starts Home
  immediately. Sliding off cancels. Home moves the arm to its existing reference.
  It does not save a new home. Check M463 if requested.
  Faults, unknown drive state or an untrusted pose block Jog. No automatic resume.
  To release the motors, first support the arm against falling. Hold the red
  Arm supported button for two seconds and lift when prompted. This gesture
  acknowledges support and requests release in a single step.
  Releasing early or sliding off cancels. Release requires the motor grant or
  Engineer with the Jog grant, an idle powered homed arm, known drive status
  and a fresh one-use review. While the arm is supported and the motors are
  released, tap Hold motors once to power them with the motor grant or Engineer.
  Check Home again. If the outcome is uncertain, check Remote before continuing.
- Jog starts at 20 mm/s for XYZ and 5 degrees/s for WUV and J1–6. Tap the middle
  header to cycle groups. Each change restores the group default. Tap the speed to
  cycle lower rates. A clean tap of 45–239 ms followed by 35 ms of stable release
  requests one 1 mm or 1 degree step. Let the step finish before tapping again.
  A hold starts continuous Jog after 240 ms and a fresh check. No BOOT is required.
  Release or slide off to request a stop. Interrupted contact, a lost heartbeat or
  30 seconds also ends the hold. A hold never adds a step on release. Check the
  reason above the buttons. “Stop unconfirmed!” requires checking the arm before
  continuing. The timer measures touch duration. A dash marks missing or stale
  telemetry during Jog.
- With the Teach grant or Engineer, tap Teach on a ready arm, select P1–P16
  with the arrows and tap Save. This persists all six coordinates in the
  current project and replaces an existing point in that slot. Operator Teach
  always uses the host pose and refuses to overwrite a different variable type.
- Enter Engineer for grid creation. Tap the action once
  and lift inside the button. Sliding off cancels. Home and Run may move the
  robot immediately. Check the selection first and wait for the result before
  touching the screen again.
- In I/O, select T0 D0–D7 or T1 D0–D1. Without the I/O grant, enter Engineer
  to write outputs. If the T0 mode is unknown, tap Read M12 first. Check the
  load and wiring before tapping ON or OFF. Each tap writes the selected pin
  immediately. The display shows the last command, not a measured voltage.
  Use Engineer to refresh Inputs for controller and tool pins.
  Device log shows the last six lines, newest first.
- Menu → Pick & Place uses P1 for every pick and P2 for the first placement.
  Use the arrows and Next for rows and columns (1–10), signed X and Y pitch in mm
  (up to 200), lift (5–150 mm), grip output and speed (1–20 mm/s). Defaults are
  2 × 2, +30 mm on each axis, 30 mm lift, T0 D1, 10 mm/s. Save creates a separate
  editable GScript with frozen poses. Recreate it if the points change. It first
  moves vertically to the higher taught Z plus lift, fills columns along X before
  advancing along Y and returns to the clearance height after each placement.
  It assumes an empty open gripper, ON to grip, OFF to release and a 300 ms dwell.
  It does not wait for part detection or verify grip.
- Inspect the saved script, gripper polarity, starting pose, clearances and all
  cells before running. With the program grant or Engineer, open Menu → Programs
  and use the arrows to select a saved program. Tap Refresh after edits. Dry run
  uses the twin and cannot verify physical clearances. Run starts the displayed
  revision from the first line on the Pi. The program continues if Wi-Fi drops.
  Tap Stop after this command on the dashboard or on the running program's page
  to finish after the current command. The dashboard shows a single running
  program again after reconnecting. This action does not send a robot stop or
  release the motors. The gripper can stay on. Use the physical emergency stop
  for emergencies.

## Build and test offline

Use ESP-IDF 5.5.2 with the ESP32-S3 toolchain and set `LVGL_DIR` to the LVGL 9.5.0
source tree, including its bundled DejaVu Sans font and license. Set `DX_FONT_PYTHON` to
a Python 3 interpreter with Pillow. From this directory with the ESP-IDF environment active:

```sh
export IDF_COMPONENT_MANAGER=0
idf.py build
sh tests/check.sh
sh mac/package.sh build ../../bundles/Elbot-Pendant-1.83
```

The Mac launchers use the local ESP-IDF 5.5 Python 3.9 environment and esptool 4.
The host test compiles the same C controller against ESP-IDF cJSON. A Rust test routes
its messages through a paired HTTP client on loopback into an isolated simulator
with automatic port probing disabled. This does not test the ESP radio, TCP stack,
touch controller, electrical signals or physical stopping response.
