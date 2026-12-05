#![no_std]
#![no_main]

use core::panic::PanicInfo;
use embassy_executor::Spawner;
use embassy_futures::{join::join, select::select};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

type Gate = Signal<CriticalSectionRawMutex, ()>;
static LEFT: Gate = Gate::new();
static RIGHT: Gate = Gate::new();
static POLLED: Gate = Gate::new();
static FINISHED: Gate = Gate::new();

async fn left() {
    POLLED.signal(());
    LEFT.wait().await;
    FINISHED.signal(());
}

async fn right() {
    POLLED.signal(());
    RIGHT.wait().await;
}

async fn receive() {
    left().await;
}

#[embassy_executor::task]
async fn worker() {
    receive().await;
    select(left(), right()).await;
    join(left(), right()).await;
}

#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn checkpoint() {
    cortex_m::asm::bkpt();
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    spawner.spawn(worker().unwrap());
    POLLED.wait().await;
    checkpoint(); // Ordinary nested call.
    LEFT.signal(());
    POLLED.wait().await;
    checkpoint(); // Both select branches are pending.
    RIGHT.signal(());
    POLLED.wait().await;
    checkpoint(); // Both join branches are pending.
    FINISHED.reset();
    LEFT.signal(());
    FINISHED.wait().await;
    checkpoint();
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop { cortex_m::asm::wfi(); }
}
