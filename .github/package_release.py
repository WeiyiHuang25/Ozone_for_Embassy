"""Create and smoke-test the native download for a tagged release."""
import os
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
host = {"Linux": "linux-x86_64", "Windows": "windows-amd64"}[platform.system()]
if sys.argv[1:] != [host] or platform.machine().lower() not in {"x86_64", "amd64"}:
    sys.exit("Build this package on the matching native x86-64 host.")

version = re.search(r'^version = "(.*?)"$', (ROOT / "analyzer/Cargo.toml").read_text(), re.M)[1]
tag = os.environ.get("GITHUB_REF_NAME", f"v{version}")
if tag != f"v{version}":
    sys.exit("The tag must match the analyzer package version.")

windows = host == "windows-amd64"
exe = "embassy-elf.exe" if windows else "embassy-elf"
name = f"Ozone-for-Embassy-{tag}-{host}"
dist = ROOT / "dist"
dist.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory() as tmp:
    package = Path(tmp) / name
    (package / "bin").mkdir(parents=True)
    binary = package / "bin" / exe
    shutil.copy2(ROOT / "analyzer/target/release" / exe, binary)
    subprocess.run([str(binary), "--help"], check=True)
    shutil.copy2(ROOT / "README.md", package)
    shutil.copytree(ROOT / "ozone", package / "ozone")
    example = package / "examples/two-awaits"
    shutil.copytree(ROOT / "examples/two-awaits", example,
                    ignore=shutil.ignore_patterns("target", "*.jdebug.user"))
    project = example / "two-awaits.jdebug"
    script = project.read_text(encoding="utf-8")
    old = "$(ProjectDir)/../../analyzer/target/release/embassy-elf"
    if script.count(old) != 2:
        sys.exit("Expected the example to reference the analyzer and viewer.")
    project.write_text(script.replace(old, f"$(ProjectDir)/../../bin/{exe}"), encoding="utf-8")

    if windows:
        with zipfile.ZipFile(dist / f"{name}.zip", "w", zipfile.ZIP_DEFLATED) as archive:
            for path in sorted(package.rglob("*")):
                if path.is_file():
                    archive.write(path, path.relative_to(tmp))
    else:
        with tarfile.open(dist / f"{name}.tar.gz", "w:gz") as archive:
            archive.add(package, arcname=name)
