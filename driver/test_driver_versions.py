import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
import e20_control as control
import e20_lightbar as bar
import e20_advanced as advanced


class TestKnownModules(unittest.TestCase):
    def setUp(self):
        base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        module = base / "module"
        module.mkdir()
        self.version = module / "version"
        driver = base / "drivers/xmg-e20"
        driver.mkdir(parents=True)
        (driver / "module").symlink_to(module)
        node = base / "devices" / (control.GUID + "-1")
        node.mkdir(parents=True)
        (driver / node.name).symlink_to(node)
        (node / "driver").symlink_to(driver)
        (node / "instance_count").write_text("10\n")
        (node / "object_id").write_text("BC\n")
        self.node = node
        self.enterContext(patch.object(control, "MODULE", module))
        self.enterContext(patch.object(control, "BUS", base))
        self.enterContext(patch.object(bar, "MODULE", module))
        self.enterContext(patch.object(bar, "DRIVER", driver))

    def test_helpers_recognize_the_same_explicit_module_revisions(self):
        self.assertEqual(control.DRIVER_VERSIONS, advanced.DRIVER_VERSIONS)
        self.assertEqual(bar.DRIVER_VERSIONS, advanced.DRIVER_VERSIONS)
        for version in ("0.2.0", "0.2.1", "0.3.0", "0.3.1", "0.4.0"):
            self.version.write_text(version + "\n")
            self.assertEqual(control.device(), self.node)
            self.assertEqual(bar.attribute().resolve().parent, self.node)

    def test_missing_and_unrecognized_versions_cannot_supply_a_command_path(self):
        for version in (None, "", "0.2", "0.2.1+other", "0.2.2", "0.4.1", "0.2.1\n0.2.0"):
            if version is not None:
                self.version.write_text(version)
            for op in (control.device, bar.attribute):
                with self.subTest(operation=op, version=version):
                    with self.assertRaises((ValueError, OSError)):
                        op()

    def test_device_identity_still_matters_when_the_version_matches(self):
        self.version.write_text("0.2.1")
        (self.node / "object_id").write_text("AB")
        for op in (control.device, bar.attribute):
            with self.assertRaises(ValueError):
                op()
