#!/usr/bin/env python3
"""校验发布版的资源、常用导出、覆盖保护、损坏包处理和命令可见性。"""
import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
from zipfile import ZipFile

from check_interop import ROOT, command, digest, require, run


def rejected(mm, *args):
    proc = subprocess.run([mm, *args], capture_output=True, text=True, timeout=30)
    require(proc.returncode > 0, f"应拒绝操作，实际退出码 {proc.returncode}")
    text = (proc.stdout + proc.stderr).strip()
    require(text, "拒绝操作时缺少错误说明")
    return text


def check(mm, out):
    out.mkdir(parents=True)
    os.environ["HOME"] = str(out)
    os.environ.pop("MINDMAP_DEV_ALL_COMMANDS", None)
    source = out / "原始副本.xmind"
    source.write_bytes((ROOT / "corpus/real/embed-viewer-test-1.xmind").read_bytes())
    original = digest(source)
    untouched = out / "原样另存.xmind"
    rows = run(mm, source, "doc.outline", output=untouched)[0]
    require(digest(untouched) == original, "未修改另存改变了字节")
    image, note = out / "图片.png", out / "附件.txt"
    image.write_bytes((ROOT / "crates/desktop/assets/icon-256.png").read_bytes())
    note.write_text("附件原文，包含中文与数字 0123456789。", encoding="utf-8")
    hashes = {digest(image), digest(note)}
    note_hash = digest(note)
    label = "千枝中文导出验收"
    edited, saved = out / "资源.xmind", out / "再编辑.xmind"
    run(mm, source, command("topic.setTitle", topic=rows[0]["id"], title=label),
        command("insert.localImage", topic=rows[1]["id"], path=str(image)),
        command("insert.attachment", topic=rows[2]["id"], path=str(note)), output=edited)
    # 只改本次创建的两个临时输入，保证不能从磁盘原路径读到原始字节。
    for resource in (image, note):
        resource.write_bytes(b"changed")
    run(mm, edited, command("topic.setTitle", topic=rows[3]["id"], title="二次编辑"), output=saved)
    for package in (edited, saved):
        with ZipFile(package) as z:
            require(z.testzip() is None, "ZIP 校验失败")
            resources = {sha256(z.read(n)).hexdigest() for n in z.namelist()
                         if n.startswith("resources/")}
            require(hashes <= resources, "图片或附件丢失")
    extracted = out / "提取.txt"
    png, pdf, md = (out / ("导出." + ext) for ext in ("png", "pdf", "md"))
    run(mm, saved, command("export.saveAttachment", topic=rows[2]["id"], path=str(extracted)),
        command("export.png", path=str(png)), command("export.pdf", path=str(pdf)),
        command("export.markdown", path=str(md)))
    require(digest(extracted) == note_hash, "提取的附件内容不符")
    require(png.read_bytes().startswith(b"\x89PNG\r\n\x1a\n"), "PNG 格式错误")
    require(pdf.read_bytes().startswith(b"%PDF-"), "PDF 格式错误")
    require(label in md.read_text(encoding="utf-8"), "Markdown 中文缺失")
    print("通过原样另存、图片和附件独立保存、两轮回读、附件提取及三种格式导出")
    rejected(mm, "run", str(saved), "-c", "doc.stats", "--out", str(source))
    require(digest(source) == original, "意外覆盖原始副本")
    for name, data in (("截断", saved.read_bytes()[:150]), ("无效", b"broken archive")):
        damaged, destination = out / (name + ".xmind"), out / (name + "结果.xmind")
        damaged.write_bytes(data)
        rejected(mm, "run", str(damaged), "-c", "doc.stats", "--out", str(destination))
        require(damaged.read_bytes() == data and not destination.exists(), "损坏输入发生写入")
    print("通过拒绝隐式覆盖、截断包和无效文件")
    commands = json.loads(subprocess.check_output([mm, "commands", "--json"]))
    by_id = {d["id"]: d.get("tier", "stable") for d in commands}
    require(len(by_id) == len(commands), "命令 ID 重复")
    for name in ("pref.language", "file.localHistory", "edit.batch", "doc.preview"):
        require(by_id.get(name) == "stable", name)
    # release-v1-scope.md 中从只写字段转入实验档的 36 项，防止总数相同但档位互换。
    for name in (
        "map.autoColorFloating", "map.branchLineWidth", "map.compact",
        "map.freeBranch", "map.relLineFollowTopic", "map.showBoundaryTitle",
        "map.showRelTitle", "map.taperedLine", "map.texture",
        "map.topicOverlap", "map.watermark", "style.boundary.border",
        "style.boundary.fill", "style.boundary.shape", "style.boundary.text",
        "style.branchColored", "style.branchEndArrow", "style.callout.shape",
        "style.grid.cellAlign", "style.grid.cellBorder", "style.grid.cellFill",
        "style.grid.columns", "style.rel.arrows", "style.rel.line",
        "style.rel.shape", "style.rel.text", "style.summary.line",
        "style.summary.shape", "style.zone.border", "style.zone.fill",
        "text.align", "text.colorFollowBranch", "text.transform",
        "map.globalFont", "text.cjkFont", "text.fontFamily",
    ):
        require(by_id.get(name) == "experimental", name)
    tiers = Counter(by_id.values())
    require(tiers == {"stable": 354, "experimental": 105, "fieldOnly": 32}, tiers)
    for name in ("edit.dictation", "edit.spellCheck", "edit.writingTools", "app.checkForUpdates"):
        require(all(d["id"] != name for d in commands), name)
        require("unavailable-in-v1" in rejected(mm, "run", "-c", name), name)
    print("通过发布档位检查", dict(tiers))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mm", type=Path, default=ROOT / "target/release/mm")
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    check(args.mm.absolute(), args.out.resolve())
