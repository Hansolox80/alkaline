use crate::core::error::Res;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETMOUSE, SPI_SETMOUSE,
};

/// [threshold 1, threshold 2, acceleration]. "Enhance pointer precision" on = acceleration 1.
pub type MouseParams = [i32; 3];

pub fn get() -> Res<MouseParams> {
    let mut p: MouseParams = [0; 3];
    unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, Some(p.as_mut_ptr() as *mut _), Default::default())? };
    Ok(p)
}

pub fn set(mut p: MouseParams) -> Res<()> {
    unsafe {
        SystemParametersInfoW(SPI_SETMOUSE, 0, Some(p.as_mut_ptr() as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE)?
    };
    Ok(())
}
