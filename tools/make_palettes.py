#!/usr/bin/env python3
"""生成 crates/session/src/commands/palette_table.rs：21 个色系各 4 种深浅的原创配色。

颜色全部由下面的色相和浓淡在 OKLCH 空间算出来，没有参照任何别的软件的配色文件。
对比度不够就只调明度，直到正文对底色和主分支不低于 7、连线对底色不低于 3。
用法：python3 -I tools/make_palettes.py > crates/session/src/commands/palette_table.rs
"""
import math

# (英文 ID, 中文名, 色相, 浓淡)
FAMILIES = [
    ("garnet", "石榴", 10, 1.0), ("coral", "珊瑚", 33, 1.0), ("pumpkin", "南瓜", 52, 1.0),
    ("amber", "琥珀", 74, 1.0), ("sunflower", "向日葵", 95, 1.0), ("olive", "橄榄", 112, 0.75),
    ("matcha", "抹茶", 127, 0.8), ("bamboo", "竹林", 145, 1.0), ("jade", "翡翠", 162, 1.0),
    ("mint", "薄荷", 178, 0.8), ("peacock", "孔雀", 197, 1.0), ("lake", "湖水", 218, 0.9),
    ("navy", "海军", 245, 1.0), ("indigo", "靛蓝", 268, 1.0), ("iris", "鸢尾", 286, 0.95),
    ("grape", "葡萄", 304, 1.0), ("wisteria", "紫藤", 322, 0.75), ("rose", "玫瑰", 345, 1.0),
    ("coffee", "咖啡", 58, 0.38), ("slate", "石板", 250, 0.3), ("graphite", "石墨", 90, 0.0),
]
TONES = [("white", "白底"), ("tint", "浅底"), ("vivid", "浓彩"), ("dark", "深底")]


def linear(l, c, h):
    a, b = c * math.cos(math.radians(h)), c * math.sin(math.radians(h))
    x = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3
    y = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3
    z = (l - 0.0894841775 * a - 1.2914855480 * b) ** 3
    return (4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z,
            -1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z,
            -0.0041960863 * x - 0.7034186147 * y + 1.7076147010 * z)


def rgb(l, c, h):
    """超出屏幕色域时只降浓度，不动色相和明度。"""
    while c > 0 and not all(-1e-4 <= v <= 1.0001 for v in linear(l, c, h)):
        c -= 0.002
    out = []
    for v in linear(l, max(c, 0), h):
        v = min(max(v, 0), 1)
        out.append(round(255 * (12.92 * v if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055)))
    return tuple(out)


def light(p):
    f = lambda v: v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
    r, g, b = (f(v / 255) for v in p)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    a, b = sorted((light(a), light(b)), reverse=True)
    return (a + 0.05) / (b + 0.05)


def against(others, least, l, c, h, step):
    while not all(contrast(rgb(l, c, h), o) >= least for o in others):
        l += step
        assert 0 < l < 1
    return rgb(l, c, h)


def palette(h, k, tone, side):
    dark = tone == "dark"
    if tone == "white":
        paper, main, ink, turns = rgb(1, 0, 0), rgb(.945, .035 * k, h), (.30, .075 * k), (0, 40, 170, -55)
    elif tone == "tint":
        paper, main, ink, turns = rgb(.955, .005 + .015 * k, h), rgb(.885, .01 + .055 * k, h), (.33, .085 * k), (0, 85, 225, 285)
    elif tone == "vivid":
        paper, main, ink, turns = rgb(.985, .008 * k, h), rgb(.83, .125 * k, h), (.27, .10 * k), (0, 130, 230, 60)
    else:
        paper, main, ink, turns = rgb(.21, .028 * k, h), rgb(.34, .06 * k, h), (.93, .03 * k), (0, 60, 160, 280)
    step = .005 if dark else -.005
    ink = against((paper, main), 7.3, *ink, h, step)
    # 相邻色系的配角颜色往相反方向取，挨着的两套才一眼分得开。
    lines = []
    for i, turn in enumerate(turns):
        c = .05 + .10 * k if turn == 0 else .065 + .06 * k
        level = (.76, .82, .72, .79)[i] if dark else (.55, .50, .58, .46)[i]
        # 石墨的主线就是灰的，其余几根带一点颜色才分得开。
        lines.append(against((paper,), 3.2, level, 0 if k == 0 and i == 0 else c, h + side * turn, step))
    return paper, ink, main, lines


text = lambda p: "#%02x%02x%02x" % p
print("//! 由 tools/make_palettes.py 生成，不要手改。颜色都是按色相算出来的，来源见那个脚本。")
print("use super::palette::Palette;\n")
print("pub(super) const GENERATED: &[Palette; %d] = &[" % (len(FAMILIES) * len(TONES)))
for tone, label in TONES:
    for i, (name, title, h, k) in enumerate(FAMILIES):
        paper, ink, main, lines = palette(h, k, tone, 1 if i % 2 else -1)
        print("    Palette {")
        for key, value in [("id", f"{name}-{tone}"), ("name", f"{title}·{label}"), ("paper", text(paper)),
                           ("ink", text(ink)), ("main", text(main)), ("lines", " ".join(map(text, lines)))]:
            print(f'        {key}: "{value}",')
        print("    },")
print("];")
