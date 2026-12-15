//! Windows foreground-fullscreen poller (plan §22.2).
//!
//! Linux has no portable foreground-window geometry API (TD-5). The probe
//! returns `None` and production bootstrap does not start a poller there.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;

use crate::{HostCommand, HostCommandPublisher};

/// Cadence preserved from the original lyrics-surface watcher.
pub const POLL_INTERVAL: Duration = Duration::from_millis(800);

/// Injected foreground check. Tests pass a hook; production Windows uses
/// [`foreground_is_fullscreen`].
pub type ForegroundFullscreenProbe = Arc<dyn Fn() -> Option<bool> + Send + Sync>;

/// Production probe: Win32 geometry on Windows, `None` (NotSupported) elsewhere.
pub fn platform_fullscreen_probe() -> Option<ForegroundFullscreenProbe> {
    #[cfg(all(windows, feature = "system-media"))]
    {
        Some(Arc::new(foreground_is_fullscreen) as ForegroundFullscreenProbe)
    }
    #[cfg(not(all(windows, feature = "system-media")))]
    {
        None
    }
}

pub(crate) fn running_under_cargo_test() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.to_owned()))
        .is_some_and(|dir| dir.ends_with("deps"))
}

/// Start the 800 ms poller from bootstrap on Windows only.
///
/// Cargo-test binaries (`target/*/deps`) skip the real Win32 loop so unit and
/// integration tests do not need a display. Inject [`spawn_fullscreen_watch`]
/// with a probe (and Tokio's paused clock) when a test needs the loop.
pub(crate) fn maybe_spawn_platform_watch(
    runtime: &tokio::runtime::Handle,
    publisher: HostCommandPublisher,
    shutdown: watch::Receiver<bool>,
) {
    if running_under_cargo_test() {
        return;
    }
    let Some(probe) = platform_fullscreen_probe() else {
        return;
    };
    spawn_fullscreen_watch(runtime, publisher, shutdown, probe);
}

#[cfg(all(windows, feature = "system-media"))]
pub fn foreground_is_fullscreen() -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    window_is_fullscreen(unsafe { GetForegroundWindow() })
}

#[cfg(all(windows, feature = "system-media"))]
fn window_is_fullscreen(window: windows_sys::Win32::Foundation::HWND) -> Option<bool> {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::WindowsAndMessaging::{
            GetClassNameW, GetDesktopWindow, GetShellWindow, GetWindowRect, IsIconic,
        },
    };

    // Read-only Win32 geometry checks. Failure deliberately returns None so lyrics stay visible.
    unsafe {
        if window.is_null() {
            return None;
        }
        // The shell desktop can span several monitors. Explorer may also
        // host the desktop view in a separate WorkerW window.
        if window == GetDesktopWindow() || window == GetShellWindow() || IsIconic(window) != 0 {
            return Some(false);
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        if len == 0 {
            return None;
        }
        if is_desktop_class(&class[..len as usize]) {
            return Some(false);
        }
        let mut window_rect = RECT::default();
        if GetWindowRect(window, &mut window_rect) == 0 {
            return None;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return None;
        }
        let mut monitor_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..MONITORINFO::default()
        };
        if GetMonitorInfoW(monitor, &mut monitor_info) == 0 {
            return None;
        }
        let screen = monitor_info.rcMonitor;
        let tolerance = 2;
        Some(
            window_rect.left <= screen.left + tolerance
                && window_rect.top <= screen.top + tolerance
                && window_rect.right >= screen.right - tolerance
                && window_rect.bottom >= screen.bottom - tolerance,
        )
    }
}

#[cfg(any(test, all(windows, feature = "system-media")))]
fn is_desktop_class(class: &[u16]) -> bool {
    ["Progman", "WorkerW", "SHELLDLL_DefView"]
        .iter()
        .any(|name| class.iter().copied().eq(name.encode_utf16()))
}

#[test]
fn only_desktop_classes_are_excluded() {
    let excluded = |name: &str| is_desktop_class(&name.encode_utf16().collect::<Vec<_>>());
    assert!(excluded("Progman"));
    assert!(excluded("WorkerW"));
    assert!(excluded("SHELLDLL_DefView"));
    assert!(!excluded("Chrome_WidgetWin_1"));
    assert!(!excluded("WorkerWindow"));
}

#[cfg(all(test, windows, feature = "system-media"))]
#[test]
fn desktop_windows_are_not_fullscreen_apps() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetDesktopWindow, GetShellWindow};

    assert_eq!(
        window_is_fullscreen(unsafe { GetDesktopWindow() }),
        Some(false)
    );
    let shell = unsafe { GetShellWindow() };
    if !shell.is_null() {
        assert_eq!(window_is_fullscreen(shell), Some(false));
    }
}

#[cfg(not(all(windows, feature = "system-media")))]
pub fn foreground_is_fullscreen() -> Option<bool> {
    // Wayland/X11 do not expose a portable foreground-window geometry API (TD-5).
    // Returning None is the safe fallback: never hide a lyric window permanently.
    None
}

/// 800 ms poller. Publishes [`HostCommand::SurfaceAutoHide`] on edges only.
pub fn spawn_fullscreen_watch(
    runtime: &tokio::runtime::Handle,
    publisher: HostCommandPublisher,
    shutdown: watch::Receiver<bool>,
    probe: ForegroundFullscreenProbe,
) {
    spawn_fullscreen_watch_every(runtime, publisher, shutdown, probe, POLL_INTERVAL);
}

/// Same as [`spawn_fullscreen_watch`] with an injected cadence (tests).
pub fn spawn_fullscreen_watch_every(
    runtime: &tokio::runtime::Handle,
    publisher: HostCommandPublisher,
    mut shutdown: watch::Receiver<bool>,
    probe: ForegroundFullscreenProbe,
    period: Duration,
) {
    runtime.spawn(async move {
        let mut interval = tokio::time::interval(period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut previous = false;
        loop {
            tokio::select! {
                result = shutdown.changed() => {
                    if result.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
                _ = interval.tick() => {
                    let Some(fullscreen) = probe() else {
                        continue;
                    };
                    if previous == fullscreen {
                        continue;
                    }
                    previous = fullscreen;
                    publisher.publish(HostCommand::SurfaceAutoHide(fullscreen));
                }
            }
        }
    });
}
