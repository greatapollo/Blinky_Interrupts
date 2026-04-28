use core::cell::UnsafeCell;
use std::time::{Duration, Instant};

use esp_idf_hal::{
    delay::FreeRtos,
    gpio::{InterruptType, PinDriver, Pull},
    interrupt,
    peripherals::Peripherals,
};

const LED_GPIO: i32 = 2;
const BUTTON_GPIO: i32 = 7;
const BLINK_INTERVAL_MS: u64 = 300;
const DEBOUNCE_MS: u32 = 80;
const LOOP_DELAY_MS: u32 = 10;

#[derive(Copy, Clone)]
struct SharedState {
    button_event_pending: bool,
    blinking_enabled: bool,
}

struct SharedStateCell(UnsafeCell<SharedState>);

unsafe impl Sync for SharedStateCell {}

static SHARED_STATE: SharedStateCell = SharedStateCell(UnsafeCell::new(SharedState {
    button_event_pending: false,
    blinking_enabled: true,
}));

fn with_shared_state<R>(f: impl FnOnce(&mut SharedState) -> R) -> R {
    interrupt::free(|| {
        // SAFETY: All access to the shared state is serialized by the ISR-safe critical section.
        unsafe { f(&mut *SHARED_STATE.0.get()) }
    })
}

fn on_button_press() {
    with_shared_state(|state| {
        state.button_event_pending = true;
    });
}

fn take_button_event() -> bool {
    with_shared_state(|state| {
        let pending = state.button_event_pending;
        state.button_event_pending = false;
        pending
    })
}

fn set_blinking_enabled(enabled: bool) {
    with_shared_state(|state| {
        state.blinking_enabled = enabled;
    });
}

fn toggle_blinking() -> bool {
    with_shared_state(|state| {
        state.blinking_enabled = !state.blinking_enabled;
        state.blinking_enabled
    })
}

fn is_blinking_enabled() -> bool {
    with_shared_state(|state| state.blinking_enabled)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;

    let mut led = PinDriver::output(pins.gpio2)?;
    let mut button = PinDriver::input(pins.gpio7, Pull::Up)?;

    led.set_high()?;
    button.set_interrupt_type(InterruptType::NegEdge)?;
    // Safe here because the ISR handler only touches shared state inside the HAL's ISR-safe
    // critical section and does not call into logging, STD I/O, or other non-ISR-safe APIs.
    unsafe {
        button.subscribe(on_button_press)?;
    }
    button.enable_interrupt()?;

    let blink_interval = Duration::from_millis(BLINK_INTERVAL_MS);
    let mut last_toggle = Instant::now();
    let mut led_is_on = true;

    set_blinking_enabled(true);

    log::info!(
        "Blink controller ready: LED GPIO{}, button GPIO{} (press button to stop/start blinking).",
        LED_GPIO,
        BUTTON_GPIO
    );

    loop {
        if take_button_event() {
            FreeRtos::delay_ms(DEBOUNCE_MS);

            let blinking_enabled = toggle_blinking();

            if blinking_enabled {
                led.set_high()?;
                led_is_on = true;
                last_toggle = Instant::now();
                log::info!("Blinking enabled");
            } else {
                led.set_low()?;
                led_is_on = false;
                log::info!("Blinking disabled");
            }

            button.enable_interrupt()?;
        }

        if is_blinking_enabled() && last_toggle.elapsed() >= blink_interval {
            led.toggle()?;
            led_is_on = !led_is_on;
            last_toggle = Instant::now();
        } else if !is_blinking_enabled() && led_is_on {
            led.set_low()?;
            led_is_on = false;
        }

        FreeRtos::delay_ms(LOOP_DELAY_MS);
    }
}
