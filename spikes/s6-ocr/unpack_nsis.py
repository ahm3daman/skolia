"""Unpack an NSIS installer (solid LZMA, Unicode) without running it: python -I unpack_nsis.py SETUP.exe DEST

Reads the archive only. A file goes where the script's last SetOutPath under $INSTDIR says.
"""
import lzma
import re
import struct
import sys
from pathlib import Path

setup, dest = Path(sys.argv[1]).read_bytes(), Path(sys.argv[2]).resolve()
at = setup.index(b"\xef\xbe\xad\xdeNullsoftInst") - 4
header_len = struct.unpack_from("<I", setup, at + 20)[0]
props = setup[at + 28 : at + 33]
assert props[0] == 0x5D, "not solid LZMA"
raw = lzma.LZMADecompressor(
    lzma.FORMAT_RAW,
    filters=[{"id": lzma.FILTER_LZMA1, "dict_size": struct.unpack("<I", props[1:])[0], "lc": 3, "lp": 0, "pb": 2}],
)
data = raw.decompress(setup[at + 33 :])
assert struct.unpack_from("<I", data)[0] == header_len
header, files = data[4 : 4 + header_len], data[4 + header_len :]

# flags, then eight blocks (pages, sections, entries, strings, ...). In a 64-bit stub the offset has 8 bytes.
wide = struct.unpack_from("<I", header, 8)[0] == 0
blocks = [struct.unpack_from("<QI" if wide else "<II", header, 4 + i * (12 if wide else 8)) for i in range(8)]
entries, strings, langs = blocks[2], blocks[3], blocks[4]


def text(offset: int) -> str:
    out, p = "", strings[0] + offset * 2
    while (c := struct.unpack_from("<H", header, p)[0]) != 0:
        p += 2
        if c in (1, 2, 3, 4):  # language string, shell folder, variable, escape
            value = struct.unpack_from("<H", header, p)[0]
            p += 2
            number = (value & 0x7F) | ((value & 0x7F00) >> 1)
            out += chr(value) if c == 4 else f"${{{ {1: 'lang', 2: 'shell', 3: 'var'}[c] }{number}}}"
        else:
            out += chr(c)
    return out


folder, count = "?", 0
for i in range(entries[1]):
    op, a, b, c, *_ = struct.unpack_from("<7i", header, entries[0] + i * 28)
    if op == 11 and b:  # SetOutPath
        folder = text(a)
    elif op == 20:  # File
        size = struct.unpack_from("<I", files, c)[0]
        assert not size & 0x80000000, "compressed one by one"
        # ${var21} is $INSTDIR.
        whole = (text(b) if text(b).startswith("${") else folder + "\\" + text(b)).replace("${var21}", "", 1)
        parts = [p for p in re.split(r"[\\/]+", whole) if p]
        if "${" in whole or any(p == ".." or ":" in p for p in parts):
            print("skipped", whole, size)
            continue
        target = dest.joinpath(*parts)
        assert target.resolve().is_relative_to(dest)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(files[c + 4 : c + 4 + size])
        count += 1
print(count, "files")
