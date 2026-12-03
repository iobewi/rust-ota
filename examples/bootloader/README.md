# IOBEWI ESP32 second stage

The bootloader selects an application, validates its ESP image, copies RAM segments,
maps flash segments, and jumps to its entry point. The resolved ESP-IDF `partitions.csv`
is authoritative. Every APP entry is included in the catalog regardless of subtype.
DATA entries stay outside it. Use the same `partitions.bin` to compile and flash the
bootloader. Boot stops on a mismatch, including changes to flags or the table MD5 record.

The CSV may explicitly include the ESP-IDF `bootloader,primary` and
`partition_table,primary` rows. The primary bootloader occupies the region
starting at `0x0`; the primary table occupies its configured 4 KiB sector.
The bootloader compares these rows as part of the compiled table. Keep the
primary rows implicit for applications using the pinned legacy ConfigSpace
reader, which reserves those addresses independently.

## Persistent selection

Every CSV needs a DATA partition named `bootdata` (at least one 4 KiB sector). Give
it any DATA subtype appropriate for the layout. Reserve it at first installation
so changing the destination later only needs a write to this partition. The second
stage never writes it. The first 24 bytes form the selector, with the following layout:

| Offset | Bytes | Contents |
|---|---:|---|
| `0x00` | 4 | ASCII `IBD1` |
| `0x04` | 16 | Exact ESP-IDF partition label, with trailing zero padding for a shorter name |
| `0x14` | 4 | Little-endian CRC-32 (zlib, initial value zero) of the preceding 20 bytes |

An erased record (24 bytes of `0xff`) selects the only APP or the explicit nominal
APP for a multi-APP build. Malformed records, unrecognized names and refused images
halt with a diagnostic. The rest of the sector is reserved. The CRC detects damaged
selection records. Image trust remains the job of the existing verified profile.

The ESP image structure rules and IAP1 proof format are unchanged. The final
sector of each APP remains reserved for its proof. The verified build uses the
existing pinned-key configuration and refuses an APP without an accepted IAP1 proof.
ConfigSpace remains an application concern. The historical BOOT v2 transaction
code and codecs remain available to their existing callers.

## Fabricate a bootloader

For an S3 developer build with the `esp` Rust toolchain and `esptool==5.5.0`:

```sh
python3 .github/scripts/boot_package.py --chip esp32s3 \
  --csv examples/bootloader/partitions/multi.csv --nominal alpha \
  --output target/boot-package --markers
```

The packaging tool runs the ESP-IDF v6.0 partition generator and validates the
second-stage size and linker memory after building. `--flash-size` declares the
capacity encoded in the second-stage image header (1, 2, 4, 8 or 16 MiB with
the current ROM adapter). Confirm the physical flash
capacity independently before using a flash plan. The optional `--partition-tool`
points at a local ESP-IDF generator. The packaging tool otherwise fetches the pinned
script and checks its SHA-256. A direct Cargo build requires the absolute resolved
table path in `IOBEWI_BOOT_PARTITION_TABLE`, decimal `IOBEWI_BOOT_FLASH_BYTES` and,
for multiple APP entries, `IOBEWI_BOOT_NOMINAL_APP`. Use the same table offset for
packaging and firmware through `ESP_BOOTLOADER_ESP_IDF_CONFIG_PARTITION_TABLE_OFFSET`.

The `verified-boot` feature also requires `IOBEWI_BOOT_PINNED_KEYS`,
`IOBEWI_BOOT_PRODUCT` and `IOBEWI_BOOT_VARIANTS`. The manual `s3-verified` build uses a
public test pin and packages the bootloader for size and link checks. Application
proofs for a signed development installation use the existing IAP1 tooling.

## Qualification

The automatic CI runs the host tests. In Actions, run **Build bootloader** on the
candidate branch and choose the desired C3 or S3 configuration. Compare the SHA in the workflow
and flash plan to the candidate before reusing a result. The workflow never accesses
hardware. The test packages for S3 contain distinct unsigned marker applications.

With operator authorization on a development board, follow `flash-plan.txt` for
an initial installation. Check the `boot marker:` line for the nominal partition.
On the multi-APP layout, use the appropriate `select-app-*.txt` plan to write
only `bootdata`, reboot, and verify the corresponding marker. Use the blank
`bootdata` file at the same address to verify a return to the nominal APP. Record
the board, physical flash capacity, candidate SHA, package and serial traces.

The earlier OTA scenario packaging documented under `examples/ota-system` and
`examples/ota-supervised` describes the historical `otadata` bootloader. Use the
revision matching those scenarios when reproducing their historical hardware runs.
