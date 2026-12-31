"""Run the actual bootstrap with fake hardware, no network, pacman or privileges."""
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = (ROOT / "setup.sh").read_text()


class SetupTests(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.bin = self.base / "bin"
        self.bin.mkdir()
        self.log = self.base / "log"
        self.log.touch()
        for cmd in "awk grep sha256sum base64 tar gzip mktemp rm dirname cut cat".split():
            (self.bin / cmd).symlink_to(shutil.which(cmd))
        self.sys = self.base / "dmi"
        self.sys.mkdir()
        for name, value in zip("sys_vendor product_name board_vendor board_name bios_version ec_firmware_release".split(),
                               ["SchenkerTechnologiesGmbH", "XMG NEO (CML/E20)", "NB02", "GMxMPxW", "N.1.06", "1.18"]):
            (self.sys / name).write_text(value + "\n")
        (self.base / "os").write_text("ID=cachyos\n")
        for version in ("test", "lts"):
            k = self.base / "kernels" / version
            (k / "build").mkdir(parents=True)
            (k / "pkgbase").write_text("linux-cachyos" + ("-lts" if version == "lts" else ""))
            (k / "build/.config").touch()
        self.fake("uname", 'if [[ $1 == -sm ]]; then echo "Linux x86_64"; else echo test; fi')
        self.fake("sudo", "exit 0")
        self.fake("pacman", '[[ $1 == -Qqlp ]] || exit 1; echo "/usr/src/xmg-e20-${MODULE:-0.4.0}/dkms.conf"')
        self.fake("modinfo", 'echo "${DISK:-0.4.0}"')
        self.fake("cosign", 'exit "${VERIFY:-0}"')
        self.fake("dkms", 'echo "xmg-e20/${BUILT:-0.4.0}, $5, x86_64: ${DKMS:-installed}"')
        self.fake("pgrep", "exit 1")
        self.fake("python3", "exit 0")
        self.fake("curl", '''
        if [[ $* == *url_effective* ]]; then
            echo "https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases/tag/${TAG:-v0.7.0}"
        else
            cat "$BASE/${!#}" > "${!#}"
        fi''')
        folder = self.base / "xmg-neo-e20-control-center-0.7.0-arch-x86_64"
        folder.mkdir()
        (folder / "packages.sha256").touch()
        (folder / "xmg-e20-dkms-0.7.0-1-x86_64.pkg.tar.zst").touch()
        self.fake("install.sh", 'exit "${CHECK:-0}"', folder)
        self.archive = self.base / (folder.name + ".tar.gz")
        subprocess.run(["tar", "-czf", self.archive.name, folder.name], check=True, cwd=self.base)
        sha = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        (self.base / "SHA256SUMS").write_text(f"{sha}  {self.archive.name}\n")
        (self.base / "SHA256SUMS.sigstore.json").touch()
        self.script = self.base / "setup.sh"
        self.script.write_text(SCRIPT.replace("PATH=/usr/bin:/bin", f'PATH="{self.bin}"')
                               .replace("/sys/class/dmi/id", str(self.sys))
                               .replace("/etc/os-release", str(self.base / "os"))
                               .replace("/usr/lib/modules", str(self.base / "kernels"))
                               .replace("/var/lib/xmg-control-center", str(self.base / "var"))
                               .replace("/tmp/xmg-setup.", str(self.base / "tmp."))
                               .replace("main \"$@\" </dev/tty", 'main "$@"')
                               .replace("$EUID", "1000"))

    def fake(self, name, body, directory=None):
        path = (directory or self.bin) / name
        path.write_text('#!/bin/bash\necho "' + name + ' $*" >> "$LOG"\n' + body + "\n")
        path.chmod(0o755)

    def invoke(self, *args, answers="y\n", success=True, **settings):
        result = subprocess.run(["/bin/bash", self.script, *args], cwd=self.base, input=answers,
                                capture_output=True, text=True, timeout=8,
                                env={"BASE": str(self.base), "LOG": str(self.log), **settings})
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        self.assertFalse(list(self.base.glob("tmp.*")))
        return self.log.read_text()

    def test_check_is_offline(self):
        calls = self.invoke("--check")
        for item in ("sudo", "curl", "dkms status", "install.sh"):
            self.assertNotIn(item, calls)

    def test_install_chain(self):
        calls = self.invoke()
        self.assertIn("linux-cachyos-headers", calls)
        self.assertIn("linux-cachyos-lts-headers", calls)
        self.assertIn("release.yml@refs/tags/v0.7.0", calls)
        self.assertIn("install.sh --check --driver\ninstall.sh --driver", calls)
        self.assertEqual(calls.count("dkms status"), 2)
        self.assertLess(calls.index("cosign verify-blob"), calls.index("install.sh"))

    def test_unknown_model(self):
        (self.sys / "product_name").write_text("XMG NEO (M21)")
        self.assertEqual(self.invoke(answers="n\n"), "")

    def test_reject_firmware(self):
        (self.sys / "ec_firmware_release").write_text("1.99")
        self.assertEqual(self.invoke("--check"), "")

    def diagnostic_fixture(self):
        payload = (ROOT / "diagnose.py").read_bytes()
        (self.base / "payload").write_bytes(payload)
        manifest = "a"*40 + "\n" + hashlib.sha256(payload).hexdigest() + "\nZmFrZQ==\n"
        (self.base / "latest").write_text(manifest)
        self.fake("curl", """
        case "$*" in
            *diagnostic-manifest/latest*) cat "$BASE/latest" > "${!#}" ;;
            *aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/diagnose.py*) cat "$BASE/payload" > "${!#}" ;;
            *) exit 1 ;;
        esac""")

    def test_unknown_model_fetches_signed_diagnostics(self):
        self.diagnostic_fixture()
        (self.sys / "board_name").write_text("GMxTGxx")
        calls = self.invoke()
        self.assertIn("diagnostics.yml@refs/heads/main", calls)
        self.assertIn("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/diagnose.py", calls)
        self.assertIn("python3 -IB", calls)
        self.assertNotIn("sudo", calls)
        self.assertNotIn("/v0.7.0/diagnose.py", calls)

    def test_tampered_diagnostic(self):
        self.diagnostic_fixture()
        (self.base / "payload").write_text("wrong")
        self.assertNotIn("python3", self.invoke("--diagnose", success=False))

    def test_offline_verified_bundle(self):
        self.local_fixture()
        self.fake("curl", "exit 7")
        calls = self.invoke("--diagnose")
        self.assertIn("python3 -IB " + str(self.base / "diagnose.py"), calls)

    def test_invalid_signature_never_falls_back(self):
        self.diagnostic_fixture()
        self.local_fixture()
        calls = self.invoke("--diagnose", VERIFY="1", success=False)
        self.assertNotIn("python3", calls)
        self.assertNotIn("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/diagnose.py", calls)

    def test_bad_manifest_or_untrusted_local_copy(self):
        self.diagnostic_fixture()
        (self.base / "latest").write_text("incomplete")
        (self.base / "diagnose.py").write_text("untrusted")
        calls = self.invoke("--diagnose", success=False)
        self.assertNotIn("python3", calls)

    def test_no_bundled_fallback_if_offline(self):
        self.fake("curl", "exit 7")
        (self.base / "diagnose.py").write_text("untrusted")
        self.assertNotIn("python3", self.invoke("--diagnose", success=False))

    def test_wrong_signature(self):
        self.assertNotIn("install.sh", self.invoke(VERIFY="1", success=False))

    def test_bad_digest(self):
        self.archive.write_bytes(b"modified")
        self.assertNotIn("install.sh", self.invoke(success=False))

    def test_ambiguous_digest(self):
        manifest = self.base / "SHA256SUMS"
        manifest.write_text(manifest.read_text() * 2)
        self.assertNotIn("install.sh", self.invoke(success=False))

    def test_malformed_release(self):
        self.assertNotIn("sudo", self.invoke(TAG="v0.7.0/extra", success=False))

    def test_user_declines(self):
        self.assertNotIn("sudo", self.invoke(answers="\n"))

    def test_partial_install(self):
        self.fake("pacman", '[[ $2 == xmg-e20-dkms ]]')
        self.assertNotIn("sudo", self.invoke(success=False))

    def test_downgrade(self):
        self.fake("pacman", '[[ $2 != xmg-control-center ]] || exit 1; echo "$2 1.0.0-1"')
        self.fake("vercmp", "echo -1")
        self.assertNotIn("sudo", self.invoke(success=False))

    def test_missing_headers(self):
        (self.base / "kernels/lts/build/.config").unlink()
        self.assertNotIn("install.sh", self.invoke(success=False))

    def test_failed_preflight(self):
        self.assertNotIn("install.sh --driver", self.invoke(CHECK="1", success=False))

    def test_wrong_version_or_disk_is_not_a_success(self):
        for key in ("BUILT", "DISK"):
            self.assertIn("sudo dkms install", self.invoke(success=False, **{key: "0.3.1"}))
        self.assertNotIn("sudo pacman -U", self.invoke(MODULE="0.3.1", success=False))

    def test_repair_one_missing_kernel_without_reinstalling_packages(self):
        self.local_fixture()
        self.fake("pacman", """
        case "$1" in
            -Qq) [[ $2 != xmg-control-center ]] ;;
            -Qqlp) echo /usr/src/xmg-e20-0.4.0/dkms.conf ;;
            -Q) echo "$2 0.7.0-1" ;;
            -Qp) name=${2##*/}; echo "${name%-0.7.0-*} 0.7.0-1" ;;
            *) exit 2 ;;
        esac""")
        self.fake("vercmp", "echo 0")
        self.fake("dkms", """
        if [[ $5 == lts ]] && ! grep -q '^sudo dkms install' "$LOG"; then exit 0; fi
        echo "xmg-e20/0.4.0, $5, x86_64: installed" """)
        calls = self.invoke("--local")
        self.assertNotIn("sudo pacman -U", calls)
        self.assertEqual(calls.count("sudo dkms install"), 1)
        self.assertIn("sudo dkms install -m xmg-e20 -v 0.4.0 -k lts", calls)

    def test_failed_dkms(self):
        self.assertIn("dkms status", self.invoke(DKMS="built", success=False))

    def test_native_upgrade(self):
        self.fake("pacman", """
        case "$1" in
            -Qq) [[ $2 != xmg-control-center ]] ;;
            -Qqlp) echo /usr/src/xmg-e20-0.4.0/dkms.conf ;;
            -Q) if grep -q '^sudo pacman -U ' "$LOG"; then echo "$2 0.7.0-1"; else echo "$2 0.6.3-1"; fi ;;
            -Qp) name=${2##*/}; echo "${name%-0.7.0-*} 0.7.0-1" ;;
            *) exit 2 ;;
        esac""")
        self.fake("vercmp", "echo 1")
        folder = self.base / "xmg-neo-e20-control-center-0.7.0-arch-x86_64"
        with (folder / "packages.sha256").open("w") as manifest:
            for name in ("xmg-neo-e20-control-center", "xmg-e20-dkms"):
                file = f"{name}-0.7.0-1-x86_64.pkg.tar.zst"
                (folder / file).touch()
                manifest.write(f"{hashlib.sha256(b'').hexdigest()}  ./{file}\n")
        subprocess.run(["tar", "-czf", self.archive.name, folder.name], check=True, cwd=self.base)
        sha = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        (self.base / "SHA256SUMS").write_text(f"{sha}  {self.archive.name}\n")
        calls = self.invoke()
        self.assertIn("sudo pacman -U ./xmg-neo-e20-control-center-0.7.0-1-x86_64.pkg.tar.zst ./xmg-e20-dkms-0.7.0-1-x86_64.pkg.tar.zst", calls)
        self.assertNotIn("install.sh", calls)

    def test_driver_only_upgrade_when_the_app_is_current(self):
        self.local_fixture()
        self.fake("pacman", """
        case "$1" in
            -Qq) [[ $2 != xmg-control-center ]] ;;
            -Qqlp) echo /usr/src/xmg-e20-0.4.0/dkms.conf ;;
            -Q) if [[ $2 == xmg-e20-dkms ]] && ! grep -q '^sudo pacman -U' "$LOG"; then
                    echo "$2 0.6.5-4"
                else echo "$2 0.7.0-1"; fi ;;
            -Qp) name=${2##*/}; echo "${name%-0.7.0-*} 0.7.0-1" ;;
            *) exit 2 ;;
        esac""")
        self.fake("vercmp", 'if [[ $1 == "$2" ]]; then echo 0; else echo 1; fi')
        calls = self.invoke("--local")
        self.assertIn("sudo pacman -U ./xmg-e20-dkms-0.7.0-1-x86_64.pkg.tar.zst\n", calls)
        self.assertNotIn("sudo pacman -U ./xmg-neo", calls)

    def test_published_command_validates_before_running(self):
        commands = [s for s in (ROOT / "INSTALL.md").read_text().splitlines() if s.startswith("bash -c '")]
        command, diagnostic = commands
        self.assertEqual(diagnostic, command + " --diagnose")
        self.assertIn(hashlib.sha256((ROOT / "setup.sh").read_bytes()).hexdigest(), command)
        self.assertIn("/releases/download/v0.7.0/", command)
        self.assertIn("installers.yml@refs/heads/main", command)
        self.assertIn("--certificate-oidc-issuer https://token.actions.githubusercontent.com", command)
        self.assertNotIn("| bash", command)
        for text in ((ROOT / name).read_text() for name in ("INSTALL.md", "README.md")):
            self.assertNotRegex(text, r"curl .+\|\s*bash")
            if (ROOT / "GUIDE.md").is_file():
                self.assertIn(command + "\n", text)
                self.assertIn(diagnostic + "\n", text)
        (self.bin / "rmdir").symlink_to(shutil.which("rmdir"))
        self.fake("bash", 'echo "approved $2"')
        self.fake("curl", '''
        case "$*" in
            *setup.sh.sigstore.json*) [[ $PROOF == yes ]] || exit 1; echo proof > "${!#}" ;;
            *) cat "$PAYLOAD" > "${!#}" ;;
        esac''')
        self.fake("cosign", '''
        [[ $1 == verify-blob && $2 == --bundle && -s $3 && -s ${!#} ]] || exit 1
        [[ $3 == "${!#}.sigstore.json" && $VERIFY == yes ]]''')
        for script, proof, verify, suffix, ok in (
                (ROOT / "setup.sh", "yes", "yes", "", True),
                (ROOT / "setup.sh", "yes", "yes", " --diagnose", True),
                (ROOT / "setup.sh", "yes", "no", "", False),
                (ROOT / "setup.sh", "no", "yes", "", False),
                (self.script, "yes", "yes", "", False)):
            with self.subTest(script=script, proof=proof, verify=verify, suffix=suffix):
                line = command.replace("mktemp -d /tmp/xmg.", f"mktemp -d {self.base}/verified.")
                result = subprocess.run(["/bin/bash", "-c", line.replace("bash -c '", "/bin/bash -c '", 1) + suffix],
                                        capture_output=True, text=True, timeout=5,
                                        env={"PATH": str(self.bin), "LOG": str(self.log),
                                             "PAYLOAD": str(script), "PROOF": proof, "VERIFY": verify})
                self.assertEqual(result.returncode == 0, ok, result.stderr)
                self.assertEqual("approved" in result.stdout, ok)
                if ok:
                    self.assertIn("approved" + suffix, result.stdout)
                self.assertFalse(list(self.base.glob("verified.*")))

    def test_installer_instructions_stop_on_verification_failure(self):
        doc = (ROOT / "INSTALL.md").read_text()
        start = doc.index("cosign verify-blob --bundle xmg-0.7.0.run.sigstore.json")
        snippet = doc[start:doc.index("\n```", start)]
        self.assertIn("installers.yml@refs/heads/main", snippet)
        self.assertIn("--certificate-oidc-issuer https://token.actions.githubusercontent.com", snippet)
        self.fake("bash", 'echo "approved $1"')
        (self.bin / "head").symlink_to(shutil.which("head"))
        template = (ROOT / "packaging/standalone.in").read_bytes()
        for code, version, ok in (("0", b"0.7.0", True), ("1", b"0.7.0", False), ("0", b"0.6.5", False)):
            (self.base / "xmg-0.7.0.run").write_bytes(template.replace(b"@VERSION@", version))
            result = subprocess.run(["/bin/bash", "-c", snippet], cwd=self.base, capture_output=True,
                                    text=True, timeout=5,
                                    env={"PATH": str(self.bin), "LOG": str(self.log), "VERIFY": code})
            self.assertEqual(result.returncode == 0, ok, result.stderr)
            self.assertEqual("approved ./xmg-0.7.0.run" in result.stdout, ok)

    def local_fixture(self):
        self.fake("install.sh", 'exit "${CHECK:-0}"', self.base)
        (self.base / "packaging").mkdir()
        with (self.base / "packages.sha256").open("w") as manifest:
            for name in ("./xmg-neo-e20-control-center-0.7.0-1-x86_64.pkg.tar.zst",
                         "./xmg-e20-dkms-0.7.0-1-x86_64.pkg.tar.zst",
                         "packaging/layout.py", "install.sh", "setup.sh", "diagnose.py"):
                file = self.base / name
                file.touch()
                manifest.write(f"{hashlib.sha256(file.read_bytes()).hexdigest()}  {name}\n")

    def test_local_install_uses_embedded_packages(self):
        self.local_fixture()
        calls = self.invoke("--local")
        self.assertIn("install.sh --check --driver\ninstall.sh --driver", calls)
        self.assertNotIn("curl ", calls)
        self.assertEqual(calls.count("dkms status"), 2)

    def test_local_rejects_modified_file_before_sudo(self):
        self.local_fixture()
        (self.base / "diagnose.py").write_text("changed")
        self.assertNotIn("sudo", self.invoke("--local", success=False))

    def test_local_requires_arch_bundle(self):
        calls = self.invoke("--local", success=False)
        self.assertNotIn("sudo", calls)
        self.assertNotIn("curl ", calls)

    def test_retry_running_app(self):
        self.fake("pacman", '[[ $2 != xmg-control-center ]] || exit 1; echo "$2 0.6.4-1"')
        self.fake("pgrep", 'if [[ ! -f "$BASE/running" ]]; then echo 1 > "$BASE/running"; exit 0; fi; exit 1')
        self.fake("vercmp", "echo 1")
        calls = self.invoke(answers="y\nn\n")
        self.assertIn("url_effective", calls)
        self.assertNotIn("sudo", calls)
