"""Generates the Portyoshka app icon (1024x1024 PNG) used by `tauri icon`.

The mark is the "layers" glyph from the app header: a paper-white diamond over
two blue chevrons on the graphite app background.
"""

from PIL import Image, ImageDraw

SIZE = 1024
SCALE = 4  # supersample for smooth edges
S = SIZE * SCALE

BG_TOP = (16, 17, 22)
BG_BOTTOM = (27, 31, 39)
INK = (236, 238, 242)
BLUE_LIGHT = (125, 151, 242)
BLUE = (61, 104, 232)


def lerp(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def main() -> None:
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

    # Rounded graphite square with a vertical gradient.
    bg = Image.new("RGBA", (S, S))
    bg_px = bg.load()
    for y in range(S):
        color = lerp(BG_TOP, BG_BOTTOM, y / (S - 1))
        for x in range(S):
            bg_px[x, y] = (*color, 255)
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, S - 1, S - 1), radius=190 * SCALE, fill=255)
    img.paste(bg, (0, 0), mask)

    draw = ImageDraw.Draw(img)
    stroke = 52 * SCALE
    half_w = 280 * SCALE
    cx = S // 2

    def cap(points):
        for x, y in points:
            r = stroke // 2
            draw.ellipse((x - r, y - r, x + r, y + r), fill=current[1])

    # Top diamond (outline only).
    top = 220 * SCALE
    mid = top + 160 * SCALE
    bottom = mid + 160 * SCALE
    diamond = [(cx, top), (cx + half_w, mid), (cx, bottom), (cx - half_w, mid), (cx, top)]
    current = (None, INK)
    draw.line(diamond, fill=INK, width=stroke, joint="curve")
    cap(diamond[1:4])

    # Two chevrons below it.
    for offset, color in ((0, BLUE_LIGHT), (120 * SCALE, BLUE)):
        y = bottom + offset
        points = [(cx - half_w, y), (cx, y + 130 * SCALE), (cx + half_w, y)]
        current = (None, color)
        draw.line(points, fill=color, width=stroke, joint="curve")
        cap(points)

    img = img.resize((SIZE, SIZE), Image.LANCZOS)
    img.save("src-tauri/app-icon.png")
    print("wrote src-tauri/app-icon.png")


if __name__ == "__main__":
    main()
