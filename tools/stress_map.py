"""生成指定主题数的多级分支中文压力测试文件，不覆盖已有文件。"""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import argparse
import json


def topic(number):
    return {"id": f"stress-{number}", "title": f"测试主题 {number:05} · 跨版本交付"}


def generate(path, total=10111):
    if not 1 <= total <= 1000000:
        raise ValueError("主题数需要在 1 到 1000000 之间")
    root = topic(0)
    level = [root]
    count = 1
    while count < total:
        width, extra = divmod(min(total - count, 10 * len(level)), len(level))
        children = []
        for i, parent in enumerate(level):
            size = width + (i < extra)
            if not size:
                break
            group = [topic(j) for j in range(count, count + size)]
            parent["children"] = {"attached": group}
            children.extend(group)
            count += size
        level = children
    with ZipFile(path, "x", compression=ZIP_DEFLATED) as z:
        sheet = {"id": "benchmark", "title": f"{total} 主题测试", "rootTopic": root}
        z.writestr("content.json", json.dumps([sheet], ensure_ascii=False))
        z.writestr("metadata.json", "{}")
        z.writestr("manifest.json", json.dumps({"file-entries": {"content.json": {}, "metadata.json": {}}}))
    print(f"{path} 共 {count} 个主题")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    parser.add_argument("--topics", type=int, default=10111)
    args = parser.parse_args()
    generate(args.path, args.topics)
