"""Exercise the source installer in a private directory with simulated DKMS."""
import os
import re
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch, call
import layout


class TestInstall(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.account = self.base / "etc/xmg-e20.user"
        self.manifest = self.base / "var/lib/xmg-control-center/installed.json"
        self.enterContext(patch.object(layout, "USER", self.account))
        self.enterContext(patch.object(layout, "MANIFEST", self.manifest))
        self.enterContext(patch.dict(os.environ, {"SUDO_UID": "1201"}))
        self.enterContext(patch.object(layout.pwd, "getpwuid")).return_value.pw_name = "example"
        self.dkms = self.enterContext(patch.object(layout, "dkms"))
        self.app = self.base / "usr/bin/xmg-control-center"
        original = layout.payload

        def redirected(driver):
            return {str(self.base / name.lstrip("/")): item for name, item in original(driver).items()}

        self.enterContext(patch.object(layout, "payload", redirected))

    def test_application(self):
        layout.install(False)
        self.assertTrue(os.access(self.app, os.X_OK))
        desktop = self.base / "usr/share/applications/xmg-control-center.desktop"
        start = self.base / "etc/xdg/autostart"
        tray = start / "xmg-control-center-tray.desktop"
        restore = start / "xmg-control-center-restore.desktop"
        for entry in (desktop, tray):
            self.assertIn("Icon=xmg-control-center", entry.read_text().splitlines())
        self.assertIn("Exec=/usr/bin/xmg-control-center --tray", tray.read_text().splitlines())
        self.assertIn("OnlyShowIn=KDE;", tray.read_text().splitlines())
        self.assertIn("Exec=/usr/bin/xmg-control-center --restore-session", restore.read_text().splitlines())
        for family in ("IBMPlexSans", "Sora"):
            license = self.base / f"usr/share/licenses/xmg-control-center/OFL-{family}.txt"
            self.assertTrue(license.is_file())
        self.assertFalse(self.account.exists())
        for helper in ("e20-boot", "e20-turbo", "e20-keyboard"):
            path = self.base / "usr/lib/xmg-control-center" / helper
            self.assertEqual(path.stat().st_mode & 0o777, 0o755)
        unit = self.base / "usr/lib/systemd/system/xmg-e20-boot.service"
        self.assertIn("Before=display-manager.service", unit.read_text())
        keyboard = unit.with_name("xmg-e20-keyboard.service")
        self.assertIn("Before=display-manager.service", keyboard.read_text())
        self.assertIn("Type=oneshot", keyboard.read_text())
        self.assertIn("TimeoutStartSec=4s", keyboard.read_text())
        self.assertIn("Wants=xmg-e20-keyboard.service",
                      (unit.parent / "graphical.target.d/xmg-e20-keyboard.conf").read_text())
        self.assertTrue((self.base / "usr/lib/xmg-control-center/ite-lights.py").is_file())
        self.assertFalse((self.base / "etc/xmg-e20-keyboard-boot.conf").exists())
        self.assertFalse((self.base / "etc/systemd").exists())
        self.assertFalse((self.base / "etc/xmg-e20-boot.conf").exists())
        layout.uninstall()
        self.assertFalse(unit.exists())
        self.assertFalse(tray.exists())
        self.assertFalse(restore.exists())
        self.assertFalse(self.app.exists())
        self.dkms.assert_not_called()

    def test_build_inputs_are_complete_and_do_not_include_kbuild_products(self):
        names = set(layout.MODULE_FILES)
        self.assertEqual(len(names), len(layout.MODULE_FILES))
        self.assertFalse(any("/" in s or s.startswith(".") or s.endswith(".mod.c") for s in names))
        root = layout.ROOT / "driver/e20"
        obj = re.search(r"^xmg_e20-y := (.+)$", (root / "Kbuild").read_text(), re.M)[1]
        self.assertEqual({name[:-2] + ".c" for name in obj.split()},
                         {name for name in names if name.endswith(".c")})
        for name in names:
            if name.endswith((".h", ".c")):
                for header in re.findall(r'^#include "([^"]+)"', (root / name).read_text(), re.M):
                    self.assertIn(header, names)

    def test_driver(self):
        layout.install(True)
        self.assertEqual(self.account.read_text(), "1201:example\n")
        module = self.base / f"usr/src/xmg-e20-{layout.DRIVER_VERSION}"
        self.assertEqual({p.name for p in module.iterdir()}, set(layout.MODULE_FILES))
        for name in layout.MODULE_FILES:
            self.assertTrue((module / name).is_file())
        self.assertIn(f'MODULE_VERSION("{layout.DRIVER_VERSION}")', (module / "core.c").read_text())
        self.assertIn(f'PACKAGE_VERSION="{layout.DRIVER_VERSION}"', (module / "dkms.conf").read_text())
        helper = self.base / "usr/lib/xmg-control-center/e20-advanced"
        self.assertTrue(os.access(helper, os.X_OK))
        self.assertIn(layout.DRIVER_VERSION, helper.read_text())
        policies = sorted(p.name for p in (self.base / "usr/share/polkit-1/actions").glob("*.policy"))
        self.assertEqual(policies, ["local.xmg.e20.keyboard.policy","local.xmg.e20.lightbar.policy","local.xmg.e20.profile.policy","local.xmg.e20.turbo.policy"])
        layout.uninstall()
        self.assertFalse(helper.exists())
        self.assertFalse(self.account.exists())
        self.assertFalse(self.manifest.exists())
        self.assertEqual(self.dkms.call_args_list, [call("add"), call("install"), call("remove")])

    def test_no_overwrite(self):
        self.app.parent.mkdir(parents=True)
        self.app.write_text("private")
        with self.assertRaises(FileExistsError):
            layout.install(True)
        self.assertEqual(self.app.read_text(), "private")
        self.dkms.assert_not_called()

    def test_modified(self):
        layout.install(False)
        self.app.write_text("modified")
        with self.assertRaises(ValueError):
            layout.uninstall()
        self.assertTrue(self.manifest.exists())
        self.assertEqual(self.app.read_text(), "modified")

    def test_failed_driver(self):
        self.dkms.side_effect = [None, RuntimeError("build failed"), None]
        with self.assertRaises(RuntimeError):
            layout.install(True)
        self.assertEqual(self.dkms.call_args_list[-1], call("remove"))
        self.assertFalse(self.app.exists())
        self.assertFalse(self.account.exists())
        self.assertFalse(self.manifest.exists())

    def test_documents(self):
        layout.install(False)
        root = self.base / "usr/share/doc/xmg-control-center"
        for doc in sorted(root.rglob("*.md")):
            for target in sorted(set(re.findall(r'\]\(([^)]+)\)', doc.read_text()))):
                if target.startswith(("https://", "http://")):
                    continue
                with self.subTest(doc=doc.relative_to(root), target=target):
                    name, _, anchor = target.partition("#")
                    dest = doc.parent / name if name else doc
                    self.assertTrue(dest.is_file())
                    if anchor:
                        headings = re.findall(r"^#{1,6} +(.+)$", dest.read_text(), re.M)
                        self.assertIn(anchor, {
                            re.sub(r"[^\w -]", "", h.lower()).strip().replace(" ", "-")
                            for h in headings
                        })
        layout.uninstall()

    def test_add_failure_does_not_remove_another_dkms_registration(self):
        self.dkms.side_effect = RuntimeError("already registered")
        with self.assertRaisesRegex(RuntimeError, "already registered"):
            layout.install(True)
        self.dkms.assert_called_once_with("add")
        self.assertFalse(any(p.is_file() for p in self.base.rglob("*")))

    def test_driver_failure_and_failed_cleanup_can_be_retried(self):
        self.dkms.side_effect = [None, RuntimeError("build failed"), RuntimeError("busy"), None]
        with self.assertRaises(RuntimeError):
            layout.install(True)
        left = {str(p.relative_to(self.base)) for p in self.base.rglob("*") if p.is_file()}
        module = "usr/src/xmg-e20-" + layout.DRIVER_VERSION
        expected = {str(Path(path).relative_to(self.base)) for path in layout.payload(True)
                    if Path(path).is_relative_to(self.base / module)}
        self.assertIn(module + "/dkms.conf", expected)
        self.assertEqual(left, expected | {str(self.manifest.relative_to(self.base))})
        self.assertFalse(self.account.exists())
        layout.uninstall()
        self.assertEqual(self.dkms.call_args_list, [call("add"), call("install"), call("remove"), call("remove")])
        self.assertFalse(any(p.is_file() for p in self.base.rglob("*")))

    def test_preexisting_user_file_survives(self):
        self.account.parent.mkdir(parents=True)
        self.account.write_text("1200:existing\n")
        with self.assertRaises(FileExistsError):
            layout.install(True)
        self.dkms.assert_not_called()
        self.assertEqual(self.account.read_text(), "1200:existing\n")
        self.assertFalse(self.manifest.exists())
        self.assertFalse(self.app.exists())

    def test_rollback_after_files_are_already_present(self):
        self.dkms.side_effect = [None, None, RuntimeError("busy"), None]
        write_new = layout.write_new

        def interrupted(path, data, created):
            write_new(path, data, created)
            if path == self.manifest and self.account.exists():
                raise OSError("interrupted after writing manifest")

        with patch.object(layout, "write_new", interrupted):
            with self.assertRaisesRegex(RuntimeError, "DKMS cleanup failed"):
                layout.install(True)
        self.assertFalse(self.account.exists())
        self.assertFalse(self.app.exists())
        self.assertTrue(self.manifest.exists())
        self.assertFalse(any((self.base / "etc").rglob("*.desktop")))
        layout.uninstall()
        self.assertFalse(any(p.is_file() for p in self.base.rglob("*")))

    def test_recovery_checks_sources_before_retrying_dkms(self):
        self.dkms.side_effect = [None, RuntimeError("build failed"), RuntimeError("busy")]
        with self.assertRaisesRegex(RuntimeError, "DKMS cleanup failed"):
            layout.install(True)
        changed = self.base / f"usr/src/xmg-e20-{layout.DRIVER_VERSION}/Kbuild"
        changed.write_text("changed after failure")
        with self.assertRaisesRegex(ValueError, "Modified file"):
            layout.uninstall()
        self.assertEqual(self.dkms.call_count, 3)
        self.assertTrue(self.manifest.is_file())
        self.assertTrue(changed.exists())
