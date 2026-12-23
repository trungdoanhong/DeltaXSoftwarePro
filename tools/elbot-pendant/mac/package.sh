#!/bin/sh
# Assemble an offline installer. This script never connects to USB.
set -eu
build=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
cp "$(dirname "$0")/board_tool.py" "$out/"
cp "$LVGL_DIR/scripts/built_in_font/font_license/DejaVuSans/LICENSE" "$out/DejaVu-LICENSE.txt"
cp "$LVGL_DIR/LICENCE.txt" "$out/LVGL-LICENSE.txt"
cp "$(dirname "$0")/../README.md" "$out/"
cd "$build"
python -m esptool --chip esp32s3 merge_bin -o "$out/next.bin" @flash_args
if [ -f "$out/Elbot-Pendant.bin" ] && ! cmp -s "$out/Elbot-Pendant.bin" "$out/next.bin"; then
    python - "$out" <<'PY'
import hashlib, pathlib, sys
folder = pathlib.Path(sys.argv[1])
previous = (folder / "Elbot-Pendant.bin").read_bytes()
assert hashlib.sha256(previous).hexdigest() == (folder / "Elbot-Pendant.sha256").read_text().strip()
app = previous[0x10000:]
(folder / "previous-app.txt").write_text(f"{len(app)} {hashlib.md5(app).hexdigest()}\n")
PY
fi
mv "$out/next.bin" "$out/Elbot-Pendant.bin"
cd "$out"
shasum -a 256 Elbot-Pendant.bin | cut -d ' ' -f1 >Elbot-Pendant.sha256
set -- 1-Backup:backup 2-Install:install 3-Restore:restore
if [ -f previous-app.txt ]; then set -- "$@" 4-Update:update; fi
for item in "$@"; do
    file="${item%:*}.command"
    cat >"$file" <<'LAUNCHER'
#!/bin/zsh
set -eu
cd -- "${0:A:h}"
python_bin="$HOME/.espressif/python_env/idf5.5_py3.9_env/bin/python"
if [[ ! -x "$python_bin" ]]; then
  echo 'ESP-IDF 5.5 Python environment missing'
  exit 1
fi
LAUNCHER
    echo 'exec "$python_bin" -I -B ./board_tool.py' "${item#*:}" >>"$file"
    chmod 755 "$file"
done
