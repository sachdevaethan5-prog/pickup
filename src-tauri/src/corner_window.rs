//! A small window that comes up by itself, above everything else and without taking the keyboard: a
//! sign-in in the corner of the screen (`sign_in`), and everything else at its top edge (`desktop`).
//! What's in it and when it comes and goes is theirs.

use std::time::Duration;

use tauri::webview::{PageLoadEvent, WebviewWindowBuilder};
use tauri::{AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, Wry};

/// All of them, so one doesn't come up on top of another.
const LABELS: [&str; 2] = [crate::sign_in::LABEL, "desktop"];
/// The gap from the corner of the screen, before display scaling.
const MARGIN: f64 = 16.0;

pub struct CornerWindow {
    pub label: &'static str,
    pub page: &'static str,
    pub title: &'static str,
    /// Before display scaling.
    pub size: LogicalSize<f64>,
}

impl CornerWindow {
    pub fn there(&self, app: &AppHandle) -> Option<WebviewWindow> {
        app.get_webview_window(self.label)
    }

    /// Open it. `shown` hears once whether it came on screen, when its page has loaded.
    pub fn open(
        &self,
        app: &AppHandle,
        shown: impl Fn(tauri::Result<()>) + Send + Sync + 'static,
    ) -> tauri::Result<()> {
        let place = self.corner(app, under_the_mouse(app)?);
        let size = self.size;
        self.builder(app)
            .on_page_load(move |window, page| {
                if page.event() == PageLoadEvent::Finished {
                    round_corners(&window);
                    // The size again once it's there: the screen may be scaled differently.
                    shown(
                        window
                            .set_position(place)
                            .and_then(|()| window.set_size(size))
                            .and_then(|()| show(&window)),
                    );
                }
            })
            .build()?;
        Ok(())
    }

    /// Hidden until it's shown with `show`: a position off the screen isn't kept, Windows would show it at
    /// the left first.
    pub fn builder<'a>(&self, app: &'a AppHandle) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
        let size = self.size;
        WebviewWindowBuilder::new(app, self.label, WebviewUrl::App(self.page.into()))
            .title(self.title)
            .inner_size(size.width, size.height)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .decorations(false)
            // With a shadow Tauri keeps a resize frame around the page, painted black on some screens.
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            // The keyboard stays where it was: in the browser's code box, say.
            .focused(false)
            .focusable(false)
            .visible(false)
    }

    /// Something else in this folder of windows moved: out of its way, or back into the corner.
    pub fn make_room(&self, app: &AppHandle) -> tauri::Result<()> {
        let Some(w) = self.there(app) else { return Ok(()) };
        let place = self.corner(app, w.current_monitor()?);
        w.set_position(place)
    }

    pub fn close(&self, app: &AppHandle, window: &WebviewWindow) -> tauri::Result<()> {
        window.destroy()?;
        // The label is free again once the event loop has taken the window down.
        for _ in 0..50 {
            if self.there(app).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// Where it goes: the top right corner of the screen, or under another one that would touch it there.
    fn corner(&self, app: &AppHandle, monitor: Option<Monitor>) -> PhysicalPosition<i32> {
        let Some(m) = monitor else {
            return PhysicalPosition::new(0, 0);
        };
        let (area, scale) = (m.work_area(), m.scale_factor());
        let gap = (MARGIN * scale) as i32;
        let size = self.size.to_physical(scale);
        let right = area.position.x + area.size.width as i32 - gap;
        let corner = PhysicalPosition::new(right - size.width as i32, area.position.y + gap);
        let others = LABELS.iter().filter(|l| **l != self.label);
        let taken = others.filter_map(|l| {
            let w = app.get_webview_window(l).filter(|w| w.is_visible().unwrap_or(false))?;
            Some((w.outer_position().ok()?, w.outer_size().ok()?))
        });
        below(corner, size, gap, taken)
    }
}

/// The screen the mouse is on.
pub fn under_the_mouse(app: &AppHandle) -> tauri::Result<Option<Monitor>> {
    let mouse = app.cursor_position()?;
    match app.monitor_from_point(mouse.x, mouse.y)? {
        Some(m) => Ok(Some(m)),
        None => app.primary_monitor(),
    }
}

/// Show it without giving it the keyboard. Tauri's own `show` does, whatever `focused(false)` says.
/// The frame is worked out again first, as Tauri would: a hidden window still has its title bar.
#[cfg(windows)]
pub fn show(window: &WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    };
    let hwnd = window.hwnd()?;
    let stay = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: a window we own, changed on the thread that made it.
    unsafe {
        SetWindowPos(hwnd, None, 0, 0, 0, 0, stay | SWP_FRAMECHANGED)
            .and_then(|()| SetWindowPos(hwnd, None, 0, 0, 0, 0, stay | SWP_SHOWWINDOW))
    }
    .map_err(|e| std::io::Error::from(e).into())
}

#[cfg(not(windows))]
pub fn show(window: &WebviewWindow) -> tauri::Result<()> {
    window.show()
}

/// Windows fades and grows a window as it opens. For one with a motion of its own that's a second one on
/// top: half see-through and too small in its first picture. Before `show`.
#[cfg(windows)]
pub fn no_fade(window: &WebviewWindow) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    let Ok(hwnd) = window.hwnd() else { return };
    let off = 1i32;
    // SAFETY: the attribute takes a BOOL, and `off` outlives the call.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const off).cast(),
            size_of_val(&off) as u32,
        )
    };
}

#[cfg(not(windows))]
pub fn no_fade(_: &WebviewWindow) {}

/// The other way round, and for the same reason: to Tauri a window shown with `show` is hidden already.
#[cfg(windows)]
pub fn hide(window: &WebviewWindow) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    // SAFETY: a window we own. What comes back is whether it was visible.
    let _ = unsafe { ShowWindow(window.hwnd()?, SW_HIDE) };
    Ok(())
}

#[cfg(not(windows))]
pub fn hide(window: &WebviewWindow) -> tauri::Result<()> {
    window.hide()
}

/// Let it have the keyboard and give it to it (`on`), or keep it from getting it. Not with Tauri's
/// `set_focusable` and `set_focus`: Tauri doesn't know what `show` did and takes the window for hidden, so
/// the first really hides it and the second does nothing.
#[cfg(windows)]
pub fn keyboard(window: &WebviewWindow, on: bool) -> tauri::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetForegroundWindow, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE,
    };
    let hwnd = window.hwnd()?;
    let never = WS_EX_NOACTIVATE.0 as isize;
    // SAFETY: a window we own.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if on { style & !never } else { style | never });
        if on && !SetForegroundWindow(hwnd).as_bool() {
            return Err(std::io::Error::other("Windows didn't give it the keyboard").into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn keyboard(window: &WebviewWindow, on: bool) -> tauri::Result<()> {
    window.set_focusable(on)?;
    if on {
        window.set_focus()
    } else {
        Ok(())
    }
}

/// Windows 11's rounded corners and the shadow that comes with them. Windows 10 says no and keeps
/// them square.
#[cfg(windows)]
fn round_corners(window: &WebviewWindow) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    let Ok(hwnd) = window.hwnd() else { return };
    let round = DWMWCP_ROUND;
    // SAFETY: the attribute takes this enum, and `round` outlives the call.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        )
    };
}

#[cfg(not(windows))]
fn round_corners(_: &WebviewWindow) {}

/// One rounded shape of a window that's see-through around it. Before display scaling.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct Shape {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How round the shapes' corners are, as in the page.
const ROUND: f64 = 8.0;

impl Shape {
    /// Left, top, right and bottom on the screen, with the soft edge around it, and how wide its corners are.
    fn on_screen(self, scale: f64) -> [i32; 5] {
        let up = |v: f64| (v * scale).ceil() as i32 + 1;
        let down = |v: f64| (v * scale).floor() as i32 - 1;
        [
            down(self.x),
            down(self.y),
            up(self.x + self.width),
            up(self.y + self.height),
            (2.0 * ROUND * scale) as i32,
        ]
    }
}

/// The window is only these shapes. Between them and around their corners a click goes to what's behind it.
#[cfg(windows)]
pub fn only_shapes(window: &WebviewWindow, shapes: &[Shape], scale: f64) -> tauri::Result<()> {
    use windows::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_OR,
    };
    let hwnd = window.hwnd()?;
    // SAFETY: regions we make here. Windows owns the whole one once the window took it, the parts are ours.
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for shape in shapes {
            let [left, top, right, bottom, round] = shape.on_screen(scale);
            let one = CreateRoundRectRgn(left, top, right, bottom, round, round);
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(one.into());
        }
        if SetWindowRgn(hwnd, Some(all), true) == 0 {
            let _ = DeleteObject(all.into());
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn only_shapes(_: &WebviewWindow, _: &[Shape], _: f64) -> tauri::Result<()> {
    Ok(())
}

/// Pressing a button in the window gives it the keyboard. Hand it to the window underneath, the one
/// that had it, so a copied code can be pasted without clicking back into the browser.
#[cfg(windows)]
pub fn give_keyboard_back(window: &WebviewWindow) {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindow, GetWindowLongPtrW, IsIconic, IsWindowVisible, SetForegroundWindow, GWL_EXSTYLE,
        GW_HWNDNEXT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };
    let Ok(ours) = window.hwnd() else { return };
    let skip = (WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize;
    // SAFETY: plain window queries. A window that closes meanwhile makes them fail, which ends the walk.
    unsafe {
        if GetForegroundWindow() != ours {
            return;
        }
        let mut at = ours;
        while let Ok(next) = GetWindow(at, GW_HWNDNEXT) {
            at = next;
            // Hidden store apps count as visible but are cloaked.
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(at, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
            if IsWindowVisible(at).as_bool()
                && !IsIconic(at).as_bool()
                && cloaked == 0
                && GetWindowLongPtrW(at, GWL_EXSTYLE) & skip == 0
            {
                let _ = SetForegroundWindow(at);
                return;
            }
        }
    }
}

#[cfg(not(windows))]
pub fn give_keyboard_back(_: &WebviewWindow) {}

/// `at`, or the first free place under what's in the way there.
fn below(
    mut at: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    gap: i32,
    taken: impl Iterator<Item = (PhysicalPosition<i32>, PhysicalSize<u32>)>,
) -> PhysicalPosition<i32> {
    let near = |a: i32, long: u32, b: i32, other: u32| a < b + other as i32 + gap && b < a + long as i32 + gap;
    for (other, its) in taken {
        if near(at.x, size.width, other.x, its.width) && near(at.y, size.height, other.y, its.height) {
            at.y = other.y + its.height as i32 + gap;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_keeps_its_soft_edge_on_a_scaled_screen() {
        let shape = Shape {
            x: 21.0,
            y: 44.0,
            width: 400.0,
            height: 57.5,
        };
        assert_eq!(shape.on_screen(1.0), [20, 43, 422, 103, 16]);
        assert_eq!(shape.on_screen(1.25), [25, 54, 528, 128, 20]);
        // One that hangs begins above the window, so its upper corners are square.
        assert_eq!(Shape { y: -20.0, ..shape }.on_screen(1.0)[1], -21);
    }

    #[test]
    fn one_goes_under_the_other_where_they_would_touch() {
        let card = PhysicalSize::new(360, 184);
        let corner = PhysicalPosition::new(904, 16);
        let top = |x, y| {
            below(
                corner,
                card,
                16,
                [(PhysicalPosition::new(x, y), PhysicalSize::new(440, 60))].into_iter(),
            )
            .y
        };
        assert_eq!(below(corner, card, 16, [].into_iter()), corner);
        assert_eq!(top(420, 0), 16, "in the middle, beside it");
        assert_eq!(top(460, 0), 76, "closer than the gap");
        assert_eq!(top(840, 100), 176, "dragged over it");
        assert_eq!(top(840, 400), 16, "far below");
        assert_eq!(top(2700, 0), 16, "on another screen");
    }
}
