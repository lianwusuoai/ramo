"""用同一个合成文件运行无窗口画布与 MCP 分支读取基准。默认 10 万主题。"""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import statistics
import subprocess
import tempfile
import time

from stress_map import generate
from ramo_client import connect


def profile(mm, bench, path, count):
    source = path.read_bytes()
    results = {"topics": count, "platform": platform.platform()}
    env = {k: v for k, v in os.environ.items()
           if k not in ("RAMO_VERIFY", "RAMO_EXTENDED", "RAMO_PROFILE")}
    canvas = subprocess.check_output([bench, path, str(count)], text=True,
                                     encoding="utf-8", timeout=600, env=env)
    print(canvas, flush=True)
    results["canvas"] = canvas.splitlines()
    with connect(mm, name="ramo-bench", timeout=120) as client:
        run = client.run
        run("file.open", path=str(path))
        start = time.monotonic()
        data = run("assist.context", topic="stress-0", depth=2, notes=False)
        results["context_ms"] = round((time.monotonic() - start) * 1000, 2)
        if len(data["topics"]) != min(count, 111):
            raise RuntimeError("两层分支读取的主题数不符")
        times = []
        for _ in range(30):
            start = time.monotonic()
            delta = run("assist.changes", since=data["cursor"])
            times.append((time.monotonic() - start) * 1000)
            if delta["topics"] or delta["removed"] or delta["cursor"] != data["cursor"]:
                raise RuntimeError("空增量应复用游标")
        results["no_change_median_ms"] = round(statistics.median(times), 3)
        if run("doc.stats")["dirty"]:
            raise RuntimeError("只读命令不应修改导图")
    if path.read_bytes() != source:
        raise RuntimeError("MCP 异常退出或输入被修改")
    return results


def metrics(report):
    values = {}
    for line in report["canvas"]:
        times = re.findall(r"(\d+(?:\.\d+)?) ms", line)
        if len(times) != 2:
            raise ValueError("无法识别画布基准结果")
        label = line.split()[0]
        if label == "打开":
            values["打开"], values["含首帧"] = map(float, times)
        else:
            values[label + "中位数"], values[label + "P95"] = map(float, times)
    values["分支读取"] = report["context_ms"]
    values["空增量中位数"] = report["no_change_median_ms"]
    return values


def compare(report, baseline):
    if any(report[k] != baseline[k] for k in ("topics", "platform")):
        raise ValueError("请使用相同平台、相同主题数的基准文件")
    old, new = metrics(baseline), metrics(report)
    if old.keys() != new.keys():
        raise ValueError("两次测量项目不一致")
    return {k: round((v / old[k] - 1) * 100, 2) if old[k] else None for k, v in new.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--topics", type=int, default=100000)
    parser.add_argument("--release", type=Path, default=Path("target/release"))
    parser.add_argument("--report", type=Path, help="新建 JSON 结果文件")
    parser.add_argument("--compare", type=Path, help="与同一台设备的历史报告比较耗时变化百分比")
    args = parser.parse_args()
    baseline = json.loads(args.compare.read_text(encoding="utf-8")) if args.compare else None
    ext = ".exe" if os.name == "nt" else ""
    release = args.release.resolve()
    with tempfile.TemporaryDirectory(prefix="ramo-bench-") as tmp:
        path = Path(tmp) / "sample.xmind"
        generate(path, args.topics)
        results = profile(release / ("mm" + ext), release / "examples" / ("canvas_bench" + ext),
                          path, args.topics)
    results["metrics_ms"] = metrics(results)
    if baseline is not None:
        results["change_percent"] = compare(results, baseline)
    print(json.dumps(results, ensure_ascii=False))
    if args.report:
        with args.report.open("x", encoding="utf-8") as out:
            json.dump(results, out, ensure_ascii=False, indent=2)


if __name__ == "__main__":
    main()
