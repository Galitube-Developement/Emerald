"""Android launcher icons that look like the Google Play icon.

Android 8 and later show an adaptive icon: a 108 dp foreground over a background, of which
only the middle 72 dp is visible, cut to the phone's shape. The icon from assets/ is scaled
to exactly that visible part, on the icon's own dark green, so the gem keeps the size it has
in the Play icon. Older Android gets the square icon with rounded corners and a round one.

Run from mobile/: python3 android/make-icons.py. build-apk.sh copies android/res into the
generated project after `tauri icon`.
"""
from pathlib import Path
from PIL import Image, ImageDraw

SRC = Path(__file__).resolve().parents[2] / "assets" / "emerald-512.png"
OUT = Path(__file__).resolve().parent / "res"
BACKGROUND = "#01190E"  # the icon's own background
DENSITIES = {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}

icon = Image.open(SRC).convert("RGBA")


def masked(size: int, round_: bool) -> Image.Image:
    # Drawn four times larger and scaled down for smooth edges.
    big = size * 4
    m = Image.new("L", (big, big), 0)
    d = ImageDraw.Draw(m)
    if round_:
        d.ellipse([0, 0, big - 1, big - 1], fill=255)
    else:
        d.rounded_rectangle([0, 0, big - 1, big - 1], radius=big // 5, fill=255)
    out = icon.resize((size, size), Image.LANCZOS)
    out.putalpha(m.resize((size, size), Image.LANCZOS))
    return out


for name, k in DENSITIES.items():
    d = OUT / f"mipmap-{name}"
    d.mkdir(parents=True, exist_ok=True)
    full, visible = round(108 * k), round(72 * k)
    fg = Image.new("RGBA", (full, full), BACKGROUND)
    fg.alpha_composite(icon.resize((visible, visible), Image.LANCZOS), ((full - visible) // 2,) * 2)
    fg.save(d / "ic_launcher_foreground.png")
    legacy = round(48 * k)
    masked(legacy, False).save(d / "ic_launcher.png")
    masked(legacy, True).save(d / "ic_launcher_round.png")

adaptive = OUT / "mipmap-anydpi-v26"
adaptive.mkdir(parents=True, exist_ok=True)
for name in ("ic_launcher", "ic_launcher_round"):
    (adaptive / f"{name}.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
        '  <background android:drawable="@color/ic_launcher_background"/>\n'
        '  <foreground android:drawable="@mipmap/ic_launcher_foreground"/>\n'
        "</adaptive-icon>\n"
    )

(OUT / "values").mkdir(parents=True, exist_ok=True)
(OUT / "values" / "ic_launcher_background.xml").write_text(
    '<?xml version="1.0" encoding="utf-8"?>\n<resources>\n'
    f'  <color name="ic_launcher_background">{BACKGROUND}</color>\n</resources>\n'
)
