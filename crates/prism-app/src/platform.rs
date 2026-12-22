//! Questions for the operating system that the window library does not answer.

/// Whether the system asks apps to reduce motion, if we can tell.
pub fn system_reduces_motion() -> Option<bool> {
    imp::reduces_motion()
}

#[cfg(target_arch = "wasm32")]
mod imp {
    pub fn reduces_motion() -> Option<bool> {
        let list = web_sys::window()?
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()??;
        Some(list.matches())
    }

    pub fn event_age() -> Option<f64> {
        use wasm_bindgen::JsCast;
        let w = web_sys::window()?;
        let e: web_sys::Event = w.event().dyn_into().ok()?;
        Some((w.performance()?.now() - e.time_stamp()) / 1000.0)
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };

    pub fn reduces_motion() -> Option<bool> {
        let mut animate: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer given.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut animate as *mut i32).cast(),
                0,
            )
        };
        (ok != 0).then_some(animate == 0)
    }

    pub fn event_age() -> Option<f64> {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetMessageTime;
        // SAFETY: both only read a millisecond count, which wraps.
        let (now, then) = unsafe { (GetTickCount(), GetMessageTime() as u32) };
        Some(f64::from(now.wrapping_sub(then) as i32) / 1000.0)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2_app_kit::NSWorkspace;

    pub fn reduces_motion() -> Option<bool> {
        Some(NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion())
    }

    pub fn event_age() -> Option<f64> {
        use objc2_app_kit::NSApplication;
        use objc2_foundation::{MainThreadMarker, NSProcessInfo};
        let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
        let then = app.currentEvent()?.timestamp();
        Some(NSProcessInfo::processInfo().systemUptime() - then)
    }
}

#[cfg(not(any(target_arch = "wasm32", windows, target_os = "macos")))]
mod imp {
    pub fn reduces_motion() -> Option<bool> {
        None
    }

    pub fn event_age() -> Option<f64> {
        None
    }
}

/// How long ago (seconds) the event being handled really happened: a slow
/// frame leaves events waiting. 0 where the system does not say.
pub fn event_age() -> f64 {
    let age = imp::event_age().unwrap_or(0.0);
    if age.is_finite() {
        age.clamp(0.0, MAX_AGE)
    } else {
        0.0
    }
}

/// No event waits longer than this; more is a clock that went wrong.
const MAX_AGE: f64 = 5.0;

/// Which platform's key names to show (Ctrl or Cmd).
pub fn keys() -> crate::actions::keymap::Platform {
    use crate::actions::keymap::Platform;
    #[cfg(target_arch = "wasm32")]
    {
        let mac = web_sys::window()
            .and_then(|w| w.navigator().user_agent().ok())
            .is_some_and(|ua| ua.contains("Mac"));
        Platform::Web { mac }
    }
    #[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
    {
        Platform::Mac
    }
    #[cfg(all(not(target_arch = "wasm32"), windows))]
    {
        Platform::Windows
    }
    #[cfg(all(not(target_arch = "wasm32"), not(windows), not(target_os = "macos")))]
    {
        Platform::Linux
    }
}
