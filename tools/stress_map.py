"""生成有 10,111 个主题的四级分支中文压力测试文件，不覆盖已有文件。"""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import argparse
import json


def topic(number):
    return {"id": f"stress-{number}", "title": f"测试主题 {number:05} · 跨版本交付"}


def generate(path):
    root = topic(0)
    level = [root]
    count = 1
    for width in (10, 10, 10, 9):
        children = []
        for parent in level:
            group = [topic(i) for i in range(count, count + width)]
            parent["children"] = {"attached": group}
            children.extend(group)
            count += width
        level = children
    with ZipFile(path, "x", compression=ZIP_DEFLATED) as z:
        sheet = {"id": "benchmark", "title": "万节点测试", "rootTopic": root}
        z.writestr("content.json", json.dumps([sheet], ensure_ascii=False))
        z.writestr("metadata.json", "{}")
        z.writestr("manifest.json", json.dumps({"file-entries": {"content.json": {}, "metadata.json": {}}}))
    print(f"{path} 共 {count} 个主题")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    generate(parser.parse_args().path)
