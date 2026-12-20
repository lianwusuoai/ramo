#!/usr/bin/env python3
"""核对桌面与估算导出几何。逐画布限制已知穿线，禁止用别页的改善抵消新增遮挡。"""
import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess

from check_interop import ROOT, digest, require

VIEWS = ("desktop", "export")


def metrics(view):
    return {
        "overlaps": view["overlaps"],
        "branchHits": view["branchHits"],
        "explicitHits": view["explicitHits"],
        "automaticHits": view["relationHits"] - view["explicitHits"],
        "labelHits": view["labelHits"],
        "overflow": view["overflow"],
        "skipped": view["skipped"],
        "unsupported": int(bool(view["unsupported"])),
    }


def validate(row, known):
    report = {}
    for mode in VIEWS:
        v = row[mode]
        require(v and v["nodes"] > 0, "画布没有主题")
        report[mode] = metrics(v)
        for key, value in report[mode].items():
            maximum = known.get(mode, {}).get(key, 0)
            require(0 <= value <= maximum, f"{mode} {key} 为 {value}，上限 {maximum}")
    for key in ("nodes", "structure", "images", "markers", "summaries", "boundaries", "floating"):
        require(row["desktop"][key] == row["export"][key], f"桌面和导出对象不一致 {key}")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public", type=Path, required=True, help="按 SHA-256 命名的公开样本目录")
    parser.add_argument("--extra", type=Path, help="可选的原版回存和升级副本目录")
    parser.add_argument("--audit", type=Path, default=ROOT / "target/debug/examples/layout_audit")
    parser.add_argument("--out", type=Path, required=True, help="未使用的 JSONL 文件名")
    args = parser.parse_args()
    index = json.loads((ROOT / "docs/compat-public-baseline.json").read_text())
    ref = json.loads((ROOT / "docs/visual-beta4-baseline.json").read_text())
    files = {r["sha256"]: args.public / (r["sha256"] + ".xmind")
             for r in index["files"] if r["mode"] == "编辑"}
    require(len(files) == index["summary"]["counts"]["编辑"], "索引不完整")
    if args.extra:
        extra = {digest(p): p for p in args.extra.glob("*.xmind")}
        for key in ref["extra"]:
            require(key in extra, f"缺少回存副本 {key}")
            files[key] = extra[key]
    expected = {key: count for key, count in ref["sheets"].items()
                if args.extra or key not in ref["extra"]}
    require(files.keys() == expected.keys(), "样本与视觉基准不一致")
    totals = {v: Counter() for v in VIEWS}
    seen = set()
    failures = []
    with args.out.open("x", encoding="utf-8") as out:
        for key, path in files.items():
            require(digest(path) == key, f"输入摘要不符 {key}")
        # 分批执行，避免命令行超长。记录只含摘要和几何统计。
        items = list(files.items())
        for i in range(0, len(items), 120):
            paths = {str(p): k for k, p in items[i:i + 120]}
            result = subprocess.run([args.audit, *paths], check=True, stdout=subprocess.PIPE,
                                    text=True, timeout=300)
            for line in result.stdout.splitlines():
                row = json.loads(line)
                key = paths[row.pop("path")]
                case = f"{key}/{row['sheet']}"
                require(case not in seen, f"重复画布 {case}")
                seen.add(case)
                print(json.dumps(dict(sha256=key, **row), ensure_ascii=False), file=out)
                try:
                    report = validate(row, ref["exceptions"].get(case, {}))
                except ValueError as error:
                    failures.append(f"{case} {error}")
                    continue
                for view, values in report.items():
                    totals[view].update(values)
    require(seen == {f"{k}/{i}" for k, n in expected.items() for i in range(n)}, "画布集合有变化")
    for key, path in files.items():
        require(digest(path) == key, f"输入摘要有变化 {key}")
    require(not failures, "\n".join(failures))
    print(json.dumps(dict(files=len(files), sheets=len(seen), counts=totals), ensure_ascii=False))


if __name__ == "__main__":
    main()
