"""Regenerate the bundled TTF: pip install fonttools brotli uharfbuzz."""

from io import BytesIO
from pathlib import Path
import re

from fontTools import subset
from fontTools.pens.recordingPen import RecordingPen
from fontTools.ttLib import TTFont
import uharfbuzz as hb


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "tools/fonts/MaterialSymbolsRounded.woff2"
OUTPUT = ROOT / "public/fonts/MaterialSymbolsRounded.ttf"


def source_tokens():
    # Include literals in dynamic bindings, icon maps and CSS pseudo-elements.
    tokens = set()
    for path in (ROOT / "src").rglob("*"):
        if path.suffix in {".vue", ".ts", ".js", ".css", ".json"}:
            tokens.update(re.findall(r"[A-Za-z0-9_]+", path.read_text("utf-8")))
    return tokens


def trim_ligatures(font, tokens):
    # Subsetting by Unicode alone keeps every icon, since they share an alphabet.
    chars = {glyph: chr(cp) for cp, glyph in font.getBestCmap().items() if cp < 128}
    names = set()
    for extension in font["GSUB"].table.LookupList.Lookup[0].SubTable:
        ligatures = extension.ExtSubTable.ligatures
        for first, rules in list(ligatures.items()):
            keep = []
            for rule in rules:
                name = "".join(chars[g] for g in [first, *rule.Component])
                if name in tokens:
                    names.add(name)
                    keep.append(rule)
            if keep:
                ligatures[first] = keep
            else:
                del ligatures[first]
    return names


def shapes(data, names, fill):
    font = hb.Font(hb.Face(data))
    font.set_variations({"FILL": fill, "wght": 500, "opsz": 24})
    for name in names:
        buf = hb.Buffer()
        buf.add_str(name)
        buf.guess_segment_properties()
        hb.shape(font, buf)
        if len(buf.glyph_infos) != 1 or not buf.glyph_infos[0].codepoint:
            raise ValueError(f"Broken ligature: {name}")
        glyph = buf.glyph_infos[0].codepoint
        pen = RecordingPen()
        font.draw_glyph_with_pen(glyph, pen)
        yield font.get_glyph_h_advance(glyph), pen.value


def main():
    font = TTFont(SOURCE, recalcTimestamp=False)
    font.flavor = None
    original = BytesIO()
    font.save(original)
    names = sorted(trim_ligatures(font, source_tokens()))
    if not {"play_arrow", "pause", "favorite", "skip_next"} <= set(names):
        raise ValueError("Missing playback icons")
    subsetter = subset.Subsetter(options=subset.Options(layout_features=["*"]))
    subsetter.populate(unicodes=range(128))
    subsetter.subset(font)
    result = BytesIO()
    font.save(result)
    data = result.getvalue()
    for fill in (0, 1):
        before = shapes(original.getvalue(), names, fill)
        after = shapes(data, names, fill)
        for name, old, new in zip(names, before, after, strict=True):
            if old != new:
                raise ValueError(f"Changed icon: {name}, FILL={fill}")
    OUTPUT.write_bytes(data)
    print(f"Verified {len(names)} ligatures, outlined and filled; {len(data)} bytes")


if __name__ == "__main__":
    main()
