"""生成带大量图片的压力测试文件：每个主题都带一张图，图片是不重复的 JPEG。不覆盖已有文件。

用法：python3 tools/stress_images.py --topics 2000 --images 500 --size 1600 输出.xmind
图片是程序画的渐变色块加噪点，模拟照片的解码成本；不含任何真实内容。
"""
from pathlib import Path
from zipfile import ZipFile, ZIP_STORED, ZIP_DEFLATED
import argparse
import io
import json
import random

from PIL import Image, ImageDraw


def picture(index, side):
    rng = random.Random(index)
    w, h = side, side * 3 // 4
    im = Image.new("RGB", (w, h))
    draw = ImageDraw.Draw(im)
    a = [rng.randrange(256) for _ in range(3)]
    b = [rng.randrange(256) for _ in range(3)]
    for y in range(0, h, 4):
        t = y / h
        draw.rectangle([0, y, w, y + 4], fill=tuple(int(a[i] * (1 - t) + b[i] * t) for i in range(3)))
    for _ in range(40):
        x, y = rng.randrange(w), rng.randrange(h)
        r = rng.randrange(10, side // 6)
        draw.ellipse([x - r, y - r, x + r, y + r], fill=tuple(rng.randrange(256) for _ in range(3)))
    # 噪点让 JPEG 压不小，接近照片的体积和解码时间。
    noise = Image.effect_noise((w, h), 40).convert("RGB")
    im = Image.blend(im, noise, 0.15)
    out = io.BytesIO()
    im.save(out, "JPEG", quality=85)
    return out.getvalue()


def generate(path, topics, images, side):
    if not 1 <= images <= topics <= 200000:
        raise ValueError("需要 1 ≤ 图片数 ≤ 主题数 ≤ 200000")
    names = [f"stress-image-{i:05}.jpg" for i in range(images)]
    root = {"id": "img-0", "title": f"{topics} 个带图主题", "children": {"attached": []}}
    branch = None
    for n in range(1, topics + 1):
        if (n - 1) % 100 == 0:
            branch = {"id": f"img-branch-{n // 100}", "title": f"分组 {n // 100}", "children": {"attached": []}}
            root["children"]["attached"].append(branch)
        branch["children"]["attached"].append({
            "id": f"img-{n}",
            "title": f"带图主题 {n:05}",
            "image": {"src": "xap:resources/" + names[n % images], "width": 160, "height": 120},
        })
    entries = {"content.json": {}, "metadata.json": {}}
    with ZipFile(path, "x") as z:
        sheet = {"id": "image-benchmark", "title": "图片压力测试", "rootTopic": root}
        z.writestr("content.json", json.dumps([sheet], ensure_ascii=False), compress_type=ZIP_DEFLATED)
        z.writestr("metadata.json", "{}")
        for i, name in enumerate(names):
            z.writestr("resources/" + name, picture(i, side), compress_type=ZIP_STORED)
            entries["resources/" + name] = {}
        z.writestr("manifest.json", json.dumps({"file-entries": entries}))
    print(f"{path} 共 {topics + 1 + (topics + 99) // 100} 个主题，{images} 张不同的图")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--topics", type=int, default=2000)
    parser.add_argument("--images", type=int, default=500)
    parser.add_argument("--size", type=int, default=1600, help="图片长边像素")
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    generate(args.path, args.topics, args.images, args.size)
