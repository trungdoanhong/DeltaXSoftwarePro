"""Owner-operated offline USB utility for the Waveshare ESP32-S3 Touch LCD 1.83."""
import hashlib
import io
import os
from pathlib import Path
import sys
import time
from types import SimpleNamespace

from esptool import cmds
from serial.tools import list_ports

SIZE = 16 * 1024 * 1024
BUNDLE = Path(__file__).resolve().parent
ARCHIVE = Path.home() / "Library" / "Application Support" / "Elbot Pendant" / "Backups"


def check(ok, explanation):
    if not ok:
        raise RuntimeError(explanation)


def select(ports):
    candidates = [p.device for p in ports if (p.vid, p.pid) == (0x303A, 0x1001)
                  and p.device.startswith("/dev/cu.usbmodem")]
    check(len(candidates) == 1,
          "Connect exactly one native ESP USB JTAG device. Use a data cable and close serial monitors.")
    return candidates[0]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def backup(esp, path):
    check(not path.exists(), f"Backup already exists. Keep it safe: {path}")
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    print("Reading 16 MiB locally. Keep the cable attached. Do not share this file.")
    data = esp.read_flash(0, SIZE)
    check(len(data) == SIZE and data[:1] == b"\xe9", "Unexpected flash image. No writes.")
    check(hashlib.md5(data).hexdigest() == esp.flash_md5sum(0, SIZE), "Backup verification failed.")
    staging = path.with_suffix(".partial")
    with staging.open("wb") as output:
        output.write(data)
        output.flush()
        os.fsync(output.fileno())
    checksum = hashlib.sha256(data).hexdigest()
    check(digest(staging) == checksum, "Backup on disk differs.")
    path.with_suffix(".sha256").write_text(checksum)
    staging.rename(path)
    print(f"Backup verified / Đã sao lưu và kiểm tra\n{path}")


def install(esp, path, restore):
    check(path.is_file() and path.stat().st_size == SIZE and path.with_suffix(".sha256").is_file(),
          "No full backup for this chip. Run 1-Backup first.")
    check(digest(path) == path.with_suffix(".sha256").read_text().strip(), "Backup has changed.")
    image = path if restore else BUNDLE / "Elbot-Pendant.bin"
    if not restore:
        check(digest(image) == image.with_suffix(".sha256").read_text().strip(), "Firmware has changed.")
        check(0x10000 < image.stat().st_size < SIZE, "Unexpected firmware length.")
    print("Restoring original flash / Khôi phục bản gốc" if restore else
          "Replacing firmware / Thay firmware trên Waveshare")
    with image.open("rb") as f:
        options = SimpleNamespace(force=False, compress=True, no_compress=False, no_stub=False,
                                  addr_filename=[(0, f)], encrypt=False, encrypt_files=None,
                                  ignore_flash_encryption_efuse_setting=False, erase_all=False,
                                  flash_mode="keep", flash_size="keep", flash_freq="keep")
        cmds.write_flash(esp, options)
    check(esp.flash_md5sum(0, image.stat().st_size) == hashlib.md5(image.read_bytes()).hexdigest(),
          "Write verification failed. Keep backup and reconnect in download mode.")
    print("Verified / Đã kiểm tra dữ liệu trên bo.")


def update(esp, path):
    # Require the original local backup for this chip, but never write the NVS
    # partition, bootloader or partition table during an application update.
    check(path.is_file() and path.stat().st_size == SIZE and path.with_suffix(".sha256").is_file(),
          "No full backup for this chip.")
    image = BUNDLE / "Elbot-Pendant.bin"
    check(digest(image) == image.with_suffix(".sha256").read_text().strip(), "Firmware has changed.")
    data = image.read_bytes()
    start = 0x10000
    app = data[start:]
    check(app[:1] == b"\xe9" and 0 < len(app) <= 0x177000, "Unexpected application.")
    table = data[0x8000:0x8C00]
    check(esp.flash_md5sum(0x8000, len(table)) == hashlib.md5(table).hexdigest(),
          "Different partition layout. No write.")
    target = hashlib.md5(app).hexdigest()
    if esp.flash_md5sum(start, len(app)) == target:
        print("Already installed.")
        return
    old_size, old_md5 = (BUNDLE / "previous-app.txt").read_text().split()
    check(0 < int(old_size) <= 0x177000 and esp.flash_md5sum(start, int(old_size)) == old_md5,
          "Previous application does not match this update. No write.")
    with io.BytesIO(app) as f:
        f.name = "Elbot-Pendant-app.bin"
        options = SimpleNamespace(force=False, compress=True, no_compress=False, no_stub=False,
                                  addr_filename=[(start, f)], encrypt=False, encrypt_files=None,
                                  ignore_flash_encryption_efuse_setting=False, erase_all=False,
                                  flash_mode="keep", flash_size="keep", flash_freq="keep")
        cmds.write_flash(esp, options)
    check(esp.flash_md5sum(start, len(app)) == target, "Application verification failed.")
    print("Verified application. Wi-Fi and pairing storage preserved.")


def main(mode):
    os.umask(0o077)
    check(mode in ("backup", "install", "restore", "update"), "Unknown action")
    port = select(list_ports.comports())
    print(f"USB: {port}  •  Waveshare ESP32-S3-Touch-LCD-1.83 only")
    print("Confirm the board label. This action resets the board. Do not select a robot controller.")
    print("Kiểm tra đúng bo Waveshare 1.83. Thao tác này sẽ khởi động lại bo.")
    if mode != "backup":
        print("Writes flash / Sẽ thay phần mềm đang có trên bo.")
    if input(f"Type / Gõ {mode.upper()} > ").strip() != mode.upper():
        return
    check(select(list_ports.comports()) == port, "USB selection changed.")
    rom = cmds.detect_chip(port)
    check(rom.CHIP_NAME == "ESP32-S3" and not rom.secure_download_mode,
          "Expected an ESP32-S3 with ordinary download mode.")
    check(not rom.get_secure_boot_enabled() and not rom.get_flash_encryption_enabled(),
          "Protected device. No changes made.")
    identity = bytes(rom.read_mac()).hex()
    esp = rom.run_stub()
    check(cmds.detect_flash_size(esp) == "16MB", "Expected 16 MB flash.")
    esp.flash_set_parameters(SIZE)
    path = ARCHIVE / (identity + ".bin")
    if mode == "backup":
        backup(esp, path)
    elif mode == "update":
        update(esp, path)
    else:
        install(esp, path, mode == "restore")
    esp.hard_reset()
    if mode in ("install", "update"):
        check_startup(esp._port)


def check_startup(port):
    # Stay on the same validated USB handle. Only report fixed firmware markers.
    output = b""
    deadline = time.monotonic() + 14
    try:
        port.timeout = 0.25
        while time.monotonic() < deadline:
            output = output[-4096:] + port.read(512)
            if b"DX_PENDANT_UI_READY" in output and (b"DX_WIFI_SCAN_OK_" in output or b"DX_PENDANT_JOG_GRANTED" in output):
                break
    except OSError:
        pass  # Some USB drivers re-enumerate on a hardware reset.
    print("UI ready" if b"DX_PENDANT_UI_READY" in output else "Check the display for startup.")
    if b"DX_PENDANT_PROGRAMS_GRANTED" in output:
        print("Orange Pi confirmed the program control grant.")
    if b"DX_PENDANT_TEACH_GRANTED" in output:
        print("Orange Pi confirmed the Teach grant.")
    if b"DX_PENDANT_LINK_GRANTED" in output:
        print("Orange Pi confirmed the Elbot connection grant.")
    if b"DX_PENDANT_MOTORS_GRANTED" in output:
        print("Orange Pi confirmed the motor control grant.")
    if b"DX_PENDANT_IO_GRANTED" in output:
        print("Orange Pi confirmed the digital output grant.")
    if b"DX_PENDANT_JOG_GRANTED" in output:
        print("Orange Pi confirmed the Jog grant.")
    elif b"DX_WIFI_SCAN_OK_NETWORKS" in output:
        print("Wi-Fi scan detected compatible networks.")
    elif b"DX_WIFI_SCAN_OK_EMPTY" in output:
        print("Wi-Fi scan complete. No compatible networks found.")
    else:
        print("Scan status unavailable over USB.")


if __name__ == "__main__":
    try:
        main(sys.argv[1])
    except Exception as problem:
        sys.exit(f"Stopped / Đã dừng. {problem}")
