#!/usr/bin/env python3
"""用正式 mm 命令批量验证 Xmind 文件。副本、报告和本地工作目录均写入新目录。"""
import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[1]
CONTENT = "content.json"
PREVIEW = "Thumbnails/thumbnail.png"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        h = sha256()
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
        return h.hexdigest()


def command(name, **args):
    return name + " " + json.dumps(args, ensure_ascii=False)


def run(mm, source, *commands, output=None):
    argv = [str(mm), "run", str(source)]
    for cmd in commands:
        argv.extend(("-c", cmd))
    if output:
        argv.extend(("--out", str(output)))
    proc = subprocess.run(argv, capture_output=True, text=True, encoding="utf-8", timeout=120)
    require(proc.returncode == 0, (proc.stderr or proc.stdout)[-500:])
    return [json.loads(line)["result"] for line in proc.stdout.splitlines()]


def entries(archive):
    # 不解包到磁盘，限制独立核对时读取的条目总量。
    files = archive.infolist()
    require(len(files) <= 20000 and sum(f.file_size for f in files) <= 256 << 20,
            "超过验收脚本的 ZIP 限额")
    require(len(files) == len(set(archive.namelist())), "重复的 ZIP 条目")
    return {n: sha256(archive.read(n)).hexdigest()
            for n in archive.namelist() if n not in (CONTENT, PREVIEW)}


def verify(path, expected, preserved):
    with zipfile.ZipFile(path) as saved:
        require(entries(saved) == preserved, "资源、元数据或其他条目变化")
        require(json.loads(saved.read(CONTENT)) == expected, "主题树或未知字段变化")


def check(mm, source, folder, result, expected):
    copy = folder / "copy.xmind"
    stats = run(mm, source, "doc.stats", output=copy)[0]
    require(digest(copy) == result["sha256"], "未修改另存的字节变化")
    result.update(topics=stats["topics"], sheets=len(stats["sheets"]))
    if stats["access"] == "readOnly":
        require(expected != "roundtrip", "可编辑样本退化为只读")
        result.update(mode="只读", reason=stats["readOnlyReason"])
        return
    require(stats["access"] == "editable" and expected != "readonly", "访问模式异常")
    with zipfile.ZipFile(copy) as original:
        preserved = entries(original)
        content = json.loads(original.read(CONTENT))
        info = json.loads(original.read("metadata.json")) if "metadata.json" in preserved else {}
        result.update(mode="编辑", version=info.get("creator", {}).get("version", "未标明"),
                      resources=sum(n.startswith("resources/") and not n.endswith("/")
                                    for n in preserved))

    for i, filename in enumerate(("edited.xmind", "restored.xmind")):
        edits = []
        for j, sheet in enumerate(content):
            root = sheet["rootTopic"]
            if i == 0:
                root["title"] = f"Ramo 互通 · {j+1} · {result['sha256'][:8]}"
            if "title" in root:
                edits.append(command("topic.setTitle", topic=root["id"], title=root["title"]))
            else:
                edits.append(command("topic.setTitle", topic=root["id"], title="", omitTitle=True))
        dest = folder / filename
        run(mm, copy, *edits, "edit.undo", "edit.redo", output=dest)
        verify(dest, content, preserved)
        reread = run(mm, dest, "doc.stats")[0]
        require(reread["access"] == "editable" and reread["topics"] == stats["topics"]
                and reread["sheets"] == stats["sheets"], "回读结构变化")
        copy = dest
        if i == 0:
            with zipfile.ZipFile(source) as original:
                content = json.loads(original.read(CONTENT))


def samples(dirs):
    corpus = ROOT / "corpus"
    manifest = json.loads((corpus / "manifest.json").read_text(encoding="utf-8"))
    for item in manifest["files"]:
        if item["origin"] == "xmind-app":
            yield corpus / item["path"], item["expect"], item["sha256"]
    for directory in dirs:
        paths = [f for f in directory.rglob("*") if f.is_file() and f.suffix.lower() == ".xmind"]
        require(paths, f"没有找到样本 {directory}")
        for path in sorted(paths):
            yield path, None, None


def snapshot(path):
    """对比原版回存前后可稳定识别的数据，允许重命名资源和重排 JSON。"""
    with zipfile.ZipFile(path) as archive:
        resources = {v for n, v in entries(archive).items()
                     if n.startswith("resources/") and not n.endswith("/")}
        sheets = json.loads(archive.read(CONTENT))
        info = json.loads(archive.read("metadata.json")) if "metadata.json" in archive.namelist() else {}
    nodes, relations = {}, Counter()
    for sheet in sheets:
        stack = [(sheet["rootTopic"], None, "root")]
        while stack:
            node, parent, slot = stack.pop()
            topic = node["id"]
            key = (sheet["id"], topic)
            require(key not in nodes, "重复的主题 ID")
            nodes[key] = (parent, slot, node.get("title", ""), node.get("labels", []),
                          [m.get("markerId") for m in node.get("markers", [])])
            for kind, group in node.get("children", {}).items():
                stack.extend((child, topic, kind) for child in group)
        for rel in sheet.get("relationships", []):
            relations[sheet["id"], rel["end1Id"], rel["end2Id"], rel.get("title", "")] += 1
    return nodes, relations, resources, info.get("creator", {}).get("version")


def exchange(mm, before, returned, folder, record):
    """原版操作约定为新增一个子主题。验证回存后还能继续编辑。"""
    old, rels, resources, version = snapshot(before)
    new, new_rels, new_resources, new_version = snapshot(returned)
    record.update(mode="原版回读", version=version, returned_version=new_version,
                  returned_sha256=digest(returned), topics=len(old), after=len(new),
                  resources=len(resources), relationships=sum(rels.values()))
    require(all(new.get(k) == v for k, v in old.items()), "原有主题、层级、标题、标签或标记有变化")
    added = new.keys() - old.keys()
    require(len(added) == 1, "原版应新增且只新增一个主题")
    sheet, topic = next(iter(added))
    parent, slot = new[sheet, topic][:2]
    require(slot == "attached" and (sheet, parent) in old, "新增主题未连接到原有主题")
    require(rels == new_rels, "关系端点或标题变化")
    require(resources <= new_resources, "原有资源内容缺失")
    stats = run(mm, returned, "doc.stats")[0]
    require(stats["access"] == "editable" and stats["topics"] == len(new), "回读数量或权限不符")
    dest = folder / "continued.xmind"
    title = "Ramo 回读后继续编辑"
    run(mm, returned, command("topic.setTitle", topic=topic, title=title), output=dest)
    require(snapshot(dest)[0][sheet, topic][2] == title, "再次编辑失败")
    require(run(mm, dest, "doc.stats")[0]["topics"] == len(new), "再次保存后数量变化")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mm", type=Path, default=ROOT / "target/debug/mm")
    parser.add_argument("--out", type=Path, required=True, help="尚不存在的输出目录")
    parser.add_argument("--extra", type=Path, action="append", default=[], help="可重复指定")
    parser.add_argument("--exchange", type=Path, nargs=2, metavar=("BEFORE", "RETURNED"),
                        action="append", help="仅核对原版回存前后的副本对，可重复指定")
    args = parser.parse_args()
    if args.exchange and args.extra:
        parser.error("--exchange 不能与 --extra 混用")
    files = ([(a, None, None, b) for a, b in args.exchange] if args.exchange
             else [(*item, None) for item in samples(args.extra)])
    args.out.mkdir(parents=True, exist_ok=False)
    os.environ["MINDMAP_CLOUD_ROOT"] = str(args.out.resolve() / "local")
    records = {}
    for src, expected, checksum, returned in files:
        checksum_src = digest(src)
        key = (checksum_src, returned)
        require(not checksum or checksum == checksum_src, f"登记样本摘要不一致 {src}")
        if key in records:
            continue
        folder = args.out / f"{len(records)+1:03}"
        folder.mkdir()
        record = dict(name=src.name, sha256=checksum_src, folder=folder.name)
        records[key] = record
        try:
            if returned:
                exchange(args.mm.absolute(), src, returned, folder, record)
            else:
                check(args.mm.absolute(), src, folder, record, expected)
            require(digest(src) == checksum_src, "源文件发生变化")
            record["ok"] = True
        except (OSError, ValueError, KeyError, TypeError, zipfile.BadZipFile,
                subprocess.SubprocessError) as exc:
            record.update(ok=False, error=str(exc))
        print(folder.name, src.name, record.get("error", record.get("mode")), flush=True)
    summary = Counter(r["mode"] if r["ok"] else "失败" for r in records.values())
    report = dict(summary=summary, files=list(records.values()))
    (args.out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2),
                                          encoding="utf-8")
    print(dict(summary))
    return int(bool(summary["失败"]))


if __name__ == "__main__":
    raise SystemExit(main())
