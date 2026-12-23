# Elbot pendant · Waveshare ESP32-S3-Touch-LCD-1.83

This firmware uses the [Waveshare 1.83](https://docs.waveshare.com/ESP32-S3-Touch-LCD-1.83)
240 × 284 ST7789P display, CST816D touchscreen and BOOT button. It connects to the existing
Delta X Software Pro Remote service at `192.168.1.36:8787`. It uses a single Elbot with the
`elbot` profile and a serial or simulated link on that host. It does not connect to the
arm directly. Use a trusted, isolated 2.4 GHz WPA2 or WPA3 personal network. The Remote protocol
uses plain HTTP. Wi-Fi credentials and the pairing cookie are stored in device flash.
The Engineer password is entered on the device and is never saved as a setting.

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
   Use Settings to switch languages or forget the connection. Remove the client under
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
Teach, I/O changes and manual drive queries still require Engineer. The pendant locks
Engineer after two minutes without an accepted action and on loss of the session.
Keep the hardware E-stop accessible.
The Wi-Fi link, BOOT switch and touchscreen are ordinary controls, not safety devices.
Network latency and controller braking mean the arm can continue moving after a release.
Do not use multiple control clients simultaneously.

- Connect and home using the normal Remote controls. If the drive sample is missing, tap
  M463 while idle. Unknown or faulted drives, an untrusted pose, Auto and nonempty queues
  prevent operation. Resolve faults on Remote. No automatic Home, fault clearing or resume.
- Jog starts at 1 mm/s or 1 degree/s. Tap the middle header to cycle XYZ, WUV, J1–3 and
  J4–6. Changing groups resets the speed to 1. Tap the speed header to cycle the
  available speeds. The header turns red at 10 and 20 mm/s. Hold one direction.
  Jog no longer requires BOOT. It can start after 65 ms of continuous touch and a
  fresh pose check. The timer shows touch duration only. Release or slide out of
  the button to end Jog. A contact gap, two consecutive failed touch reads, a lost
  heartbeat or the 30-second limit also ends the hold. The pendant never restarts
  automatically. Lift your finger for at least 35 ms before pressing again.
  Check the reason above the direction buttons or on the dashboard after a disconnect.
  “Stop unconfirmed!” means the pendant could not verify the stop request. Keep clear
  and check the robot before continuing. During Jog the middle column shows the
  latest coordinates or joint angles reported by Elbot. A dash means the reading
  is missing or at least 350 ms old. Releasing requests a stop immediately. The
  pendant waits for the reply before accepting a new hold.
- Teach replaces P1 or P2 in the active project. Review all six values. I/O addresses
  controller T0 D1 (OUT2) only. Read M12 first if the bank mode is unknown. Check wiring
  and secure the load before either output change. Output values are command acknowledgments.
  Both actions require a separate confirmation with BOOT held. Check Remote after an
  uncertain result. The pendant never retries a write.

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
