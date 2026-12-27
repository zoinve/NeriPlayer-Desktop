"""Wayland live backdrop regression. Run beside the ARM64 probe."""
import os
from pathlib import Path
import subprocess
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageEnhance, ImageStat

runtime = Path("/run/user") / str(os.getuid())
os.environ.update(XDG_RUNTIME_DIR=str(runtime),
                  WAYLAND_DISPLAY=next(p.name for p in runtime.glob("wayland-*") if p.is_socket()))


def frame(name):
    dest = Path("gpui-reference.png")
    before = dest.stat().st_mtime_ns if dest.exists() else None
    run = subprocess.run(["./probe", "--reference"], timeout=10, capture_output=True,
                         env=dict(os.environ, NERI_GLASS_SCENE=name))
    assert run.returncode == 0 and b"GPU error" not in run.stderr, run.stderr
    assert dest.stat().st_mtime_ns != before
    return Image.open(dest).convert("RGB")


def difference(a, b):
    return sum(ImageStat.Stat(ImageChops.difference(a, b)).mean) / 3


sheet = Image.new("RGB", (960, 4*260))
for i, scene in enumerate(("dynamic", "scroll")):
    frames = []
    for j, instant in enumerate(("1", "2")):
        src = frame(scene + instant)
        out = frame(scene + "-glass" + instant)
        x, y = src.width//2, src.height//2
        # Fullscreen reference uses 1536 × 960 logical pixels at 5/3 scale.
        scale = src.width/1536
        w, h = round(100*scale), round(128*scale)
        box = x-w+30, y-h+30, x+w-30, y+h-30
        ref = ImageEnhance.Color(src.filter(ImageFilter.GaussianBlur(24*scale))).enhance(1.4)
        frames.append(out.crop(box))
        raw = difference(src.crop(box), out.crop(box))
        err = difference(ref.crop(box), out.crop(box))
        outside = difference(src.crop((0, 0, x-w-10, y*2)), out.crop((0, 0, x-w-10, y*2)))
        print(scene, instant, src.size, "raw/gaussian/outside", *(round(v, 3) for v in (raw, err, outside)), flush=True)
        for col, image in enumerate((src, out, ref)):
            sheet.paste(image.crop((x-320, y-260, x+320, y+260)).resize((320,260)), (col*320,(2*i+j)*260))
        sheet.save("glass-review.png")
        assert outside < .1 and err < 5 and raw > .3
        stacked = frame(scene + "-glass-stack" + instant)
        # The upper layer must see both the lower glass and the new green band.
        # A white foreground marker must stay sharp and the lower-only region intact.
        band = out.copy()
        ImageDraw.Draw(band).rectangle((x-133,y-40,x+132,y+39), fill="#42d9a2")
        upper = ImageEnhance.Color(band.filter(ImageFilter.GaussianBlur(12*scale))).enhance(1.1)
        strip = (x-80,y+10,x+80,y+130)
        residual = difference(upper.crop(strip),stacked.crop(strip))
        lower_only = (x-157,y-150,x-140,y+150)
        unchanged = difference(out.crop(lower_only),stacked.crop(lower_only))
        print("stack error / lower-only change",round(residual,3),round(unchanged,3),flush=True)
        stacked.crop((x-260,y-260,x+260,y+260)).save(f"stack-{scene}{instant}.png")
        assert residual < 5 and unchanged < .1
        assert min(stacked.getpixel((x,y))) >= 250
        assert difference(stacked.crop(strip),band.crop(strip)) > 5
    delta = difference(*frames)
    assert delta > .5
    print("PASS", scene, "live change", round(delta, 3))
