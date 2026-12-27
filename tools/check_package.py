#!/usr/bin/env python3
"""打包后的检查：安装包体积上限，Mac 应用里带的命令行工具 `mm`。

    python3 -B tools/check_package.py <安装包>... [--app <Ramo.app>] [--arch arm64 ...]

不给 --arch 时按通用版要求苹果芯片和 Intel 都有。--app 会实际运行包里的 mm，只能在 Mac 上用。
"""
import argparse
from pathlib import Path
import plistlib
import stat
import struct
import subprocess
from zipfile import BadZipFile, ZipFile

MB = 10**6

# 各种安装包的体积上限。只在这里改。
#
# 目标是体积和 0.18 基本一样，所以只留约 5% 余量。Mac 和 Linux 包里的 mm 是指向主程序的链接，
# 不占体积：Mac 从没有 mm 变成有，只大约 1%；Linux 去掉了原来重复的那一份，小了约三成。
# 估算来自 Linux arm64 实测：主程序 gzip 后 14.57 → 14.72 MB，DEB 13.45 → 9.56 MB。
# Mac 和 amd64 按同样比例推算，还没有实测；第一次在 CI 上打出来后按实际值核对。
#
#   产物              0.18 实际     0.19 估算     上限
#   Mac ZIP            26.2 MB       26.5 MB       27.5 MB
#   Mac DMG            29.2 MB       29.5 MB       31 MB
#   Windows 安装包     16.3 MB       16.4 MB       17.2 MB（单独的 mm.exe，本来就带）
#   Windows 免安装版   36.9 MB       37.1 MB       38.8 MB（不带 mm）
#   Linux DEB          16.8 MB       11.9 MB       12.6 MB
#   Linux tar.gz       22.4 MB       16.0 MB       16.8 MB
#
# 0.18 的数字与发布页各资产的大小一致（ZIP 26,178,870、DMG 29,218,129、安装版 16,315,450、
# 免安装版 36,921,344、DEB 16,793,244、tar.gz 22,384,845 字节）。
LIMITS = {
    "mac-zip": 27_500_000,
    "mac-dmg": 31 * MB,
    "windows-setup": 17_200_000,
    "windows-portable": 38_800_000,
    "linux-deb": 12_600_000,
    "linux-tar": 16_800_000,
}

CPU_TYPES = {0x01000007: "x86_64", 0x0100000C: "arm64"}
UNIVERSAL = ["arm64", "x86_64"]
# Mac 应用包里的命令行工具：指向主程序的相对链接。换成一份真的程序，安装包会白白大四成。
TOOL, PROGRAM = "mm", "Ramo"


class Failed(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Failed(message)


def kind_of(name):
    lower = name.lower()
    if lower.endswith(".zip") and "macos" in lower:
        return "mac-zip"
    if lower.endswith(".dmg"):
        return "mac-dmg"
    if lower.endswith(".exe") and lower.startswith("ramo"):
        return "windows-setup" if "setup" in lower else "windows-portable"
    if lower.endswith(".deb"):
        return "linux-deb"
    if lower.endswith(".tar.gz"):
        return "linux-tar"
    raise Failed(f"不认识的产物 {name}，没有对应的体积上限")


def check_size(path):
    limit = LIMITS[kind_of(path.name)]
    size = path.stat().st_size
    detail = (f"{path.name}：实际 {size / MB:.1f} MB（{size:,} 字节），"
              f"上限 {limit / MB:.1f} MB（{limit:,} 字节）")
    require(size <= limit, "超出体积上限 " + detail)
    return "体积合格 " + detail


def arches_of(data):
    """从 Mach-O 文件头读出支持哪些芯片，不依赖 lipo。"""
    if len(data) < 8:
        return []
    if data[:4] == b"\xcf\xfa\xed\xfe":
        types = [struct.unpack_from("<I", data, 4)[0]]
    elif data[:4] in (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"):
        count = struct.unpack_from(">I", data, 4)[0]
        step = 20 if data[3] == 0xBE else 32
        require(8 + count * step <= len(data), "Mach-O 文件头不完整")
        types = [struct.unpack_from(">I", data, 8 + i * step)[0] for i in range(count)]
    else:
        return []
    return sorted(CPU_TYPES.get(t, hex(t)) for t in types)


def check_binary(name, data, mode, arches):
    require(mode & 0o111 == 0o111, f"{name} 没有执行权限")
    found = arches_of(data)
    require(found == sorted(arches), f"{name} 架构不对：要 {sorted(arches)}，实际 {found}")


def output_of(command):
    return subprocess.run(command, check=True, capture_output=True, text=True,
                          timeout=30).stdout


def check_link(is_link, target):
    require(is_link, f"{TOOL} 应该是指向 {PROGRAM} 的链接，实际是单独一份文件")
    require(target == PROGRAM, f"{TOOL} 链接指向 {target!r}，应该是 {PROGRAM!r}")


def check_app(app, arches, run=output_of):
    binaries = app / "Contents/MacOS"
    program, tool = binaries / PROGRAM, binaries / TOOL
    require(program.is_file(), f"应用包里缺少 Contents/MacOS/{PROGRAM}")
    with program.open("rb") as file:
        check_binary(PROGRAM, file.read(4096), program.stat().st_mode, arches)
    require(tool.is_symlink() or tool.exists(), f"应用包里缺少 Contents/MacOS/{TOOL}")
    check_link(tool.is_symlink(), str(tool.readlink()) if tool.is_symlink() else "")
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    version = info.get("CFBundleGetInfoString", "").removeprefix("Ramo ")
    try:
        answer = run([str(tool), "--version"]).strip()
    except (OSError, subprocess.SubprocessError) as error:
        raise Failed(f"包里的 mm 不能运行：{error}") from error
    require(answer == f"mm {version}",
            f"mm 版本和应用不一致：应用 {version}，mm 输出 {answer!r}")
    return f"应用包合格 {app.name}：mm 版本 {version}，架构 {sorted(arches)}"


def check_zip(path, arches):
    """不解压，直接看 Mac ZIP 里的主程序和 mm 链接。"""
    with ZipFile(path) as z:
        def read(name):
            member = f"Ramo.app/Contents/MacOS/{name}"
            require(member in z.namelist(), f"{path.name} 里缺少 {member}")
            with z.open(member) as file:
                return file.read(4096), z.getinfo(member).external_attr >> 16

        check_binary(PROGRAM, *read(PROGRAM), arches)
        data, mode = read(TOOL)
        check_link(stat.S_ISLNK(mode), data.decode("utf-8", "replace"))
    return f"内容合格 {path.name}：带有 mm，架构 {sorted(arches)}"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("artifacts", nargs="*", type=Path)
    parser.add_argument("--app", type=Path)
    parser.add_argument("--arch", action="append", choices=UNIVERSAL)
    args = parser.parse_args(argv)
    if not args.artifacts and not args.app:
        parser.error("没有给要检查的东西")
    arches = args.arch or UNIVERSAL
    checks = []
    for path in args.artifacts:
        checks.append(lambda path=path: check_size(path))
        if path.name.lower().endswith(".zip"):
            checks.append(lambda path=path: check_zip(path, arches))
    if args.app:
        checks.append(lambda: check_app(args.app, arches))
    # 一次报全，不在第一个问题上停。
    failed = False
    for check in checks:
        try:
            print("✓", check())
        except (Failed, OSError, BadZipFile) as error:
            print("✗", error)
            failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
