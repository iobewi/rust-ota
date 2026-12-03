# CI and bootloader fabrication

The `CI` check on pull requests, pushes to `main` and the nightly schedule runs
`python3 .github/scripts/ci_host.py`. It covers formatting, host tests, strict
Clippy, the workspace tools and the partition generator tests. It produces no
microcontroller firmware images.

In GitHub Actions, select **Build bootloader**, then **Run workflow**. Choose the
branch to qualify and one configuration per run:

| Configuration | Output |
|---|---|
| `s3-single` | ESP32-S3 with one APP and a marker application |
| `s3-multi` | ESP32-S3 with five APPs and marker applications |
| `s3-verified` | Verified ESP32-S3 bootloader with the wide table and a test pin |
| `c3-single` | ESP32-C3 reference bootloader with one APP |

Each run checks the image and ELF budgets, and publishes a package labeled with
the configuration and commit SHA. Use packages from the candidate SHA for
qualification.

See the [bootloader documentation](../examples/bootloader/README.md) for the
fabrication command and operator-controlled hardware qualification. The existing
`ci_mcu.py --list` still inventories the earlier comprehensive MCU validation
commands. The bootloader build tools now require the resolved table and flash
capacity environment described in the bootloader documentation.
