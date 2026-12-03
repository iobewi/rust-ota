#[path = "../../arch/esp32/boot/src/catalog_layout.rs"]
mod catalog_layout;

use std::{env, fs, path::PathBuf};

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();

    // The memory map is a SoC fact: the linker scripts live with the arch code
    // (`arch/esp32/boot/linker`), the bootloader only selects one.
    let linker = if std::env::var_os("CARGO_FEATURE_ESP32C3").is_some() {
        "iobewi-esp-boot-esp32c3.x"
    } else if std::env::var_os("CARGO_FEATURE_ESP32S3").is_some() {
        "iobewi-esp-boot-esp32s3.x"
    } else {
        panic!("no supported ESP boot target feature selected");
    };

    let search = format!("{dir}/../../arch/esp32/boot/linker");
    println!("cargo:rustc-link-search={search}");
    println!("cargo:rustc-link-arg-bin=iobewi-esp-bootloader=-T{linker}");
    println!("cargo:rustc-link-arg-examples=-Tlinkall.x");
    println!("cargo:rerun-if-changed={search}/{linker}");

    partition_catalog();
    println!("cargo:rerun-if-changed=../../arch/esp32/boot/src/catalog_layout.rs");
    verified_boot_config();
}

/// Consume exactly the generated ESP-IDF artifact that will be shipped with this binary.
fn partition_catalog() {
    use iobewi_esp_partitions::{geometry, raw};
    use std::fmt::Write;

    const TABLE: &str = "IOBEWI_BOOT_PARTITION_TABLE";
    const FLASH: &str = "IOBEWI_BOOT_FLASH_BYTES";
    const NOMINAL: &str = "IOBEWI_BOOT_NOMINAL_APP";
    for key in [TABLE, FLASH, NOMINAL, "IOBEWI_BOOT_MARKER"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let input = PathBuf::from(
        env::var_os(TABLE).expect("set IOBEWI_BOOT_PARTITION_TABLE to the resolved partitions.bin"),
    );
    assert!(input.is_absolute(), "{TABLE} must be an absolute path");
    println!("cargo:rerun-if-changed={}", input.display());
    let table = fs::read(input).expect("could not read resolved partitions.bin");
    assert_eq!(table.len(), raw::MAX_LEN, "invalid partition table length");
    let end = table
        .chunks_exact(32)
        .take_while(|entry| entry.starts_with(&[0xaa, 0x50]))
        .count()
        * 32;
    assert!(
        end < table.len() && table[end..].starts_with(&[0xeb, 0xeb]),
        "missing ESP-IDF partition table MD5 record"
    );
    let end = end + 32;
    assert!(
        table[end..].iter().all(|&b| b == 0xff),
        "unexpected bytes after partition table MD5 record"
    );
    let flash: u32 = env::var(FLASH)
        .expect("set IOBEWI_BOOT_FLASH_BYTES to the flash capacity in decimal bytes")
        .parse()
        .expect("invalid flash capacity");
    assert!(
        (1 << 20..=16 << 20).contains(&flash) && flash.is_power_of_two(),
        "flash capacity must be 1, 2, 4, 8 or 16 MiB for the current ROM adapter"
    );
    let bootdata = catalog_layout::validate_layout(&table, flash, geometry::TABLE_OFFSET)
        .expect("invalid resolved partition layout");
    let apps: Vec<_> = raw::entries(&table)
        .unwrap()
        .filter(|entry| entry.kind == 0)
        .collect();
    let nominal = match env::var(NOMINAL) {
        Ok(name) => apps
            .iter()
            .position(|app| app.label == name)
            .expect("configured nominal APP not found"),
        Err(env::VarError::NotPresent) if apps.len() == 1 => 0,
        Err(_) => panic!("set {NOMINAL} to an APP label when there is more than one APP"),
    };
    let mut code = format!(
        "pub const FLASH_BYTES: u32 = {flash};\npub const BOOTDATA_OFFSET: u32 = {bootdata};\npub const NOMINAL: usize = {nominal};\npub const TABLE: &[u8] = include_bytes!(\"catalog-table.bin\");\npub static APPS: &[App] = &[\n"
    );
    for app in apps {
        writeln!(
            code,
            "    App {{ name: {:?}, partition: Partition {{ offset: {}, size: {} }} }},",
            app.label, app.offset, app.size
        )
        .unwrap();
    }
    code.push_str("];\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("catalog-table.bin"), &table[..end]).unwrap();
    fs::write(out.join("catalog.rs"), code).unwrap();
}

/// What a verified bootloader trusts is fixed when it is built: the SHA-256 of each pinned key
/// encoding (1 to 3), the product tag, the allowed hardware variants and a minimum security
/// version. Nothing has a default: a verified bootloader that trusts nothing, or that was
/// configured by accident, must not build.
fn verified_boot_config() {
    for name in [
        "IOBEWI_BOOT_PINNED_KEYS",
        "IOBEWI_BOOT_PRODUCT",
        "IOBEWI_BOOT_VARIANTS",
        "IOBEWI_BOOT_MIN_SECURITY_VERSION",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if env::var_os("CARGO_FEATURE_VERIFIED_BOOT").is_none() {
        return;
    }
    let need = |name: &str| {
        env::var(name).unwrap_or_else(|_| panic!("`verified-boot` needs {name} at build time"))
    };
    let pins: Vec<[u8; 32]> = need("IOBEWI_BOOT_PINNED_KEYS")
        .split(',')
        .map(|hex| {
            let hex = hex.trim();
            assert!(
                hex.len() == 64,
                "a pin is 64 hex digits (SHA-256 of the key encoding)"
            );
            let mut pin = [0u8; 32];
            for (i, byte) in pin.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("pin is hexadecimal");
            }
            assert!(
                pin != [0u8; 32],
                "an all-zero pin is a placeholder, not a key"
            );
            pin
        })
        .collect();
    assert!((1..=3).contains(&pins.len()), "pin 1 to 3 keys");
    let product = need("IOBEWI_BOOT_PRODUCT");
    assert!(
        (1..=16).contains(&product.len()) && product.bytes().all(|b| (0x21..=0x7e).contains(&b)),
        "product tag: 1 to 16 printable ASCII characters"
    );
    let variants: Vec<u16> = need("IOBEWI_BOOT_VARIANTS")
        .split(',')
        .map(|v| v.trim().parse().expect("variants are decimal u16 values"))
        .collect();
    assert!(
        (1..=4).contains(&variants.len()),
        "allow 1 to 4 hardware variants"
    );
    let min_security: u32 = env::var("IOBEWI_BOOT_MIN_SECURITY_VERSION")
        .map(|v| {
            v.trim()
                .parse()
                .expect("minimum security version is a decimal u32")
        })
        .unwrap_or(0);

    let pins_src: String = pins
        .iter()
        .map(|p| format!("{:?},", p))
        .collect::<Vec<_>>()
        .join("");
    let variants_src: String = variants.iter().map(|v| format!("{v},")).collect();
    let source = format!(
        "pub static PINS: [[u8; 32]; {}] = [{}];\n\
         pub const PRODUCT: &str = {:?};\n\
         pub static VARIANTS: [u16; {}] = [{}];\n\
         pub const MIN_SECURITY_VERSION: u32 = {};\n",
        pins.len(),
        pins_src,
        product,
        variants.len(),
        variants_src,
        min_security
    );
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("verified_config.rs");
    fs::write(out, source).unwrap();
}
