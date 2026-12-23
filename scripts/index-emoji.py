"""Recreate the offline color-emoji lookup table with fonttools and uharfbuzz.

Run from the repository root. The font is never rewritten. Every keyboard
sequence must shape to one bitmap or the update fails without changing the index.
"""
from hashlib import sha256
import json
from pathlib import Path
import re
import struct

from fontTools.ttLib import TTFont
import uharfbuzz as hb

assets = Path("crates/gui/assets")
path = assets / "fonts/noto-emoji/NotoColorEmoji.ttf"
font = path.read_bytes()
if sha256(font).hexdigest() != "15671215ab769fdc7162a045d56fd7d7e477c51b04e6b3c761d914d8fdd6cc44":
    raise ValueError("Verify a new font revision and update its source and license first")

face = hb.Font(hb.Face(font))
tt = TTFont(path)
strike = tt["CBDT"].strikeData[0]
offsets = {}
for m in re.finditer(b"\x89PNG\r\n\x1a\n", font):
    offsets.setdefault(font[m.start():m.start()+50], []).append(m.start())

table = bytearray()
for item in json.loads((assets / "emoji.json").read_text(encoding="utf8")):
    buf = hb.Buffer()
    buf.add_str(item["emoji"])
    buf.guess_segment_properties()
    hb.shape(face, buf)
    names = [tt.getGlyphName(info.codepoint) for info in buf.glyph_infos]
    glyphs = [strike[name] for name in names if name in strike]
    if len(glyphs) != 1:
        raise ValueError(item["name"])
    png = glyphs[0].imageData
    pos = next(n for n in offsets[png[:50]] if font.startswith(png, n))
    table += struct.pack("<II", pos, len(png))
path.with_suffix(".idx").write_bytes(table)
