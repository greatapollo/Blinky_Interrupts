#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use core::cell::{Cell, RefCell};

use critical_section::Mutex;
use esp_backtrace as _;
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Event, Input, InputConfig, Io, Level, Output, OutputConfig, Pull};
use esp_hal::handler;
use esp_hal::interrupt::Priority;
use esp_hal::main;
use esp_hal::time::{Duration, Instant};
use log::info;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

const BLINK_DELAY_MS: u64 = 300;
const IDLE_POLL_MS: u64 = 20;

static BUTTON: Mutex<RefCell<Option<Input<'static>>>> = Mutex::new(RefCell::new(None));
static BLINK_ENABLED: Mutex<Cell<bool>> = Mutex::new(Cell::new(true));

#[handler(priority = Priority::Priority1)]
fn button_handler() {
    critical_section::with(|cs| {
        let mut button = BUTTON.borrow_ref_mut(cs);
        let Some(button) = button.as_mut() else {
            return;
        };

        if button.is_interrupt_set() {
            button.clear_interrupt();

            let blink_enabled = BLINK_ENABLED.borrow(cs);
            blink_enabled.set(!blink_enabled.get());
        }
    });
}

fn busy_wait(delay_ms: u64) {
    let delay_start = Instant::now();
    while delay_start.elapsed() < Duration::from_millis(delay_ms) {}
}

fn is_blink_enabled() -> bool {
    critical_section::with(|cs| BLINK_ENABLED.borrow(cs).get())
}

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    esp_println::logger::init_logger_from_env();

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let mut io = Io::new(peripherals.IO_MUX);
    io.set_interrupt_handler(button_handler);

    let mut led = Output::new(peripherals.GPIO2, Level::Low, OutputConfig::default());

    let button_config = InputConfig::default().with_pull(Pull::Up);
    let mut button = Input::new(peripherals.GPIO7, button_config);
    button.listen(Event::FallingEdge);

    critical_section::with(|cs| {
        BUTTON.borrow_ref_mut(cs).replace(button);
        BLINK_ENABLED.borrow(cs).set(true);
    });

    info!("GPIO2 LED blinks until the GPIO7 button is pressed.\n\r");
    info!("Each button press toggles blinking on or off.\n\r");

    loop {
        if is_blink_enabled() {
            led.toggle();
            busy_wait(BLINK_DELAY_MS);
        } else {
            led.set_low();
            busy_wait(IDLE_POLL_MS);
        }
    }
}
