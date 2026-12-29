//! Windows desktop integration (Win32).

mod instance;
mod keys;
mod programs;
mod update;
mod window;

use std::path::{Path, PathBuf};
use std::time::Duration;

use gob_core::Key;

pub(crate) struct Desktop;

impl super::Desktop for Desktop {
    type InstanceEvent = instance::Event;
    type Window = window::Window;

    fn default_data_dir() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("JoystickGobloon"))
    }

    /// The Documents known folder (wherever the user moved it, e.g. into OneDrive).
    fn documents_dir() -> Option<PathBuf> {
        known_folder(&windows::Win32::UI::Shell::FOLDERID_Documents)
    }

    fn local_app_data_dir() -> Option<PathBuf> {
        known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
    }

    /// Fonts every Windows 10/11 has: Microsoft YaHei, Malgun Gothic.
    fn cjk_fonts() -> Vec<(&'static str, PathBuf)> {
        let windows = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
        let dir = Path::new(&windows).join("Fonts");
        vec![
            ("cjk-zh", dir.join("msyh.ttc")),
            ("cjk-ko", dir.join("malgun.ttf")),
        ]
    }

    fn open_text_file(path: &Path) {
        let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    }

    fn program_extensions() -> &'static [&'static str] {
        &["exe"]
    }

    fn local_time() -> String {
        // SAFETY: GetLocalTime only writes the returned struct.
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        )
    }

    fn claim_instance() -> Option<instance::Event> {
        instance::claim()
    }

    fn listen_instance(event: instance::Event, show: Box<dyn Fn() + Send>) {
        instance::listen(event, show);
    }

    /// The low-level keyboard hook sees every key.
    fn keyboard_bindings() -> bool {
        true
    }

    fn keyboard_access() -> super::KeyboardAccess {
        super::KeyboardAccess::Open
    }

    fn set_keyboard_access(_allow: bool) -> Result<(), String> {
        Ok(())
    }

    fn held_keys() -> Option<Vec<Key>> {
        Some(keys::held())
    }

    fn key_held(key: Key) -> Option<bool> {
        Some(keys::is_held(key))
    }

    fn key_name(key: Key) -> String {
        keys::name(key)
    }

    fn dark_mode() -> Option<bool> {
        window::dark_mode()
    }

    /// winit reports Windows' theme changes itself.
    fn watch_dark_mode(_changed: Box<dyn Fn(Option<bool>) + Send>) {}

    fn main_window(cc: &eframe::CreationContext<'_>) -> Option<window::Window> {
        window::main_window(cc)
    }

    fn hide_to_tray(w: window::Window) {
        window::hide_to_tray(w);
    }

    fn show_window(w: window::Window) {
        window::show(w);
    }

    /// The UI thread: the tray's hidden window gets its messages from winit's loop there.
    fn on_tray_thread(f: Box<dyn FnOnce() + Send>) {
        f();
    }

    fn tray_supported() -> Result<(), String> {
        Ok(())
    }

    fn minimize_window(w: window::Window) {
        window::minimize(w);
    }

    fn in_tray(w: window::Window) -> bool {
        window::in_tray(w)
    }

    fn window_shown(w: window::Window) -> bool {
        window::visible(w) && !window::in_tray(w)
    }

    /// Has the heaps give their free pages back, then empties the working set: Task Manager's memory column drops to what the tray frames
    /// touch; the rest comes back from the page file when it is used again.
    fn trim_memory() {
        use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        /// HEAP_OPTIMIZE_RESOURCES_INFORMATION: its version (1) and flags (none).
        const INFO: [u32; 2] = [1, 0];
        // SAFETY: no heap = all heaps of the process; `INFO` is laid out as the structure
        // this class takes, its size is passed along.
        unsafe {
            let _ = HeapSetInformation(
                None,
                HeapOptimizeResources,
                Some(INFO.as_ptr().cast()),
                size_of_val(&INFO),
            );
        }
        // SAFETY: the current process's pseudo handle; (-1, -1) asks to empty the working set.
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    fn double_click_time() -> Duration {
        window::double_click_time()
    }

    fn tray_icon_size() -> u32 {
        window::small_icon_size()
    }

    fn set_autostart(enabled: bool, arg: &str) -> Result<(), String> {
        window::set_autostart(enabled, arg)
    }

    fn installed_copy(exe_dir: &Path) -> bool {
        update::installed_copy(exe_dir)
    }

    fn update_asset(installed: bool) -> Option<&'static str> {
        Some(update::update_asset(installed))
    }

    fn exe_name() -> &'static str {
        "JoystickGobloon.exe"
    }

    fn run_installer(setup: &Path) -> Result<(), String> {
        update::run_installer(setup)
    }

    fn wait_for_process(pid: u32, timeout: Duration) {
        update::wait_for_process(pid, timeout);
    }

    fn process_running(pid: u32) -> bool {
        programs::process_running(pid)
    }

    fn process_started(pid: u32) -> Option<u64> {
        programs::process_started(pid)
    }

    fn foreground_program() -> Option<super::Program> {
        programs::foreground_program()
    }

    fn running_programs() -> Vec<super::Program> {
        programs::running_programs()
    }

    fn window_switching() -> bool {
        true
    }

    fn front_window() -> Option<u64> {
        programs::front_window()
    }

    fn own_window(window: u64) -> bool {
        programs::own_window(window)
    }

    fn bring_to_front(window: u64) -> bool {
        programs::bring_to_front(window)
    }

    fn usage() -> Option<super::Usage> {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let mut times = [FILETIME::default(); 4];
        // SAFETY: the pseudo handle of this process and buffers of the sizes given.
        unsafe {
            let process = GetCurrentProcess();
            GetProcessMemoryInfo(process, &mut counters, counters.cb).ok()?;
            let [created, exited, kernel, user] = &mut times;
            GetProcessTimes(process, created, exited, kernel, user).ok()?;
        }
        // 100 ns units.
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        Some(super::Usage {
            memory: counters.WorkingSetSize as u64,
            cpu_time: Duration::from_nanos((ticks(times[2]) + ticks(times[3])) * 100),
        })
    }

    /// Fixed and removable drives (C: to Z:); network and optical drives are skipped, so the
    /// search never waits on them.
    fn game_roots() -> Vec<String> {
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
        use windows::core::PCWSTR;
        const DRIVE_REMOVABLE: u32 = 2;
        const DRIVE_FIXED: u32 = 3;
        // SAFETY: no arguments; returns a bit mask of the drive letters.
        let mask = unsafe { GetLogicalDrives() };
        let mut roots: Vec<String> = (2..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .filter_map(|i| {
                let root = format!("{}:\\", char::from(b'A' + i));
                let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
                // SAFETY: `wide` is a NUL-terminated path that lives through the call.
                let kind = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
                matches!(kind, DRIVE_REMOVABLE | DRIVE_FIXED).then(|| root.replace('\\', "/"))
            })
            .collect();
        // The user's own folder: games keep settings and saves under AppData and Documents.
        if let Some(home) = std::env::var_os("USERPROFILE") {
            let home = home.to_string_lossy().replace('\\', "/");
            let home = format!("{}/", home.trim_end_matches('/'));
            if home.len() > 1 && !roots.contains(&home) {
                roots.push(home);
            }
        }
        roots
    }

    /// The drivers' installers give access; nothing for the user to grant.
    fn device_access_missing() -> bool {
        false
    }

    fn grant_device_access() -> Result<(), String> {
        Ok(())
    }

    /// DirectInput reads every button already.
    fn grant_all_buttons(_vendor_id: u16, _product_id: u16) -> Result<(), String> {
        Ok(())
    }

    /// HidHide and vJoy do its work until our own driver comes.
    fn system_part(_version: &str) -> super::SystemPart {
        super::SystemPart::Unavailable
    }

    fn install_system_part() -> Result<(), String> {
        Err("not supported on Windows yet".into())
    }

    fn remove_system_part() -> Result<(), String> {
        Err("not supported on Windows yet".into())
    }
}

/// A known folder's path (Documents, local application data: wherever the user moved it).
fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned string is read once, then freed with CoTaskMemFree as documented.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let dir = path.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(path.as_ptr().cast()));
        dir
    }
}
