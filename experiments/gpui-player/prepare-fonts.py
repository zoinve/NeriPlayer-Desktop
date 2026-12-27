"""Decode the application's fonts and shape the fixture UI at 2x, off the render thread."""
from pathlib import Path
import io
import sys
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
import uharfbuzz as hb
from PIL import Image, ImageDraw, ImageFont

out = Path(sys.argv[1])
out.mkdir(exist_ok=True, parents=True)
fonts = Path("../../public/fonts")
for weight in ("Bold", "Semibold", "Medium", "Regular"):
    font = TTFont(fonts / f"MiSans-{weight}.woff2")
    font.flavor = None
    font.save(out / f"{weight}.ttf")

def draw(name, text, face, size, color="white"):
    font = ImageFont.truetype(face, round(size * 2))
    x, y, r, b = font.getbbox(text)
    im = Image.new("RGBA", (r-x+4, b-y+4))
    ImageDraw.Draw(im).text((2-x, 2-y), text, fill=color, font=font,
                            stroke_width=1 if name=="title" else 0)
    if name=="title":
        im=im.resize((320,im.height),Image.Resampling.LANCZOS)
    if name=="header":
        im=im.resize((108,im.height),Image.Resampling.LANCZOS)
    im.save(out / f"{name}.png")

for name, text, weight, size in [
    ("title", "Rendering Test", "Semibold", 22), ("artist", "NeriPlayer", "Regular", 14),
    ("header", "正在播放", "Medium", 12), ("album", "M1", "Medium", 13.5),
    ("local", "本地", "Medium", 12)
]:
    draw(name, text, out / f"{weight}.ttf", size)

path = fonts / "MaterialSymbolsRounded.ttf"
# GPUI text shaping can split icon ligatures. Give the native chrome a stable PUA map.
chrome = """home music_note explore dns download library_music queue_music favorite history
bar_chart playlist_play settings skip_previous skip_next play_arrow pause repeat repeat_one
shuffle volume_up volume_off playlist_add add_to_queue remove add arrow_upward delete
search cloud folder open_in_new expand_less lyrics picture_in_picture_alt
menu expand_more group folder_open refresh tune notifications chevron_right chevron_left
checklist queue_play_next content_copy copy_all open_in_full link bolt visibility visibility_off dashboard_customize
keyboard public play_pause replay_5 forward_5 replay_30 forward_30 volume_down subtitles undo
palette contrast format_color_fill format_size display_settings font_download wallpaper colorize
select_all deselect flip check_circle radio_button_unchecked close check schedule
edit folder_delete music_off sort bookmark_remove person_remove album account_circle
drag_handle more_vert my_location""".split()
native = TTFont(path)
shape = hb.Font(hb.Face(path.read_bytes()))
for i, name in enumerate(chrome):
    buf = hb.Buffer()
    buf.add_str(name)
    buf.guess_segment_properties()
    hb.shape(shape, buf)
    glyph, = buf.glyph_infos
    assert glyph.codepoint, name
    for table in native["cmap"].tables:
        if table.isUnicode():
            table.cmap[0xe000+i] = native.getGlyphName(glyph.codepoint)
instantiateVariableFont(native, {a.axisTag: a.defaultValue for a in native["fvar"].axes}).save(out / "Chrome.ttf")
for fill, icons in enumerate([
    dict(keyboard_arrow_down=28, more_vert=28, folder=14, shuffle=24, repeat=24,
         favorite=20, queue_music=20, timer=20, volume_up=20, tune=20, playlist_add=20),
    dict(skip_previous=30, pause=28, skip_next=30)
]):
    tt = TTFont(path)
    axes = {a.axisTag: a.defaultValue for a in tt["fvar"].axes}
    axes["FILL"] = fill
    face = hb.Font(hb.Face(path.read_bytes()))
    face.set_variations(axes)
    for i, name in enumerate(icons):
        buf = hb.Buffer()
        buf.add_str(name)
        buf.guess_segment_properties()
        hb.shape(face, buf)
        glyph, = buf.glyph_infos
        assert glyph.codepoint
        for table in tt["cmap"].tables:
            if table.isUnicode():
                table.cmap[0xe000+i] = tt.getGlyphName(glyph.codepoint)
    data = io.BytesIO()
    instantiateVariableFont(tt, axes).save(data)
    for i, (name, size) in enumerate(icons.items()):
        draw(name, chr(0xe000+i), io.BytesIO(data.getvalue()), size,
             "#141218" if name == "pause" else "white")
