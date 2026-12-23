"""Generate the pendant's bilingual labels and a small LVGL glyph subset at build time."""
import json
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

source, font, output = map(Path, sys.argv[1:])
labels = json.loads(source.read_text())
keys = list(labels["en"])
assert keys == list(labels["vi"])
alphabet = sorted(set("".join(map(chr, range(32, 127))) + "°—" +
                      "".join(text for lang in labels.values() for text in lang.values())))
face = ImageFont.truetype(str(font), 15)
bitmap, desc = [], ["{0}"]
for char in alphabet:
    left, top, right, bottom = face.getbbox(char, anchor="ls")
    w, h = right - left, bottom - top
    advance = round(face.getlength(char)*16)
    desc.append(f"{{.bitmap_index={len(bitmap)}, .adv_w={advance}, .box_w={w}, .box_h={h}, .ofs_x={left}, .ofs_y={-bottom}}}")
    if w*h:
        img = Image.new("L", (w, h))
        ImageDraw.Draw(img).text((-left,-top), char, anchor="ls", font=face, fill=255)
        values = list(img.tobytes()) + [0]
        bitmap.extend((values[i] & 240) | (values[i+1] >> 4) for i in range(0,w*h,2))

with output.open("w") as f:
    def emit(s):
        print(s, file=f)
    emit("// DejaVu Sans subset. See the bundled DejaVu license.")
    emit("enum {" + ",".join("L_"+key for key in keys) + "};")
    emit("static const char *const words[2][%d] = {" % len(keys))
    for lang in ("en","vi"):
        emit("{" + ",".join(json.dumps(labels[lang][k],ensure_ascii=False) for k in keys) + "},")
    emit("};")
    emit("static const uint8_t bits[]={" + ",".join(map(str,bitmap)) + "};")
    emit("static const lv_font_fmt_txt_glyph_dsc_t glyphs[]={" + ",\n".join(desc) + "};")
    emit("static const uint16_t codes[]={" + ",".join(str(ord(c)-32) for c in alphabet) + "};")
    emit("""static const lv_font_fmt_txt_cmap_t cmap = {
    .range_start=32, .range_length=%d, .glyph_id_start=1, .unicode_list=codes,
    .list_length=%d, .type=LV_FONT_FMT_TXT_CMAP_SPARSE_TINY };
static const lv_font_fmt_txt_dsc_t faces = {
    .glyph_bitmap=bits, .glyph_dsc=glyphs, .cmaps=&cmap, .cmap_num=1, .bpp=4 };
static const lv_font_t ui_font = {
    .get_glyph_dsc=lv_font_get_glyph_dsc_fmt_txt, .get_glyph_bitmap=lv_font_get_bitmap_fmt_txt,
    .line_height=21, .base_line=5, .dsc=&faces, .fallback=&lv_font_montserrat_14 };
""" % (ord(alphabet[-1])-31, len(alphabet)))
