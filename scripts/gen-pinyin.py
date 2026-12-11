"""Regenerate the bundled BMP Han pinyin table (requires pypinyin==0.55.0)."""

import json
import re
from importlib.metadata import version
from pathlib import Path

from pypinyin import Style, pinyin

if version("pypinyin") != "0.55.0":
    raise SystemExit("Use pypinyin==0.55.0 to regenerate the table")

rows = []
for code in range(0x4E00, 0xA000):
    readings, = pinyin(chr(code), style=Style.NORMAL, heteronym=True)
    rows.append("/".join(s for s in readings if re.fullmatch(r"[a-z]+", s)))

out = Path(__file__).resolve().parents[1] / "src" / "lib" / "pinyin-data.json"
out.write_text(json.dumps(" ".join(rows)) + "\n", encoding="utf-8", newline="\n")
