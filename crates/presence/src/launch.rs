use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CreateProcessW, DETACHED_PROCESS,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// Starts a program that outlives this one and the agent that started it.
///
/// It gets none of our open files: an agent waits until every copy of a hook's
/// output is closed. It starts in `folder`, because a program keeps the folder
/// it runs in from being moved or deleted.
pub fn start(program: &Path, argument: &str, folder: &Path) -> io::Result<()> {
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let line = format!("\"{}\" {argument}", program.display());
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let (program, folder) = (wide(program), wide(folder));
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut start = |more: PROCESS_CREATION_FLAGS| {
        let mut process = PROCESS_INFORMATION::default();
        // SAFETY: every text ends in a zero and outlives the call, and the
        // two handles are closed once.
        unsafe {
            CreateProcessW(
                PCWSTR(program.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | more,
                None,
                PCWSTR(folder.as_ptr()),
                &startup,
                &mut process,
            )?;
            let _ = CloseHandle(process.hThread);
            CloseHandle(process.hProcess)
        }
    };
    // Some agents end everything they started, unless it leaves the group.
    // Not every group may be left.
    start(CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| start(PROCESS_CREATION_FLAGS(0)))
        .map_err(io::Error::from)
}

/// Opens a web address in the person's own browser.
pub fn browse(address: &str) {
    let address = HSTRING::from(address);
    // SAFETY: every text ends in a zero and outlives the call.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &address,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
