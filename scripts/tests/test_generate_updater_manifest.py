"""Run with: python3 -m unittest discover -s scripts/tests"""

import contextlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from generate_updater_manifest import main  # noqa: E402

RELEASE_ASSETS = [
    "gary_aarch64.app.tar.gz",
    "gary_x64.app.tar.gz",
    "gary_1.5.0_x64-setup.exe",
    "gary_1.5.0_x64_en-US.msi",
    "gary_1.5.0_amd64.AppImage",
    "gary_1.5.0_amd64.deb",
    "gary_1.5.0_arm64.deb",
]


class ManifestTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.assets = Path(tmp.name)

    def add(self, *names, signed=True):
        for name in names:
            (self.assets / name).write_bytes(b"package")
            if signed:
                (self.assets / f"{name}.sig").write_text(f"sig of {name}\n")

    def generate(self):
        """Runs the script as release.yml does; returns the manifest, or None."""
        output = self.assets / "latest.json"
        with contextlib.redirect_stdout(io.StringIO()):
            code = main([
                "--assets-dir", str(self.assets),
                "--tag", "v1.5.0",
                "--repo", "jasyohuang/gary",
                "--output", str(output),
            ])
        self.assertEqual(code, 0)
        return json.loads(output.read_text()) if output.exists() else None

    def test_full_release_covers_every_platform_with_the_right_package(self):
        self.add(*RELEASE_ASSETS)
        manifest = self.generate()
        self.assertEqual(manifest["version"], "1.5.0")
        base = "https://github.com/jasyohuang/gary/releases/download/v1.5.0/"
        self.assertEqual(
            {k: p["url"].removeprefix(base) for k, p in manifest["platforms"].items()},
            {
                "darwin-aarch64": "gary_aarch64.app.tar.gz",
                "darwin-x86_64": "gary_x64.app.tar.gz",
                "linux-aarch64": "gary_1.5.0_arm64.deb",
                "linux-aarch64-deb": "gary_1.5.0_arm64.deb",
                "linux-x86_64": "gary_1.5.0_amd64.AppImage",
                "linux-x86_64-appimage": "gary_1.5.0_amd64.AppImage",
                "linux-x86_64-deb": "gary_1.5.0_amd64.deb",
                "windows-x86_64": "gary_1.5.0_x64-setup.exe",
                "windows-x86_64-msi": "gary_1.5.0_x64_en-US.msi",
                "windows-x86_64-nsis": "gary_1.5.0_x64-setup.exe",
            },
        )
        for platform in manifest["platforms"].values():
            name = platform["url"].removeprefix(base)
            self.assertEqual(platform["signature"], f"sig of {name}")

    def test_unsigned_packages_are_never_advertised(self):
        self.add("gary_aarch64.app.tar.gz")
        self.add("gary_x64.app.tar.gz", signed=False)
        self.assertEqual(list(self.generate()["platforms"]), ["darwin-aarch64"])

    def test_signature_without_its_package_is_ignored(self):
        self.add("gary_aarch64.app.tar.gz", "gary_x64.app.tar.gz")
        (self.assets / "gary_x64.app.tar.gz").unlink()
        self.assertEqual(list(self.generate()["platforms"]), ["darwin-aarch64"])

    def test_no_manifest_when_nothing_is_signed(self):
        self.add(*RELEASE_ASSETS, signed=False)
        self.assertIsNone(self.generate())


if __name__ == "__main__":
    unittest.main()
