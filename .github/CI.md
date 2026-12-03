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
| `s3-mcu-checks` | ESP32-S3 MCU validation suite |
| `c3-mcu-checks` | ESP32-C3 MCU validation suite, including verified boot |

The four package choices check image and ELF budgets and publish a package
labeled with the configuration and commit SHA. Use packages from the candidate
SHA for qualification. The two MCU suite choices run build checks, the console
matrix, and verified-boot backends without publishing a package.

See the [bootloader documentation](../examples/bootloader/README.md) for the
fabrication command and operator-controlled hardware qualification. The same MCU suite
runs locally with `python3 .github/scripts/ci_mcu.py --chip esp32s3` or
`--chip esp32c3`. It generates its own reference partition table for each
geometry and passes the result to the bootloader builds. Use `--list` to print
its command inventory.
