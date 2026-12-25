use std::time::{SystemTime, UNIX_EPOCH};

use presence_core::{Agent, Signals};
use tokio::sync::watch;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, EDataFlow, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Input::{
    RAWINPUTDEVICE, RAWINPUTDEVICE_FLAGS, RIDEV_INPUTSINK, RIDEV_REMOVE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    HWND_MESSAGE, MSG, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WM_TIMER,
};
use windows::core::{Interface, PWSTR, Result, w};

use crate::typing::Typing;
use crate::voice::Speech;
use crate::{EVERY_MS, agent_of};

/// Quieter than this is an open line with nobody speaking.
const AUDIBLE: f32 = 0.001;

/// Watches from a thread of its own for as long as the program runs.
pub fn start() -> watch::Receiver<Signals> {
    let (tell, signals) = watch::channel(Signals::default());
    std::thread::spawn(move || {
        // Without it the card still shows what the agents are doing.
        let _ = listen(&tell);
    });
    signals
}

fn listen(tell: &watch::Sender<Signals>) -> Result<()> {
    // SAFETY: plain Windows calls on this thread, which owns the window and
    // the sound interfaces. Every pointer is to a live local.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let sound: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        // Mouse news needs a window to go to. This one is never visible.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )?;
        SetTimer(Some(window), 1, EVERY_MS, None);

        let (mut typing, mut speech) = (Typing::default(), Speech::default());
        let mut last_mouse = 0;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            match message.message {
                // What the mouse did is not read, only that it did something.
                WM_INPUT => last_mouse = unix_time(message.time),
                WM_TIMER => {
                    let active = program_behind(GetForegroundWindow()).and_then(|p| agent_of(&p));
                    follow_mouse(active.is_some().then_some(window));
                    let last_input = unix_time(last_input());
                    let now = unix_now();
                    let microphone = agents_with_sound(&sound, eCapture, false).next();
                    tell.send_replace(Signals {
                        active,
                        typed_at: typing.update(now, active, last_input, last_mouse),
                        voice: speech.update(microphone, |agent| {
                            agents_with_sound(&sound, eRender, true).any(|a| a == agent)
                        }),
                        idle_ms: now.saturating_sub(last_input),
                    });
                }
                _ => {}
            }
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

/// Only while an agent's window is in front, because a mouse has a lot of news.
fn follow_mouse(window: Option<HWND>) {
    let mouse = RAWINPUTDEVICE {
        usUsagePage: 1, // general desktop
        usUsage: 2,     // mouse
        dwFlags: window.map_or(RIDEV_REMOVE, |_| RAWINPUTDEVICE_FLAGS(RIDEV_INPUTSINK.0)),
        hwndTarget: window.unwrap_or_default(),
    };
    // SAFETY: the size is that of the structure passed. Failing is harmless:
    // it happens when there is nothing to remove.
    let _ = unsafe { RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32) };
}

/// The agents whose apps have a microphone open (`eCapture`) or a speaker
/// (`eRender`). Listing them does not open a microphone.
fn agents_with_sound(
    sound: &IMMDeviceEnumerator,
    direction: EDataFlow,
    audible: bool,
) -> impl Iterator<Item = Agent> {
    let mut agents = Vec::new();
    // SAFETY: the interfaces are used on the thread that made them.
    let _ = unsafe {
        (|| -> Result<()> {
            let devices = sound.EnumAudioEndpoints(direction, DEVICE_STATE_ACTIVE)?;
            for device in 0..devices.GetCount()? {
                let device = devices.Item(device)?;
                // One broken device must not hide the others.
                let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let sessions = manager.GetSessionEnumerator()?;
                for session in 0..sessions.GetCount()? {
                    let session = sessions.GetSession(session)?;
                    if session.GetState()? != AudioSessionStateActive {
                        continue;
                    }
                    let id = session.cast::<IAudioSessionControl2>()?.GetProcessId();
                    let agent = id.ok().and_then(program).and_then(|p| agent_of(&p));
                    let loud = || -> Result<bool> {
                        let meter: IAudioMeterInformation = session.cast()?;
                        Ok(meter.GetPeakValue()? > AUDIBLE)
                    };
                    if let Some(agent) = agent
                        && (!audible || loud()?)
                    {
                        agents.push(agent);
                    }
                }
            }
            Ok(())
        })()
    };
    agents.into_iter()
}

/// The program that owns a window.
fn program_behind(window: HWND) -> Option<String> {
    let mut id = 0;
    // SAFETY: a window that is gone or null leaves `id` at zero.
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    program(id)
}

/// The full path of a running program.
fn program(id: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: `length` is the size of `path`, and the handle is closed once.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let text = PWSTR(path.as_mut_ptr());
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, text, &mut length);
        let _ = CloseHandle(process);
        found.ok()?;
    }
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

/// When anything was last touched, in Windows' own count of milliseconds.
fn last_input() -> u32 {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `last` is a valid structure with its size filled in.
    match unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        true => last.dwTime,
        false => unsafe { GetTickCount() },
    }
}

/// Windows counts milliseconds since it started, and starts over after 49
/// days, so only the distance to now means anything.
fn unix_time(ticks: u32) -> u64 {
    // SAFETY: takes no arguments.
    let ago = unsafe { GetTickCount() }.wrapping_sub(ticks);
    // A moment just ahead of the clock wraps around to a huge distance.
    unix_now().saturating_sub(if ago > u32::MAX / 2 { 0 } else { ago.into() })
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_answers() {
        let signals = start();
        std::thread::sleep(std::time::Duration::from_millis(1_500));
        assert!(signals.has_changed().unwrap(), "the watcher gave up");
        assert_eq!(program_behind(HWND::default()), None);
        assert!(program(std::process::id()).is_some());
    }
}
