"""Verify the automatic gate and that image fabrication requires manual dispatch."""
import os
import pathlib
import subprocess
import sys
import tempfile

import yaml

scripts = pathlib.Path(__file__).resolve().parent
for result in ("success", "failure", "cancelled", "skipped", ""):
    code = subprocess.run([sys.executable, scripts / "ci_gate.py"], env={"HOST": result},
                          capture_output=True).returncode
    assert code == (0 if result == "success" else 1), result
assert subprocess.run([sys.executable, scripts / "ci_gate.py"], env={}, capture_output=True).returncode == 1

workflows = scripts.parent / "workflows"
workflow = yaml.load((workflows / "ci.yml").read_text(), Loader=yaml.BaseLoader)
jobs = workflow["jobs"]
assert set(workflow["on"]) == {"pull_request", "push", "schedule"}
assert set(jobs) == {"host", "gate"}
assert jobs["gate"]["needs"] == ["host"]
assert jobs["gate"]["if"] == "always()"
assert jobs["gate"]["steps"][-1]["env"] == {"HOST": "${{ needs.host.result }}"}

build = yaml.load((workflows / "build-bootloader.yml").read_text(), Loader=yaml.BaseLoader)
assert set(build["on"]) == {"workflow_dispatch"}
config = build["on"]["workflow_dispatch"]["inputs"]["configuration"]
assert config["type"] == "choice"
expected = {
    "s3-single": ("esp32s3", "single", "0x8000", "--markers"),
    "s3-multi": ("esp32s3", "multi", "0x8000", "--markers --nominal alpha"),
    "s3-verified": ("esp32s3", "multi", "0x10000", "--verified --test-pin --nominal alpha"),
    "c3-single": ("esp32c3", "single", "0x8000", ""),
    "s3-mcu-checks": ("esp32s3", "", "0x8000", ""),
    "c3-mcu-checks": ("esp32c3", "", "0x8000", ""),
}
assert set(config["options"]) == set(expected)
assert config["default"] in expected
steps = build["jobs"]["bootloader"]["steps"]
selector = next(step["run"] for step in steps if step.get("id") == "config")
for name, values in expected.items():
    with tempfile.TemporaryDirectory() as tmp:
        output = pathlib.Path(tmp) / "output"
        subprocess.run(["bash", "-c", selector],
                       env=dict(os.environ, CONFIGURATION=name, GITHUB_OUTPUT=str(output)),
                       check=True)
        actual = dict(line.split("=", 1) for line in output.read_text().splitlines())
        assert actual == dict(zip(("chip", "layout", "offset", "args"), values)), (name, actual)
invalid = subprocess.run(["bash", "-c", selector], env=dict(os.environ, CONFIGURATION="unknown"),
                         capture_output=True)
assert invalid.returncode != 0
suite = next(step for step in steps if step.get("name") == "Run the MCU validation suite")
assert "ci_mcu.py" in suite["run"]
assert suite["if"] == "steps.config.outputs.layout == ''"
assert steps[-1]["if"] == "steps.config.outputs.layout != ''"
assert steps[-1]["with"]["name"] == "boot-${{ github.sha }}-${{ inputs.configuration }}"
print("Automatic gate and independent manual build configurations passed")
