use std::{env, mem::size_of, ptr, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_TIMEOUT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    UI::{
        HiDpi::{
            AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};

#[derive(Default)]
struct Candidate {
    pid: u32,
    window: HWND,
    area: i64,
}
#[derive(Default)]
struct View {
    width: i32,
    height: i32,
    work: RECT,
    dpi: u32,
    screen: RECT,
    resize: bool,
}
fn client(window: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    // SAFETY: GetClientRect validates the HWND and writes a single RECT.
    if unsafe { GetClientRect(window, &mut rect) } == 0 {
        return None;
    }
    let w = rect.right.checked_sub(rect.left)?;
    let h = rect.bottom.checked_sub(rect.top)?;
    (w > 0 && h > 0).then_some((w, h))
}
fn matches_pid(window: HWND, pid: u32) -> bool {
    let mut owner = 0;
    // SAFETY: the PID buffer lives through this synchronous query.
    unsafe { GetWindowThreadProcessId(window, &mut owner) != 0 && owner == pid }
}
unsafe extern "system" fn collect(window: HWND, context: LPARAM) -> i32 {
    // SAFETY: EnumWindows calls on the same thread before it returns.
    let found = unsafe { &mut *(context as *mut Candidate) };
    if !matches_pid(window, found.pid) {
        return 1;
    }
    // SAFETY: Only top-level windows that are visible and not owned popups.
    if unsafe {
        IsWindowVisible(window) == 0
            || IsIconic(window) != 0
            || !GetWindow(window, GW_OWNER).is_null()
    } {
        return 1;
    }
    if let Some((w, h)) = client(window) {
        let area = i64::from(w) * i64::from(h);
        if area > found.area {
            found.window = window;
            found.area = area;
        }
    }
    1
}
fn describe(window: HWND) -> Option<View> {
    let (width, height) = client(window)?;
    let mut mon = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: synchronous USER32 calls. The stack buffers have space for
    // the declared number of WCHARs and for a MONITORINFO respectively.
    unsafe {
        let handle = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(handle, &mut mon) == 0 {
            return None;
        }
        let mut name = [0u16; 64];
        let len = GetClassNameW(window, name.as_mut_ptr(), name.len() as i32);
        let unity = name
            .get(..len as usize)?
            .iter()
            .copied()
            .eq("UnityWndClass".encode_utf16());
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        let resize = unity
            && style & WS_CAPTION == WS_CAPTION
            && IsZoomed(window) == 0
            && IsIconic(window) == 0;
        Some(View {
            width,
            height,
            dpi: GetDpiForWindow(window),
            screen: mon.rcMonitor,
            work: mon.rcWork,
            resize,
        })
    }
}
fn resize(window: HWND, pid: u32, view: &View, width: i32, height: i32) -> Result<(), u8> {
    if !view.resize || !(640..=16384).contains(&width) || !(360..=16384).contains(&height) {
        return Err(4);
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    let area = view.work;
    // SAFETY: no ownership change, Z-order change or focus request. Only
    // adjust the outer rect of the same Unity window on its current screen.
    unsafe {
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        let ex = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if AdjustWindowRectExForDpi(&mut rect, style, 0, ex, view.dpi) == 0 {
            return Err(5);
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        let x = area.right - area.left - w;
        let y = area.bottom - area.top - h;
        if x < 0 || y < 0 || !matches_pid(window, pid) {
            return Err(6);
        }
        if SetWindowPos(
            window,
            ptr::null_mut(),
            area.left + x / 2,
            area.top + y / 2,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
        ) == 0
        {
            return Err(7);
        }
    }
    // Reject a request that the game immediately reversed.
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(50));
        if client(window) == Some((width, height)) {
            break;
        }
    }
    thread::sleep(Duration::from_millis(350));
    Ok(())
}
struct Target(HANDLE);
impl Drop for Target {
    fn drop(&mut self) {
        // SAFETY: OpenProcess transferred the handle to this sole owner.
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn find(pid: u32) -> Option<(HWND, View)> {
    let mut found = Candidate {
        pid,
        ..Default::default()
    };
    // SAFETY: the callback borrows found only while EnumWindows runs.
    unsafe {
        EnumWindows(Some(collect), ptr::from_mut(&mut found) as LPARAM);
    }
    if found.window.is_null() {
        return None;
    }
    describe(found.window).map(|view| (found.window, view))
}
fn ready(pid: u32, target: &Target) -> Result<(HWND, View), u8> {
    // During startup Unity can show a fullscreen splash, then switch to
    // a tiny window. Wait for a stable, decorated client and resize once.
    let mut previous = None;
    let mut stable = 0;
    for _ in 0..160 {
        // SAFETY: target is owned and open for the entire wait.
        if unsafe { WaitForSingleObject(target.0, 250) } != WAIT_TIMEOUT {
            return Err(3);
        }
        if let Some((window, view)) = find(pid).filter(|(_, v)| v.resize) {
            let key = (window, view.width, view.height);
            if previous == Some(key) {
                stable += 1;
                if stable == 5 {
                    return Ok((window, view));
                }
            } else {
                stable = 0;
                previous = Some(key);
            }
        } else {
            previous = None;
        }
    }
    Err(4)
}
pub fn run() -> Result<(), u8> {
    let args: Vec<i32> = env::args()
        .skip(1)
        .map(|v| v.parse())
        .collect::<Result<_, _>>()
        .map_err(|_| 2u8)?;
    if !matches!(args.as_slice(), [_] | [_, _, _] | [_, _, _, 1]) || args[0] <= 0 {
        return Err(2);
    }
    let pid = args[0] as u32;
    // SAFETY: this helper owns a fresh process, before opening any window.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } == 0 {
        return Err(8);
    }
    // SAFETY: explicitly request only a synchronize handle. Keeps the PID
    // associated with this process until the final geometry readback.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return Err(3);
    }
    let target = Target(handle);
    let (window, mut v) = if args.len() == 4 {
        ready(pid, &target)?
    } else {
        find(pid).ok_or(3u8)?
    };
    if let [_, width, height, ..] = args.as_slice() {
        if (*width, *height) != (v.width, v.height) {
            resize(window, pid, &v, *width, *height)?;
        } else if !v.resize {
            return Err(4);
        }
        if !matches_pid(window, pid) {
            return Err(3);
        }
        v = describe(window).ok_or(3u8)?;
        if (*width, *height) != (v.width, v.height) {
            return Err(9);
        }
    }
    println!(
        "Viewport: {} {} {} {} {} {} {} {}",
        v.width,
        v.height,
        v.dpi,
        v.screen.right - v.screen.left,
        v.screen.bottom - v.screen.top,
        v.work.right - v.work.left,
        v.work.bottom - v.work.top,
        u32::from(v.resize)
    );
    Ok(())
}
