//! Shared host-side checks for the resolved ESP-IDF catalog.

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
