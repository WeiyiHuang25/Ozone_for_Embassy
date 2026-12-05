"""Exercise same-path rebuilds using the public analyzer entry point and a real Cargo project."""
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def check(project):
    elf = project / "target/thumbv7em-none-eabihf/debug/two-awaits"
    script = project / "target/ozone/Embassy.generated.js"
    source = project / "src/main.rs"

    def build(*options):
        subprocess.run(["cargo", "build", "--locked", *options], cwd=project, check=True,
                       env={**os.environ, "CARGO_TARGET_DIR": str(project / "target")})

    binary = ROOT / "analyzer/target/release" / ("embassy-elf.exe" if os.name == "nt" else "embassy-elf")

    def analyze(status):
        result = subprocess.run([binary, elf, script])
        assert result.returncode == status, (result.returncode, status)
        body = script.read_text().split("function imageCatalog() {\n  return ", 1)[1]
        return json.loads(body.split(";\n", 1)[0])

    def worker_sites(index):
        pool = next(p for p in index["pools"] if p["name"].endswith("::worker"))
        return sorted(v for v in pool["awaitMap"]["sites"].values() if "main.rs:" in v)

    build()
    def project_index(mode, status):
        result = subprocess.run([binary, mode, project, script])
        assert result.returncode == status, (mode, result.returncode, status)

    project_index("--project-open", 32)
    binding = script.with_suffix(".project.json")
    assert Path(json.loads(binding.read_text())).samefile(project / "two-awaits.jdebug")
    # A new sibling after opening must not change the choice or prompt during a download.
    (project / "another.jdebug").write_text("void OnProjectLoad() {}")
    project_index("--project-refresh", 96)
    first = analyze(96)
    assert analyze(96) == first
    smart = script.with_suffix(".smartview.js")
    smart.write_text("// Interrupted SmartView output\n")
    assert analyze(32) == first
    assert analyze(96) == first
    panel = script.with_suffix(".panel.js")
    assert "function panelMode() { return true; }" in panel.read_text()
    panel.write_text("// Interrupted panel export plugin\n")
    assert analyze(32) == first
    assert analyze(96) == first
    source.write_text(source.read_text().replace("    FIRST.wait().await;", "\n    FIRST.wait().await;"))
    build()
    project_index("--project-refresh", 32)
    second = analyze(96)
    assert first["sha256"] != second["sha256"]
    for old, new in zip(worker_sites(first), worker_sites(second), strict=True):
        path, line = old.rsplit(":", 1)
        assert new == f"{path}:{int(line) + 1}"
    assert len(worker_sites(second)) == 2
    original = elf.read_bytes()
    for version, expected in [(b"0.99.9", "0.99.9"), (b"X.XX.X", "unknown")]:
        elf.write_bytes(original.replace(b"embassy-executor-0.10.0", b"embassy-executor-" + version))
        unknown = analyze(33)
        assert unknown["version"] == expected and unknown["parser"] == "0.10.0"
        assert worker_sites(unknown) == worker_sites(second)
    elf.write_bytes(original)
    build("--config", 'profile.dev.strip="debuginfo"')
    stripped = analyze(34)
    assert stripped["layout"] is None and stripped["pools"] == []
    assert analyze(98) == stripped
    elf.write_bytes(original)
    assert analyze(32) == second
    print("Passed same-path rebuild, cache, version fallback, missing DWARF and recovery.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        project = Path(work) / "two-awaits"
        shutil.copytree(ROOT / "examples/two-awaits", project,
                        ignore=shutil.ignore_patterns("target", "*.jdebug.user"))
        check(project)
