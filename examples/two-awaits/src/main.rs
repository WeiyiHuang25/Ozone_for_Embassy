#![no_std]
#![no_main]

use core::panic::PanicInfo;
use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

static FIRST: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SECOND: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SUSPENDING: Signal<CriticalSectionRawMutex, ()> = Signal::new();

#[embassy_executor::task(pool_size = 2)]
async fn worker() {
    SUSPENDING.signal(());
    FIRST.wait().await;
    SUSPENDING.signal(());
    SECOND.wait().await;
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    spawner.spawn(worker().unwrap());
    SUSPENDING.wait().await;
    cortex_m::asm::bkpt(); // worker is suspended at FIRST.wait()
    FIRST.signal(());
    SUSPENDING.wait().await;
    cortex_m::asm::bkpt(); // same worker is suspended at SECOND.wait()
    SECOND.signal(());
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop { cortex_m::asm::wfi(); }
}
