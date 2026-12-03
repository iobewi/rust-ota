//! Minimal qualification application. Each build prints its partition label.
#![no_std]
#![no_main]

use iobewi_esp_console::{Console as _, Primary};

#[esp_hal::main]
fn main() -> ! {
    esp_hal::init(esp_hal::Config::default());
    Primary.write_bytes(b"boot marker: ");
    Primary.write_bytes(
        option_env!("IOBEWI_BOOT_MARKER")
            .unwrap_or("unnamed")
            .as_bytes(),
    );
    Primary.write_bytes(b"\r\n");
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
