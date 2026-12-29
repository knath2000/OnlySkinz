use std::sync::Mutex;
use std::thread;
use std::time::Duration;
use tauri::{LogicalSize, PhysicalPosition, PhysicalSize, State, WebviewWindow};

/// Small enough to leave the League client's chat and runes within reach.
const CAROUSEL_SIZE: LogicalSize<f64> = LogicalSize::new(1024.0, 576.0);
const SCREEN_MARGIN: f64 = 12.0;

/// How long the window floats above the others. macOS can refuse to activate an
/// app the user didn't click, and floating brings the window up regardless.
const RAISE_PULSE: Duration = Duration::from_millis(300);

/// Where the window was before the carousel shrank it. None while it is closed.
#[derive(Default)]
pub struct WindowBeforeCarousel(Mutex<Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>>);

/// Shrink the window to the carousel in the screen's top right corner, in front.
#[tauri::command]
pub fn open_carousel_window(
    window: WebviewWindow,
    before: State<'_, WindowBeforeCarousel>,
) -> Result<(), String> {
    window.unminimize().map_err(|e| e.to_string())?;
    let mut saved = before.0.lock().map_err(|e| e.to_string())?;
    if saved.is_none() {
        let geometry = shrink_to_corner(&window).map_err(|e| e.to_string())?;
        *saved = Some(geometry);
    }
    raise(&window).map_err(|e| e.to_string())
}

/// Put the window back as it was, without bringing it to the front.
#[tauri::command]
pub fn close_carousel_window(
    window: WebviewWindow,
    before: State<'_, WindowBeforeCarousel>,
) -> Result<(), String> {
    let saved = before.0.lock().map_err(|e| e.to_string())?.take();
    if let Some((position, size)) = saved {
        window.set_size(size).map_err(|e| e.to_string())?;
        window.set_position(position).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Show the window in front of the others.
#[tauri::command]
pub fn raise_window(window: WebviewWindow) -> Result<(), String> {
    raise(&window).map_err(|e| e.to_string())
}

fn shrink_to_corner(
    window: &WebviewWindow,
) -> tauri::Result<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    let position = window.outer_position()?;
    let size = window.inner_size()?;
    let title_bar = window.outer_size()?.height.saturating_sub(size.height);
    window.set_size(CAROUSEL_SIZE)?;
    if let Some(monitor) = window.current_monitor()? {
        let area = monitor.work_area();
        let scale = monitor.scale_factor();
        window.set_position(top_right(
            area.position,
            area.size,
            CAROUSEL_SIZE.to_physical(scale),
            title_bar,
            (SCREEN_MARGIN * scale) as i32,
        ))?;
    }
    Ok((position, size))
}

/// Keeps the window's left and bottom edges on screen when it barely fits.
fn top_right(
    area_position: PhysicalPosition<i32>,
    area_size: PhysicalSize<u32>,
    window: PhysicalSize<u32>,
    title_bar: u32,
    margin: i32,
) -> PhysicalPosition<i32> {
    let spare_x = area_size.width as i32 - window.width as i32;
    let spare_y = area_size.height as i32 - (window.height + title_bar) as i32;
    PhysicalPosition::new(
        area_position.x + (spare_x - margin).max(0),
        area_position.y + margin.min(spare_y.max(0)),
    )
}

fn raise(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()?;
    window.set_always_on_top(true)?;
    window.set_focus()?;
    let window = window.clone();
    thread::spawn(move || {
        thread::sleep(RAISE_PULSE);
        window.set_always_on_top(false).ok();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sits_in_the_top_right_of_the_usable_area() {
        let position = top_right(
            PhysicalPosition::new(1920, 25),
            PhysicalSize::new(1920, 1000),
            PhysicalSize::new(1024, 576),
            28,
            12,
        );
        assert_eq!(position, PhysicalPosition::new(1920 + 1920 - 1024 - 12, 37));
    }

    #[test]
    fn stays_on_a_screen_it_barely_fits() {
        let position = top_right(
            PhysicalPosition::new(0, 25),
            PhysicalSize::new(1024, 600),
            PhysicalSize::new(1024, 576),
            28,
            12,
        );
        assert_eq!(position, PhysicalPosition::new(0, 25));
    }
}
