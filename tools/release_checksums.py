#!/usr/bin/env python3
"""离线生成安装包校验清单，写到标准输出，不上传。

在发布目录运行 python3 /路径/release_checksums.py 包1.zip 包2.dmg > SHA256SUMS.txt。
再运行 shasum -a 256 -c SHA256SUMS.txt 或 sha256sum -c SHA256SUMS.txt 核对。
校验值只用来比对文件内容，不能代替开发者签名。
"""
import argparse
import hashlib
from pathlib import Path


def checksums(files):
    result = {}
    for path in files:
        name = path.name
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"需要常规文件，不能用链接或目录 {path}")
        if any(ord(c) < 32 or c in "\\\x7f" for c in name):
            raise ValueError(f"文件名中有控制字符或反斜杠 {name!r}")
        if name in result:
            raise ValueError(f"文件名重复 {name}")
        digest = hashlib.sha256()
        with path.open("rb") as source:
            for block in iter(lambda: source.read(1024 * 1024), b""):
                digest.update(block)
        result[name] = digest.hexdigest()
    return [f"{result[name]}  {name}" for name in sorted(result)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packages", type=Path, nargs="+", help="各平台安装包")
    try:
        for line in checksums(parser.parse_args().packages):
            print(line)
    except (OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
