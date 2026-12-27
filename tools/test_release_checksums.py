"""校验清单生成器的离线测试。"""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class Checksums(unittest.TestCase):
    def test_release_list_is_unambiguous_and_complete(self):
        script = Path(__file__).with_name("release_checksums.py")
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            def run(*args):
                return subprocess.run(
                    [sys.executable, "-I", str(script), *args],
                    cwd=root, capture_output=True, timeout=10,
                )

            for name in ("B.exe", "A 1.dmg"):
                (root / name).write_bytes(b"abc")
            good = run("B.exe", "A 1.dmg")
            self.assertEqual(good.returncode, 0, good.stderr)
            digest = b"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            self.assertEqual(good.stdout.splitlines(), [digest+b"  A 1.dmg", digest+b"  B.exe"])
            for bad in ("B.exe", "missing", "."):
                failed = run("B.exe", bad)
                self.assertNotEqual(failed.returncode, 0)
                self.assertFalse(failed.stdout)


if __name__ == "__main__":
    unittest.main()
