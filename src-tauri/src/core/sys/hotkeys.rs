//! Shortcuts that turn on Sticky Keys (Shift five times), Filter Keys (right Shift for 8 seconds) and Toggle Keys (Num
//! Lock for 5 seconds). Only the shortcuts: whoever uses one of the features keeps it on.

use crate::core::error::Res;
#[cfg(test)]
use crate::core::pretend;
use std::ffi::c_void;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Flags of Sticky, Filter and Toggle Keys, in this order.
pub type Flags = [u32; 3];

/// The shortcut is on. It's the same bit in the three features.
const SHORTCUT: u32 = 0x4;

pub fn any_on(f: Flags) -> bool {
    f.iter().any(|f| f & SHORTCUT != 0)
}

/// The same flags with the three shortcuts on or off.
pub fn with(f: Flags, on: bool) -> Flags {
    f.map(|f| if on { f | SHORTCUT } else { f & !SHORTCUT })
}

unsafe fn ask<T>(what: SYSTEM_PARAMETERS_INFO_ACTION, v: &mut T, save: bool) -> windows::core::Result<()> {
    let how = if save { SPIF_UPDATEINIFILE | SPIF_SENDCHANGE } else { Default::default() };
    SystemParametersInfoW(what, size_of::<T>() as u32, Some(v as *mut T as *mut c_void), how)
}

fn current() -> Res<(STICKYKEYS, FILTERKEYS, TOGGLEKEYS)> {
    let mut s = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, ..Default::default() };
    let mut f = FILTERKEYS { cbSize: size_of::<FILTERKEYS>() as u32, ..Default::default() };
    let mut t = TOGGLEKEYS { cbSize: size_of::<TOGGLEKEYS>() as u32, ..Default::default() };
    unsafe {
        ask(SPI_GETSTICKYKEYS, &mut s, false)?;
        ask(SPI_GETFILTERKEYS, &mut f, false)?;
        ask(SPI_GETTOGGLEKEYS, &mut t, false)?;
    }
    Ok((s, f, t))
}

pub fn get() -> Res<Flags> {
    #[cfg(test)]
    if let Some(f) = pretend::get("hotkeys") {
        return Ok(f);
    }
    let (s, f, t) = current()?;
    Ok([s.dwFlags.0, f.dwFlags, t.dwFlags])
}

/// Writes only the flags: the times of the Filter Keys stay as the person chose.
pub fn set(flags: Flags) -> Res<()> {
    #[cfg(test)]
    if pretend::put("hotkeys", &flags) {
        return Ok(());
    }
    let (mut s, mut f, mut t) = current()?;
    s.dwFlags = STICKYKEYS_FLAGS(flags[0]);
    f.dwFlags = flags[1];
    t.dwFlags = flags[2];
    unsafe {
        ask(SPI_SETSTICKYKEYS, &mut s, true)?;
        ask(SPI_SETFILTERKEYS, &mut f, true)?;
        ask(SPI_SETTOGGLEKEYS, &mut t, true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_shortcuts_change() {
        // What Windows brings from the factory, and the values that every guide gives for the shortcuts off.
        assert_eq!(with([510, 126, 62], false), [506, 122, 58]);
        assert_eq!(with([506, 122, 58], true), [510, 126, 62]);
        assert!(any_on([506, 126, 58]) && !any_on([506, 122, 58]));
        // Sticky Keys in use (bit 1) stays in use.
        assert_eq!(with([511, 126, 62], false)[0] & 1, 1);
    }
}
