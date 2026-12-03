"""Verify the automatic gate and that image fabrication requires manual dispatch."""
import pathlib
import subprocess
import sys

import yaml

scripts = pathlib.Path(__file__).resolve().parent
for result in ("success", "failure", "cancelled", "skipped", ""):
    code = subprocess.run([sys.executable, scripts / "ci_gate.py"], env={"HOST": result},
                          capture_output=True).returncode
    assert code == (0 if result == "success" else 1), result
assert subprocess.run([sys.executable, scripts / "ci_gate.py"], env={}, capture_output=True).returncode == 1

workflow = yaml.safe_load((scripts.parent / "workflows/ci.yml").read_text())
jobs = workflow["jobs"]
assert set(jobs) == {"host", "fabrication", "gate"}
assert jobs["host"]["if"] == "github.event_name != 'workflow_dispatch'"
assert jobs["fabrication"]["if"] == "github.event_name == 'workflow_dispatch'"
assert jobs["gate"]["needs"] == ["host"]
assert jobs["gate"]["if"] == "always() && github.event_name != 'workflow_dispatch'"
assert jobs["gate"]["steps"][-1]["env"] == {"HOST": "${{ needs.host.result }}"}
print("Automatic gate and manual fabrication wiring passed")
