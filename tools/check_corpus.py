#!/usr/bin/env python3
"""按 SHA-256 去重运行真实文件回归。不同二进制或规则必须使用新的输出目录。"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
from uuid import uuid4
import zipfile

from check_interop import ROOT, check, digest, require, samples


def validate(mm, root, item):
    source, expected, checksum = item
    case = root / checksum
    case.mkdir(exist_ok=True)
    previous = case / "passed.json"
    if previous.is_file():
        record = json.loads(previous.read_text(encoding="utf-8"))
        require(record["sha256"] == checksum and record["expected"] == expected,
                "续测输入与报告不匹配")
        require(all(digest(case / record["attempt"] / name) == sha
                    for name, sha in record["outputs"].items()), "历史产物变动，请指定新目录")
        return record
    attempt = uuid4().hex
    folder = case / attempt
    folder.mkdir()
    record = dict(sha256=checksum, expected=expected, attempt=attempt, ok=False)
    try:
        check(mm, source, folder, record, expected)
        record["outputs"] = {p.name: digest(p) for p in folder.glob("*.xmind")}
        record["ok"] = True
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError,
            RecursionError, zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        record["error"] = str(exc)[:500]
    require(digest(source) == checksum, f"输入变化，立即停止 {checksum}")
    report = previous if record["ok"] else folder / "failed.json"
    with report.open("x", encoding="utf-8") as output:
        json.dump(record, output, ensure_ascii=False)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mm", type=Path, default=ROOT / "target/release/mm")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--extra", type=Path, action="append", required=True)
    parser.add_argument("--baseline", type=Path, help="前一版通过的报告，禁止缺样或可编辑降级")
    parser.add_argument("--minimum", type=int, default=1000)
    parser.add_argument("--jobs", type=int, choices=range(1, 9), default=3)
    args = parser.parse_args()
    root = args.out.resolve()
    require(all(not root.is_relative_to(p.resolve()) and not p.resolve().is_relative_to(root)
                for p in args.extra),
            "验收结果须与输入分开存放")
    mm = args.mm.absolute()
    config = dict(binary=digest(mm), checks=digest(Path(__file__).with_name("check_interop.py")),
                  runner=digest(Path(__file__)))
    stamp = root / "config.json"
    if root.exists():
        require(stamp.exists() and json.loads(stamp.read_text()) == config,
                "程序或规则不一致，请使用新目录")
    else:
        root.mkdir(parents=True)
        stamp.write_text(json.dumps(config))
    os.environ["MINDMAP_CLOUD_ROOT"] = str(root / "local")
    unique = {}
    for path, expected, signed in samples(args.extra):
        checksum = digest(path)
        require(not signed or signed == checksum, f"登记样本摘要不一致 {path}")
        unique.setdefault(checksum, (path, expected, checksum))
    baseline = {}
    if args.baseline:
        prior = json.loads(args.baseline.read_text(encoding="utf-8"))
        require(all(r["ok"] for r in prior["files"]), "基准报告有未通过项目")
        baseline = {r["sha256"]: r["mode"] for r in prior["files"]}
        require(len(baseline) == prior["summary"]["total"] and baseline, "基准报告不完整")
        missing = baseline.keys() - unique.keys()
        require(not missing, f"缺少 {len(missing)} 份基准样本")
    files = []
    with ThreadPoolExecutor(args.jobs) as pool:
        for result in pool.map(lambda item: validate(mm, root, item), unique.values()):
            if (result["ok"] and result["mode"] == "只读"
                    and baseline.get(result["sha256"]) == "编辑"):
                result.update(ok=False, error="此前可编辑的文件降级为只读")
            files.append(result)
            if not result["ok"] or len(files) % 50 == 0:
                print(len(files), result["sha256"][:12],
                      result.get("error", "通过"), flush=True)
    require(digest(mm) == config["binary"], "测试期间二进制发生变更")
    counts = Counter(r["mode"] if r["ok"] else "失败" for r in files)
    summary = dict(total=len(files), counts=counts, minimum=args.minimum,
                   input_sha256_verified=True, binary=config["binary"])
    print(json.dumps(summary, ensure_ascii=False))
    report = root / ("report-" + uuid4().hex + ".json")
    report.write_text(json.dumps(dict(summary=summary, files=files),
                                 ensure_ascii=False, indent=2), encoding="utf-8")
    print(report)
    return int(counts["失败"] > 0 or len(files) < args.minimum)


if __name__ == "__main__":
    raise SystemExit(main())
