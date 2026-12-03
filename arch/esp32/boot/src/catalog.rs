//! Compiled APP destinations and the persistent bootdata selector.

use iobewi_firmware_layout::domain_a::Partition;

pub const BOOTDATA_LEN: usize = 24;

pub struct App {
    pub name: &'static str,
    pub partition: Partition,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SelectionError {
    InvalidRecord,
    UnknownApp,
}

/// Validate the resolved artifact before it is embedded by the build script.
pub fn validate_layout(table: &[u8], flash: u32, table_offset: u32) -> Result<u32, &'static str> {
    use iobewi_esp_partitions::raw;
    use iobewi_firmware_layout::{Region, validate_regions};

    const SECTOR: u32 = 0x1000;
    let first = table_offset
        .checked_add(SECTOR)
        .ok_or("partition table offset overflow")?;
    let entries = || raw::entries(table).map_err(|_| "invalid ESP-IDF entries");
    let mut regions = [Region { offset: 0, size: 0 }; raw::MAX_LEN / 32];
    let mut count = 0;
    let mut bootdata = None;
    let mut has_app = false;
    for (index, entry) in entries()?.enumerate() {
        if entry.label.is_empty()
            || entries()?
                .take(index)
                .any(|other| other.label == entry.label)
        {
            return Err("empty or duplicate partition name");
        }
        match (entry.kind, entry.subtype) {
            (0x02, 0) => {
                if entry.offset != 0 || entry.size != table_offset {
                    return Err(
                        "primary bootloader must occupy the region before the partition table",
                    );
                }
            }
            (0x03, 0) => {
                if entry.offset != table_offset || entry.size != SECTOR {
                    return Err("primary partition table must occupy its configured sector");
                }
            }
            _ if entry.offset < first => {
                return Err("partition starts before the first usable sector");
            }
            _ => {}
        }
        regions[index] = Region {
            offset: entry.offset,
            size: entry.size as usize,
        };
        count += 1;
        if entry.label == "bootdata" {
            if entry.kind != 1 || entry.size < 0x1000 {
                return Err("bootdata must be a DATA partition of at least one sector");
            }
            bootdata = Some(entry.offset);
        }
        if entry.kind == 0 {
            if !entry.offset.is_multiple_of(0x10000) || entry.size <= 0x1000 {
                return Err("APP alignment or size invalid (including its reserved proof sector)");
            }
            has_app = true;
        }
    }
    validate_regions(&regions[..count], flash, SECTOR).map_err(|_| "invalid partition region")?;
    if !has_app {
        return Err("at least one APP partition is required");
    }
    bootdata.ok_or("missing required DATA partition bootdata")
}

/// The first 24 bytes of bootdata are either erased or contain the versioned
/// marker, an ESP32 partition label padded with zeros, and a little-endian CRC.
/// The bootloader reads this record without modifying flash.
pub fn select<'a>(
    apps: &'a [App],
    nominal: usize,
    record: &[u8; BOOTDATA_LEN],
) -> Result<&'a App, SelectionError> {
    if *record == [0xff; BOOTDATA_LEN] {
        return Ok(&apps[nominal]);
    }
    let (body, stored_crc) = record.split_at(20);
    if &body[..4] != b"IBD1" || iobewi_firmware_boot::crc32_le(0, body).to_le_bytes() != stored_crc
    {
        return Err(SelectionError::InvalidRecord);
    }
    let label = &body[4..];
    let len = label.iter().position(|&b| b == 0).unwrap_or(label.len());
    if len == 0 || label[len..].iter().any(|&b| b != 0) {
        return Err(SelectionError::InvalidRecord);
    }
    apps.iter()
        .find(|app| app.name.as_bytes() == &label[..len])
        .ok_or(SelectionError::UnknownApp)
}

/// Match the entire useful area of the physical table, including flags, MD5
/// and erased padding. The generated copy omits the erased suffix to save RAM.
pub fn matches_table(flash: &[u8], expected: &[u8]) -> bool {
    flash.len() == iobewi_esp_partitions::raw::MAX_LEN
        && flash
            .strip_prefix(expected)
            .is_some_and(|tail| tail.iter().all(|&b| b == 0xff))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn app(name: &'static str) -> App {
        App {
            name,
            partition: Partition {
                offset: 0x20000,
                size: 0x10000,
            },
        }
    }

    const APPS: [App; 5] = [
        app("factory"),
        app("ota_3"),
        app("radio"),
        app("0123456789abcdef"),
        app("test"),
    ];

    fn record(name: &[u8]) -> [u8; BOOTDATA_LEN] {
        let mut bytes = [0; BOOTDATA_LEN];
        bytes[..4].copy_from_slice(b"IBD1");
        bytes[4..4 + name.len()].copy_from_slice(name);
        let crc = iobewi_firmware_boot::crc32_le(0, &bytes[..20]);
        bytes[20..].copy_from_slice(&crc.to_le_bytes());
        bytes
    }

    #[test]
    fn name_does_not_depend_on_order_or_number_of_apps() {
        for count in [1, 2, 3, 5] {
            let apps = &APPS[..count];
            assert_eq!(
                select(apps, count - 1, &[0xff; BOOTDATA_LEN]).unwrap().name,
                apps[count - 1].name
            );
            for app in apps {
                let request = record(app.name.as_bytes());
                assert_eq!(select(apps, count - 1, &request).unwrap().name, app.name);
            }
        }
        assert_eq!(
            select(&APPS[1..], 0, &record(b"radio")).unwrap().name,
            "radio"
        );
    }

    #[test]
    fn unknown_and_damaged_records_are_refused() {
        assert!(matches!(
            select(&APPS, 0, &record(b"config")),
            Err(SelectionError::UnknownApp)
        ));
        assert!(matches!(
            select(&APPS, 0, &record(b"ota\0x")),
            Err(SelectionError::InvalidRecord)
        ));
        let mut damaged = record(b"factory");
        damaged[4] ^= 1;
        assert!(matches!(
            select(&APPS, 0, &damaged),
            Err(SelectionError::InvalidRecord)
        ));
    }

    #[test]
    fn the_selected_region_reports_an_absent_image() {
        use iobewi_firmware_image::esp::{self, ImageError, MemoryMap, Read, Verify};

        struct EmptyFlash(u32);
        impl Read for EmptyFlash {
            fn read(&mut self, offset: u32, out: &mut [u8]) -> Result<(), ()> {
                assert_eq!(offset, self.0);
                out.fill(0xff);
                Ok(())
            }
        }
        let apps = [
            app("nominal"),
            App {
                name: "empty",
                partition: Partition {
                    offset: 0x30000,
                    size: 0x10000,
                },
            },
        ];
        let selected = select(&apps, 0, &record(b"empty")).unwrap().partition;
        let map = MemoryMap {
            chip_id: 9,
            drom: 0..0,
            irom: 0..0,
            iram: 0..0,
            dram: 0..0,
            rtc: 0..0,
            sram_alias_offset: 0,
            boot_window: 0..0,
            mmu_page: 0x10000,
        };
        assert!(matches!(
            esp::validate(
                &mut EmptyFlash(0x30000),
                selected.offset,
                selected.usable_size(),
                &map,
                Verify::Structure
            ),
            Err(ImageError::BadMagic(0xff))
        ));
    }

    #[test]
    fn requires_distinct_apps_and_a_valid_bootdata_region() {
        fn entry(name: &[u8], kind: u8, offset: u32) -> [u8; 32] {
            let mut entry = [0; 32];
            entry[..4].copy_from_slice(&[0xaa, 0x50, kind, 0x77]);
            entry[4..8].copy_from_slice(&offset.to_le_bytes());
            entry[8..12].copy_from_slice(&0x2000u32.to_le_bytes());
            entry[12..12 + name.len()].copy_from_slice(name);
            entry
        }
        let app = entry(b"alpha", 0, 0x10000);
        let data = entry(b"bootdata", 1, 0x9000);
        let check =
            |entries: &[[u8; 32]]| validate_layout(entries.as_flattened(), 0x400000, 0x8000);
        assert_eq!(check(&[data, app]), Ok(0x9000));
        assert!(check(&[app, data, entry(b"alpha", 1, 0x20000)]).is_err());
        assert!(check(&[app, data, entry(b"config", 1, 0xa000)]).is_err());
        assert!(check(&[app, entry(b"bootdata", 0, 0x20000)]).is_err());
        assert!(check(&[entry(b"alpha", 0, 0x11000), data]).is_err());
        assert!(check(&[entry(b"alpha", 0, 0x400000), data]).is_err());
        assert!(check(&[app]).is_err());
        assert!(check(&[data]).is_err());
    }

    #[test]
    fn primary_entries_must_match_the_reserved_regions() {
        fn entry(name: &[u8], kind: u8, subtype: u8, offset: u32, size: u32) -> [u8; 32] {
            let mut entry = [0; 32];
            entry[..4].copy_from_slice(&[0xaa, 0x50, kind, subtype]);
            entry[4..8].copy_from_slice(&offset.to_le_bytes());
            entry[8..12].copy_from_slice(&size.to_le_bytes());
            entry[12..12 + name.len()].copy_from_slice(name);
            entry
        }

        for offset in [0x8000, 0x10000] {
            let boot = entry(b"loader", 2, 0, 0, offset);
            let table = entry(b"table", 3, 0, offset, 0x1000);
            let data = entry(b"bootdata", 1, 0x42, offset + 0x1000, 0x1000);
            let app = entry(b"factory", 0, 0, 0x20000, 0x40000);
            let check =
                |entries: &[[u8; 32]]| validate_layout(entries.as_flattened(), 0x400000, offset);
            assert_eq!(check(&[boot, table, data, app]), Ok(offset + 0x1000));
            assert!(
                check(&[
                    entry(b"loader", 2, 0, 0x1000, offset - 0x1000),
                    table,
                    data,
                    app
                ])
                .is_err()
            );
            assert!(check(&[boot, entry(b"table", 3, 0, offset, 0x2000), data, app]).is_err());
            assert!(
                check(&[
                    boot,
                    table,
                    data,
                    app,
                    entry(b"other", 3, 0, 0x100000, 0x1000)
                ])
                .is_err()
            );
            assert!(
                check(&[
                    boot,
                    table,
                    data,
                    app,
                    entry(b"spare", 2, 1, 0x1000, offset)
                ])
                .is_err()
            );
        }
    }

    #[test]
    fn physical_table_must_match_entries_and_erased_suffix() {
        let mut flash = [0xff; 0xc00];
        let expected = [0xaa, 0x50, 0, 0x10];
        flash[..expected.len()].copy_from_slice(&expected);
        assert!(matches_table(&flash, &expected));
        flash[0xbff] = 0;
        assert!(!matches_table(&flash, &expected));
        flash[0xbff] = 0xff;
        flash[3] = 0x11;
        assert!(!matches_table(&flash, &expected));
    }
}
