#!/usr/bin/env python3
"""`check_package.py` 的测试，用假产物：python3 -B tools/test_check_package.py"""
from contextlib import redirect_stdout
import io
from pathlib import Path
import plistlib
import struct
import tempfile
import unittest
from zipfile import ZipFile, ZipInfo

import check_package as package

CPU = {"x86_64": 0x01000007, "arm64": 0x0100000C}
UNIVERSAL = ["arm64", "x86_64"]


def macho(*arches):
    """只有文件头的假 Mach-O：一种芯片是单架构，多种是合并过的。"""
    if len(arches) == 1:
        return struct.pack("<II", 0xFEEDFACF, CPU[arches[0]]) + bytes(24)
    head = struct.pack(">II", 0xCAFEBABE, len(arches))
    return head + b"".join(struct.pack(">IIIII", CPU[a], 0, 0, 0, 0) for a in arches)


class Case(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)

    def sized(self, name, size):
        path = self.dir / name
        with path.open("wb") as file:
            file.truncate(size)
        return path

    def app(self, mm="Ramo", desktop=macho(*UNIVERSAL), mode=0o755):
        app = Path(tempfile.mkdtemp(dir=self.dir)) / "Ramo.app"
        (app / "Contents/MacOS").mkdir(parents=True)
        (app / "Contents/Info.plist").write_bytes(
            plistlib.dumps({"CFBundleGetInfoString": "Ramo 0.19"}))
        program, tool = app / "Contents/MacOS/Ramo", app / "Contents/MacOS/mm"
        program.write_bytes(desktop)
        program.chmod(mode)
        if isinstance(mm, bytes):
            tool.write_bytes(mm)
            tool.chmod(mode)
        elif mm:
            tool.symlink_to(mm)
        return app

    def zipped(self, mm="Ramo", desktop=macho(*UNIVERSAL), mode=0o755):
        path = self.dir / "Ramo-0.19-macos-universal.zip"
        with ZipFile(path, "w") as z:
            for name, data in (("Ramo", desktop), ("mm", mm)):
                if data is not None:
                    info = ZipInfo("Ramo.app/Contents/MacOS/" + name)
                    kind = 0o120000 if isinstance(data, str) else 0o100000
                    info.external_attr = (kind | mode) << 16
                    z.writestr(info, data)
        return path


class Sizes(Case):
    NAMES = {
        "mac-zip": ["Ramo-macos.zip", "Ramo-0.19-macos-universal.zip"],
        "mac-dmg": ["Ramo-macos.dmg", "Ramo-0.19-macos-arm64.dmg"],
        "windows-setup": ["Ramo-setup.exe", "Ramo-0.19-windows-x64-setup.exe"],
        "windows-portable": ["Ramo.exe", "Ramo-0.19-windows-x64.exe"],
        "linux-deb": ["Ramo-0.19-linux-amd64.deb"],
        "linux-tar": ["Ramo-0.19-linux-amd64.tar.gz"],
    }

    def test_every_release_file_name_has_a_limit(self):
        self.assertEqual(set(self.NAMES), set(package.LIMITS))
        for kind, names in self.NAMES.items():
            for name in names:
                self.assertEqual(package.kind_of(name), kind, name)

    def test_unknown_file_is_rejected_instead_of_skipping_the_limit(self):
        for name in ("mm.exe", "Ramo.msi"):
            with self.assertRaises(package.Failed):
                package.check_size(self.sized(name, 1))

    def test_at_the_limit_passes_and_one_byte_over_fails_with_both_numbers(self):
        for kind, names in self.NAMES.items():
            limit = package.LIMITS[kind]
            package.check_size(self.sized(names[0], limit))
            with self.assertRaises(package.Failed) as failure:
                package.check_size(self.sized(names[0], limit + 1))
            self.assertIn(f"{limit + 1:,}", str(failure.exception))
            self.assertIn(f"{limit:,}", str(failure.exception))

    def test_command_exit_code_follows_the_result(self):
        ok = self.sized("Ramo-0.19-linux-amd64.deb", 1000)
        big = self.sized("Ramo-setup.exe", package.LIMITS["windows-setup"] + 1)
        with redirect_stdout(io.StringIO()) as out:
            self.assertEqual(package.main([str(ok)]), 0)
            self.assertEqual(package.main([str(big), str(ok)]), 1)
        self.assertIn("✗", out.getvalue())


class MacApp(Case):
    def check(self, app, arches=UNIVERSAL, answer="mm 0.19\n"):
        package.check_app(app, arches, run=lambda command: answer)

    def test_complete_app_passes(self):
        self.check(self.app())

    def test_single_arch_app_passes_when_that_is_what_was_asked_for(self):
        self.check(self.app(desktop=macho("arm64")), ["arm64"])

    def test_missing_tool_fails(self):
        with self.assertRaisesRegex(package.Failed, "缺少"):
            self.check(self.app(mm=None))

    def test_program_with_one_arch_in_a_universal_app_fails(self):
        with self.assertRaisesRegex(package.Failed, "架构"):
            self.check(self.app(desktop=macho("arm64")))

    def test_second_copy_of_the_program_fails(self):
        with self.assertRaisesRegex(package.Failed, "单独一份"):
            self.check(self.app(mm=macho(*UNIVERSAL)))

    def test_link_to_somewhere_else_fails(self):
        for target in ("/Applications/Ramo.app/Contents/MacOS/Ramo", "old"):
            with self.assertRaisesRegex(package.Failed, "链接指向"):
                self.check(self.app(mm=target))

    def test_program_without_execute_permission_fails(self):
        with self.assertRaisesRegex(package.Failed, "执行权限"):
            self.check(self.app(mode=0o644))

    def test_tool_of_another_version_fails(self):
        with self.assertRaisesRegex(package.Failed, "版本"):
            self.check(self.app(), answer="mm 0.18\n")

    def test_tool_that_cannot_run_fails(self):
        # 假文件头不是能跑的程序，这里走真的执行。
        with self.assertRaisesRegex(package.Failed, "不能运行"):
            package.check_app(self.app(), UNIVERSAL)

    def test_zip_is_checked_without_unpacking(self):
        package.check_zip(self.zipped(), UNIVERSAL)
        for broken in ({"mm": None}, {"mm": macho(*UNIVERSAL)}, {"mm": "old"},
                       {"desktop": macho("x86_64")}, {"mode": 0o644}):
            with self.assertRaises(package.Failed):
                package.check_zip(self.zipped(**broken), UNIVERSAL)


if __name__ == "__main__":
    unittest.main()
