"""Generates the program icon and installer graphics for TidyFrame.

Run in the repo folder:  python packaging/make_graphics.py
Output: packaging/tidyframe.ico and packaging/wizard-*.bmp
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

P = Path(__file__).resolve().parent
BG_TOP, BG_BOT = (33, 36, 43), (16, 18, 22)
ACCENT, BLUE, AMBER = (32, 201, 172), (90, 160, 255), (240, 170, 60)
TEXT, MUTED = (230, 237, 243), (139, 152, 165)


def gradient(size, top, bot):
    w, h = size
    img = Image.new("RGB", size, top)
    d = ImageDraw.Draw(img)
    for y in range(h):
        t = y / max(1, h - 1)
        d.line([(0, y), (w, y)], fill=tuple(int(top[i] + (bot[i] - top[i]) * t) for i in range(3)))
    return img


def mark(img, x, y, s):
    """Logo mark: frame with corner brackets and three tidied-up tiles."""
    d = ImageDraw.Draw(img)
    w = max(2, s // 14)
    a = s // 3
    for (cx, cy, dx, dy) in [(x, y, 1, 1), (x + s, y, -1, 1), (x, y + s, 1, -1), (x + s, y + s, -1, -1)]:
        d.line([(cx, cy + dy * a), (cx, cy), (cx + dx * a, cy)], fill=ACCENT, width=w, joint="curve")
    g = s // 8
    t = (s - 2 * g - g) // 2
    x0, y0 = x + g + w, y + g + w
    t = (s - 2 * (g + w) - g) // 2
    d.rounded_rectangle([x0, y0, x0 + t, y0 + t], radius=g // 2, fill=ACCENT)
    d.rounded_rectangle([x0 + t + g, y0, x0 + 2 * t + g, y0 + t], radius=g // 2, fill=BLUE)
    d.rounded_rectangle([x0, y0 + t + g, x0 + t, y0 + 2 * t + g], radius=g // 2, fill=AMBER)
    d.rounded_rectangle([x0 + t + g, y0 + t + g, x0 + 2 * t + g, y0 + 2 * t + g], radius=g // 2, outline=MUTED, width=max(2, w // 2))


def icon(px):
    s = 1024
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    bg = gradient((s, s), BG_TOP, BG_BOT).convert("RGBA")
    m = Image.new("L", (s, s), 0)
    ImageDraw.Draw(m).rounded_rectangle([24, 24, s - 24, s - 24], radius=200, fill=255)
    img.paste(bg, (0, 0), m)
    mark(img, 230, 230, 564)
    return img.resize((px, px), Image.LANCZOS)


def font(sz, bold=True):
    for n in ("segoeuib.ttf" if bold else "segoeui.ttf", "arialbd.ttf" if bold else "arial.ttf"):
        try:
            return ImageFont.truetype(n, sz)
        except OSError:
            pass
    return ImageFont.load_default()


def large(scale):
    w, h = 164 * scale, 314 * scale
    img = gradient((w, h), BG_TOP, BG_BOT)
    mark(img, 32 * scale, 40 * scale, 100 * scale)
    d = ImageDraw.Draw(img)
    d.text((w // 2, 175 * scale), "TidyFrame", font=font(22 * scale), fill=TEXT, anchor="mm")
    d.text((w // 2, 200 * scale), "Fotos sortieren", font=font(12 * scale, False), fill=MUTED, anchor="mm")
    d.text((w // 2, 217 * scale), "Sort your photos", font=font(12 * scale, False), fill=MUTED, anchor="mm")
    d.rectangle([0, h - 6 * scale, w, h], fill=ACCENT)
    return img


def small(scale):
    w, h = 55 * scale, 58 * scale
    img = Image.new("RGB", (w, h), BG_BOT)
    mark(img, 9 * scale, 9 * scale, 37 * scale)
    return img


if __name__ == "__main__":
    ico = icon(256)
    ico.save(P / "tidyframe.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    for sc, tag in ((1, "100"), (2, "200")):
        large(sc).save(P / f"wizard-large-{tag}.bmp")
        small(sc).save(P / f"wizard-small-{tag}.bmp")
    print("done")
