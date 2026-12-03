# CI and bootloader fabrication

The `CI` check on pull requests, pushes to `main` and the nightly schedule runs
`python3 .github/scripts/ci_host.py`. It covers formatting, host tests, strict
Clippy, the workspace tools and the partition generator tests. It produces no
microcontroller firmware images.

Select **Run workflow** in GitHub Actions on the branch to qualify that revision.
The manual run fabricates one C3 configuration and the S3 single-APP, multi-APP
and verified configurations. Each job checks the image and ELF budgets and
publishes a package labeled with the commit SHA. An artifact from another SHA
cannot qualify a candidate.

See the [bootloader documentation](../examples/bootloader/README.md) for the
fabrication command and operator-controlled hardware qualification. The existing
`ci_mcu.py --list` still inventories the earlier comprehensive MCU validation
commands. The bootloader build tools now require the resolved table and flash
capacity environment described in the bootloader documentation.
