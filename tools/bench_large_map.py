"""在独立进程测试十万主题。使用合成数据和临时目录，不读取个人导图。"""
import argparse
import hashlib
import json
import platform
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

from ramo_client import connect
from stress_map import generate


def measure(operation, repeats=5):
    samples = []
    for i in range(repeats):
        start = time.perf_counter()
        result = operation(i)
        samples.append((time.perf_counter() - start) * 1000)
    return round(statistics.median(samples), 2), result


def benchmark(mm, folder):
    source = folder / "source.xmind"
    generate(source, 100000)
    original = source.read_bytes()
    report = {"平台": platform.platform()}
    start = time.perf_counter()
    with connect(mm) as client:
        report["首次启动到 MCP 就绪 ms"] = round((time.perf_counter() - start) * 1000, 2)
        run = client.run
        report["打开 ms"], _ = measure(lambda _: run("file.open", path=str(source)), 1)
        report["全文搜索 ms"], matches = measure(
            lambda _: run("doc.search", text="99999", includeNotes=True))
        if [item["id"] for item in matches] != ["stress-99999"]:
            raise ValueError("搜索结果不符")
        for folded, name in [(True, "折叠"), (False, "展开")]:
            report[name + "命令 ms"], _ = measure(
                lambda _: run("topic.setFolded", topic="stress-1", folded=folded), 1)
        report["撤销命令 ms"], _ = measure(lambda _: run("edit.undo"), 1)
        run("edit.undo")
        times = []
        for i in range(3):
            title = f"保存测试 {i}"
            run("topic.setTitle", topic="stress-99999", title=title)
            destination = folder / f"edited-{i}.xmind"
            elapsed, _ = measure(lambda _: run("file.saveAs", path=str(destination)), 1)
            times.append(elapsed)
            if run("doc.stats")["dirty"]:
                raise ValueError("保存后仍有待写修改")
        report["修改后另存 ms"] = statistics.median(times)
    with connect(mm) as reader:
        reader.run("file.open", path=str(destination))
        found = reader.run("doc.search", text=title, exact=True)
        if [item["id"] for item in found] != ["stress-99999"]:
            raise ValueError("重开未找到最终修改")
    svg = folder / "full.svg"
    report["启动到导出整图 ms"], _ = measure(
        lambda _: subprocess.run([mm, "render", source, svg, "--overwrite"],
                                 check=True, timeout=60, capture_output=True), 3)
    with svg.open("rb") as f:
        digest = hashlib.sha256()
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            digest.update(chunk)
        report["SVG SHA-256"] = digest.hexdigest()
    if source.read_bytes() != original:
        raise ValueError("输入被修改")
    if sys.platform in ("darwin", "linux"):
        import resource
        peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        report["子进程峰值 MiB"] = round(peak / (1048576 if sys.platform == "darwin" else 1024), 1)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mm", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="ramo-large-") as tmp:
        result = benchmark(args.mm.absolute(), Path(tmp))
    print(json.dumps(result, ensure_ascii=False, indent=2))
    if result.get("子进程峰值 MiB", 0) > 2048 or result["修改后另存 ms"] > 10000:
        raise SystemExit("十万主题单进程峰值超过 2 GiB 或保存中位数超过 10 秒")
