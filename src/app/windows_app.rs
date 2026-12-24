use crate::error::ZentraResult;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, TranslateMessage,
};

/// Initial native message loop.
///
/// The first milestone intentionally keeps the process idle when no work is
/// requested. Tray icon, hotkeys and event hooks will be added in later steps.
pub fn run() -> ZentraResult<()> {
    unsafe {
        let _instance = GetModuleHandleW(None)
            .map_err(|e| crate::error::ZentraError::Windows(e.to_string()))?;

        let mut message = MSG::default();

        loop {
            let result = GetMessageW(&mut message, HWND::default(), 0, 0).0;
            if result == -1 {
                return Err(crate::error::ZentraError::Windows(
                    "GetMessageW failed".to_string(),
                ));
            }
            if result == 0 {
                break;
            }

            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    Ok(())
}
