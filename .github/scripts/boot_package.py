#!/usr/bin/env python3
"""Resolve an ESP-IDF table and package the generic second stage, without touching a board."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import zlib

import esp_geometry
from compile_mcu import CHIPS, check_boot_image
from verified_boot import PIN

ROOT = Path(__file__).resolve().parents[2]
PRIMARY_BOOTLOADER_OFFSET = 0
GEN_URL = "https://raw.githubusercontent.com/espressif/esp-idf/v6.0/components/partition_table/gen_esp32part.py"
GEN_SHA256 = "02f6c1c5f012393d47987ee64bc50ba319a2eda48cbcec754d8cfaf780cce529"


def run(*args, **kwargs):
    subprocess.run(args, cwd=ROOT, check=True, **kwargs)


def generator():
    from urllib.request import urlopen

    path = ROOT / "target/tools/gen_esp32part-v6.0.py"
    if not path.exists():
        with urlopen(GEN_URL, timeout=30) as reply:
            source = reply.read()
        if hashlib.sha256(source).hexdigest() != GEN_SHA256:
            raise ValueError("unexpected ESP-IDF partition generator SHA-256")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(source)
    if hashlib.sha256(path.read_bytes()).hexdigest() != GEN_SHA256:
        raise ValueError(f"unexpected partition generator SHA-256: {path}")
    return path


def resolve(tool, source, table, resolved, offset, flash_size):
    command = (sys.executable, tool, "--offset", hex(offset), "--flash-size", flash_size,
               "--primary-bootloader-offset", hex(PRIMARY_BOOTLOADER_OFFSET))
    run(*command, source, table)
    run(*command, table, resolved)
    with resolved.open() as stream:
        rows = csv.reader(line for line in stream if not line.startswith("#"))
        return {
            name: (kind, int(at, 0), esp_size(size))
            for name, kind, _, at, size, *_ in ([field.strip() for field in row] for row in rows if row)
        }


def catalog_env(table, flash_size):
    return {
        "IOBEWI_BOOT_PARTITION_TABLE": str(table.resolve()),
        "IOBEWI_BOOT_FLASH_BYTES": str(int(flash_size[:-2]) * 1024 * 1024),
    }


def esp_size(text):
    text = text.upper()
    if text.endswith("K"):
        return int(text[:-1], 0) * 1024
    if text.endswith("M"):
        return int(text[:-1], 0) * 1024 * 1024
    return int(text, 0)


def bootdata_record(name):
    label = name.encode("utf-8")
    if not 1 <= len(label) <= 16 or b"\0" in label:
        raise ValueError("bootdata requires a nonempty ESP-IDF partition label of at most 16 bytes")
    body = b"IBD1" + label.ljust(16, b"\0")
    return body + zlib.crc32(body).to_bytes(4, "little")


def elf_to_image(chip, flash_size, elf, image):
    run(sys.executable, "-m", "esptool", "--chip", chip, "elf2image", "--flash-mode", "dio",
        "--flash-size", flash_size, "--output", image, elf)


def write_plan(output, file, rows, sha, chip, flash_size):
    lines = [f"# commit {sha}, {chip}, flash {flash_size}", "# offset file bytes sha256"]
    for address, name in sorted(rows):
        data = (output / name).read_bytes()
        lines.append(f"{address:#x} {name} {len(data)} {hashlib.sha256(data).hexdigest()}")
    (output / file).write_text("\n".join(lines) + "\n")


def package(args):
    chip, flash_size = args.chip, args.flash_size
    source, output = args.csv.resolve(), args.output.resolve()
    offset = esp_geometry.table_offset()
    limits = esp_geometry.limits(chip, offset)
    if args.verified and limits["verified"] is None:
        raise ValueError("this geometry has no supported verified boot budget")
    if args.verified and args.markers:
        raise ValueError("qualification markers are unsigned; verified builds only package the second stage")
    output.mkdir(parents=True, exist_ok=True)
    table = output / "partitions.bin"
    parts = resolve(args.partition_tool.resolve() if args.partition_tool else generator(), source, table,
                    output / "partitions-resolved.csv", offset, flash_size)
    shutil.copyfile(source, output / "partitions.csv")
    env = dict(os.environ, **catalog_env(table, flash_size))
    if args.nominal:
        env["IOBEWI_BOOT_NOMINAL_APP"] = args.nominal
    else:
        env.pop("IOBEWI_BOOT_NOMINAL_APP", None)
    if args.verified and args.test_pin:
        env.update(IOBEWI_BOOT_PINNED_KEYS=PIN, IOBEWI_BOOT_PRODUCT="iobewi-ota-sys", IOBEWI_BOOT_VARIANTS="0,1")
    compiler, target = CHIPS[chip]
    cargo = ["cargo", f"+{compiler}", "build", "-Z", "build-std=core,alloc", "--target", target,
             "-p", "iobewi-esp-bootloader"]
    target_dir = (ROOT / os.environ.get("CARGO_TARGET_DIR", "target")).resolve() / target
    features = f"{chip},verified-boot" if args.verified else chip
    run(*cargo, "--features", features, "--profile", "bootloader", "--bin", "iobewi-esp-bootloader", env=env)
    boot_elf = output / "bootloader.elf"
    shutil.copyfile(target_dir / "bootloader/iobewi-esp-bootloader", boot_elf)
    elf_to_image(chip, flash_size, boot_elf, output / "bootloader.bin")
    check_boot_image(chip, output / "bootloader.bin", boot_elf, "verified" if args.verified else "unsigned")
    if table.read_bytes().rstrip(b"\xff") not in (output / "bootloader.bin").read_bytes():
        raise ValueError("packaged partition table is not embedded in the linked bootloader")
    sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    rows = [(PRIMARY_BOOTLOADER_OFFSET, "bootloader.bin"), (offset, "partitions.bin")]
    if args.markers:
        _, bootdata, bootdata_size = parts["bootdata"]
        (output / "bootdata-blank.bin").write_bytes(b"\xff" * bootdata_size)
        rows.append((bootdata, "bootdata-blank.bin"))
        for index, (name, (kind, at, size)) in enumerate(parts.items()):
            if kind not in ("app", "0x0"):
                continue
            run(*cargo, "--features", chip, "--release", "--example", "boot_marker",
                env=dict(env, IOBEWI_BOOT_MARKER=name))
            label = f"app-{index}"
            elf = output / f"{label}.elf"
            image = output / f"{label}.bin"
            shutil.copyfile(target_dir / "release/examples/boot_marker", elf)
            elf_to_image(chip, flash_size, elf, image)
            run("cargo", "run", "--quiet", "-p", "iobewi-esp-boot", "--example", "validate_image",
                "--features", chip, "--", image, f"{at:x}", f"{size:x}")
            rows.append((at, image.name))
            selector = f"bootdata-{label}.bin"
            (output / selector).write_bytes(bootdata_record(name).ljust(bootdata_size, b"\xff"))
            write_plan(output, f"select-{label}.txt", [(bootdata, selector)], sha, chip, flash_size)
            print(f"{label}: {name} at {at:#x}", flush=True)
    write_plan(output, "flash-plan.txt", rows, sha, chip, flash_size)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--chip", required=True, choices=CHIPS)
    parser.add_argument("--csv", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--flash-size", default="4MB", choices=[f"{1 << i}MB" for i in range(5)])
    parser.add_argument("--partition-tool", type=Path)
    parser.add_argument("--nominal")
    parser.add_argument("--verified", action="store_true")
    parser.add_argument("--test-pin", action="store_true")
    parser.add_argument("--markers", action="store_true")
    args = parser.parse_args()
    try:
        package(args)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
