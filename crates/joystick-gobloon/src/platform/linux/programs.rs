//! Running programs for switching profiles by program: the window in front and the programs
//! with windows, from the X server's window manager hints (`_NET_ACTIVE_WINDOW`,
//! `_NET_CLIENT_LIST`, `_NET_WM_PID`). On Wayland this sees the X11 windows through XWayland,
//! which is where Wine and Proton games usually run; a native Wayland window in front reads as
//! none. Wine's own Wayland driver (`PROTON_ENABLE_WAYLAND=1`) gives a game such a window, so
//! the Wine programs running are listed from /proc as well ([`hidden_programs`]).
//! A Windows program under Wine is named by its .exe, as on Windows.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

use crate::platform::Program;

struct X {
    conn: RustConnection,
    root: Window,
    active: Atom,
    clients: Atom,
    pid: Atom,
}

impl X {
    fn connect() -> Option<Self> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = |name: &str| -> Option<Atom> {
            Some(
                conn.intern_atom(false, name.as_bytes())
                    .ok()?
                    .reply()
                    .ok()?
                    .atom,
            )
        };
        let (active, clients, pid) = (
            atom("_NET_ACTIVE_WINDOW")?,
            atom("_NET_CLIENT_LIST")?,
            atom("_NET_WM_PID")?,
        );
        Some(Self {
            conn,
            root,
            active,
            clients,
            pid,
        })
    }

    /// 32-bit values of a property; `None` when the connection failed.
    fn values(&self, window: Window, property: Atom, kind: AtomEnum) -> Option<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, window, property, kind, 0, 4096)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value32().map(Iterator::collect).unwrap_or_default())
    }
}

/// One connection, kept between calls (asked about once a second); made again after an error.
static CONNECTION: Mutex<Option<X>> = Mutex::new(None);

fn with_x<T>(f: impl Fn(&X) -> Option<T>) -> Option<T> {
    let mut guard = CONNECTION.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = X::connect();
    }
    let result = f(guard.as_ref()?);
    if result.is_none() {
        // The server may have gone (session ended); try a new connection next time.
        *guard = None;
    }
    result
}

fn window_pid(x: &X, window: Window) -> Option<u32> {
    x.values(window, x.pid, AtomEnum::CARDINAL)?
        .first()
        .copied()
        .filter(|&p| p != 0)
}

pub(super) fn foreground_program() -> Option<Program> {
    // An empty answer is fine ("none in front"); only a failed connection is retried.
    let pid = with_x(|x| {
        let window = x.values(x.root, x.active, AtomEnum::WINDOW)?;
        Some(
            window
                .first()
                .copied()
                .filter(|&w| w != 0)
                .and_then(|w| window_pid(x, w)),
        )
    })??;
    process(pid)
}

/// The programs with an X11 window (`_NET_CLIENT_LIST`); `None` when the X server cannot be
/// reached.
fn window_programs() -> Option<Vec<Program>> {
    with_x(|x| {
        let windows = x.values(x.root, x.clients, AtomEnum::WINDOW)?;
        let mut programs: Vec<Program> = Vec::new();
        for pid in windows.into_iter().filter_map(|w| window_pid(x, w)) {
            if !programs.iter().any(|p| p.pid == pid)
                && let Some(program) = process(pid)
            {
                programs.push(program);
            }
        }
        Some(programs)
    })
}

pub(super) fn running_programs() -> Vec<Program> {
    let mut programs = window_programs().unwrap_or_default();
    // Wine programs with a native Wayland window have none in X11 (Wayland sessions only:
    // under X11 a windowless Wine process is a helper, not a program to pick).
    for program in hidden_programs_besides(&programs) {
        push_new(&mut programs, program);
    }
    programs
}

/// Whether process `pid` still runs.
/// One that ended but is not reaped yet (a zombie) counts as ended.
pub(super) fn process_running(pid: u32) -> bool {
    std::fs::read_to_string(Path::new("/proc").join(pid.to_string()).join("stat"))
        .ok()
        .is_some_and(|stat| running_state(&stat))
}

/// When process `pid` started, in clock ticks after boot.
pub(super) fn process_started(pid: u32) -> Option<u64> {
    start_time(&Path::new("/proc").join(pid.to_string()))
}

/// Whether the state in a `/proc/<pid>/stat` line (the field after the command name in
/// parentheses) is a live one: not Z (zombie) or X (dead).
fn running_state(stat: &str) -> bool {
    stat.rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .is_some_and(|state| !matches!(state, "Z" | "X" | "x"))
}

/// Adds `program` unless one of the same name is listed already.
fn push_new(programs: &mut Vec<Program>, program: Program) {
    if !programs
        .iter()
        .any(|p| p.name.eq_ignore_ascii_case(&program.name))
    {
        programs.push(program);
    }
}

/// The Wine programs with no X11 window, newest first, when this is a Wayland session: X11
/// does not see a Wine program with a native Wayland window, so one of these may be in front
/// when [`foreground_program`] reads none. Under X11 none reads as the desktop: empty there.
pub(super) fn hidden_programs() -> Vec<Program> {
    if !wayland() {
        return Vec::new();
    }
    hidden_programs_besides(&window_programs().unwrap_or_default())
}

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty())
}

/// [`hidden_programs`] given the programs with an X11 window (`seen`): a Wine program with
/// one there (under XWayland) is not hidden, so it never counts as in front unseen.
fn hidden_programs_besides(seen: &[Program]) -> Vec<Program> {
    if !wayland() {
        return Vec::new();
    }
    without_seen(wine_programs(), seen)
}

/// `programs` less those of the same name as one in `seen` (the game's other processes count
/// as the game).
fn without_seen(programs: Vec<Program>, seen: &[Program]) -> Vec<Program> {
    programs
        .into_iter()
        .filter(|p| !seen.iter().any(|s| s.name.eq_ignore_ascii_case(&p.name)))
        .collect()
}

/// The Windows programs running under Wine, newest first, one per .exe name; Wine's own
/// (`C:\windows\...`: services, explorer, plugplay, winedevice, ...) left out.
fn wine_programs() -> Vec<Program> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    // Read the cheap parts of every process first; the Program (its prefix from environ)
    // only for the ones kept.
    let mut found: Vec<(u64, u32, String)> = entries
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let dir = entry.path();
            // Only Wine itself: any other program may have an .exe among its arguments.
            if !is_wine_loader(&std::fs::read_link(dir.join("exe")).ok()?) {
                return None;
            }
            let exe = wine_exe(&std::fs::read(dir.join("cmdline")).ok()?)?;
            if is_wine_own(&exe) {
                return None;
            }
            Some((start_time(&dir).unwrap_or(0), pid, exe))
        })
        .collect();
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut kept: Vec<(u32, String)> = Vec::new();
    for (_, pid, exe) in found {
        let name = windows_file_name(&exe);
        if !kept
            .iter()
            .any(|(_, e)| windows_file_name(e).eq_ignore_ascii_case(name))
        {
            kept.push((pid, exe));
        }
    }
    kept.into_iter()
        .map(|(pid, exe)| wine_program(pid, &Path::new("/proc").join(pid.to_string()), &exe))
        .collect()
}

/// Wine's program loader (`wine`, `wine64`, `wine-preloader`, `wine64-preloader`), which every
/// Windows program under Wine or Proton runs in.
fn is_wine_loader(file: &Path) -> bool {
    file.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| matches!(n, "wine" | "wine64" | "wine-preloader" | "wine64-preloader"))
}

/// A program Wine runs for itself: anything in the prefix's Windows folder.
fn is_wine_own(exe: &str) -> bool {
    exe.replace('/', "\\")
        .to_ascii_lowercase()
        .starts_with("c:\\windows\\")
}

/// When the process in `dir` (`/proc/<pid>`) started, in clock ticks after boot (`stat` field
/// 22, counted after the command name in parentheses, which may hold spaces).
fn start_time(dir: &Path) -> Option<u64> {
    let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// The Wine process `pid` (`dir` = `/proc/<pid>`) running `exe`, by its .exe: the file itself
/// where the Wine prefix can be found, so the Applications page can keep it; else the path as
/// Wine names it.
fn wine_program(pid: u32, dir: &Path, exe: &str) -> Program {
    let environ = std::fs::read(dir.join("environ")).unwrap_or_default();
    let path = unix_path(exe, &wine_prefix(&environ)).unwrap_or_else(|| PathBuf::from(exe));
    let mut program = Program::new(pid, path);
    program.name = windows_file_name(exe).to_string();
    program
}

/// Process `pid` as a program: a Windows program under Wine by its .exe, else its file.
fn process(pid: u32) -> Option<Program> {
    let dir = Path::new("/proc").join(pid.to_string());
    if let Some(exe) = std::fs::read(dir.join("cmdline"))
        .ok()
        .and_then(|c| wine_exe(&c))
    {
        return Some(wine_program(pid, &dir, &exe));
    }
    let path = std::fs::read_link(dir.join("exe")).ok()?;
    Some(Program::new(pid, path))
}

/// The Windows program a Wine process runs: its first argument naming an .exe (Wine puts the
/// program's Windows path first, e.g. `C:\Games\Game.exe` or `Z:\home\h0use\Game.exe`).
fn wine_exe(cmdline: &[u8]) -> Option<String> {
    cmdline
        .split(|&b| b == 0)
        .filter(|a| !a.is_empty())
        .map(String::from_utf8_lossy)
        .find(|a| windows_file_name(a).to_lowercase().ends_with(".exe"))
        .map(|a| a.into_owned())
}

/// The Wine prefix of a process from its environment: `WINEPREFIX`, Proton's
/// `STEAM_COMPAT_DATA_PATH`/pfx, else `~/.wine`.
fn wine_prefix(environ: &[u8]) -> Option<PathBuf> {
    let var = |name: &str| {
        environ
            .split(|&b| b == 0)
            .filter_map(|v| std::str::from_utf8(v).ok())
            .find_map(|v| v.strip_prefix(name)?.strip_prefix('=').map(String::from))
            .filter(|v| !v.is_empty())
    };
    var("WINEPREFIX")
        .map(PathBuf::from)
        .or_else(|| var("STEAM_COMPAT_DATA_PATH").map(|d| Path::new(&d).join("pfx")))
        .or_else(|| var("HOME").map(|h| Path::new(&h).join(".wine")))
}

/// A Windows path of a Wine program as a file of this system: drive letters through the
/// prefix's `dosdevices` links (`Z:` is usually `/`). `None` when it cannot be found.
fn unix_path(windows: &str, prefix: &Option<PathBuf>) -> Option<PathBuf> {
    let (drive, rest) = windows.split_once(':')?;
    if drive.len() != 1 || !drive.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut path = prefix
        .as_ref()?
        .join("dosdevices")
        .join(format!("{}:", drive.to_ascii_lowercase()));
    for part in rest.split(['\\', '/']).filter(|p| !p.is_empty()) {
        path.push(part);
    }
    let path = std::fs::canonicalize(path).ok()?;
    path.is_file().then_some(path)
}

/// The last part of a path with `\` or `/` between folders.
fn windows_file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wine_programs_are_named_by_their_exe() {
        let wine = b"C:\\Games\\Flight\\Flight.exe\0-windowed\0";
        assert_eq!(
            wine_exe(wine).as_deref(),
            Some("C:\\Games\\Flight\\Flight.exe")
        );
        // Proton starts some games through a loader first.
        let proton =
            b"/home/h0use/.steam/proton/files/bin/wine64\0Z:\\home\\h0use\\Game\\Game.EXE\0";
        let exe = wine_exe(proton).unwrap();
        assert_eq!(windows_file_name(&exe), "Game.EXE");
        assert_eq!(wine_exe(b"/usr/bin/firefox\0--new-window\0"), None);
        assert_eq!(windows_file_name("/usr/bin/firefox"), "firefox");
    }

    #[test]
    fn wine_own_programs_are_left_out() {
        assert!(is_wine_own(r"C:\windows\system32\svchost.exe"));
        assert!(is_wine_own("c:/Windows/explorer.exe"));
        assert!(!is_wine_own(r"C:\Program Files\Game\Game.exe"));
        assert!(!is_wine_own(r"Z:\home\h0use\windows\Game.exe"));
        let loader = "/opt/wine/lib/wine/x86_64-unix/wine64-preloader";
        assert!(is_wine_loader(Path::new(loader)));
        assert!(is_wine_loader(Path::new("/usr/bin/wine")));
        assert!(!is_wine_loader(Path::new("/usr/bin/grep")));
        assert!(!is_wine_loader(Path::new("/usr/bin/wineserver")));
    }

    #[test]
    fn wine_programs_with_an_x11_window_are_not_hidden() {
        let program = |pid, name: &str| {
            let mut p = Program::new(pid, PathBuf::from(format!("/games/{name}")));
            p.name = name.to_string();
            p
        };
        let wine = vec![program(10, "Newer.exe"), program(11, "Older.exe")];
        let seen = [program(12, "NEWER.EXE"), program(13, "firefox")];
        let hidden = without_seen(wine, &seen);
        assert_eq!(
            hidden.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["Older.exe"]
        );
    }

    #[test]
    fn a_zombie_is_not_running() {
        assert!(running_state("123 (game) S 1 2 3"));
        assert!(running_state("123 (my (odd) game) R 1 2 3"));
        assert!(!running_state("123 (game.exe) Z 1 2 3"));
        assert!(!running_state("123 (game) X 1"));
        assert!(!running_state(""));
    }

    #[test]
    fn running_processes_are_told() {
        assert!(process_running(std::process::id()));
        assert!(!process_running(u32::MAX));
    }

    #[test]
    fn processes_have_a_start_time() {
        let dir = Path::new("/proc").join(std::process::id().to_string());
        assert!(start_time(&dir).is_some_and(|t| t > 0));
        assert_eq!(start_time(Path::new("/proc/0")), None);
    }

    /// By hand in a desktop session: `cargo test -p joystick-gobloon programs -- --ignored
    /// --nocapture` prints the program in front, the programs with windows and the Wine
    /// programs that may be in front unseen.
    #[test]
    #[ignore]
    fn prints_the_running_programs() {
        println!("front: {:?}", foreground_program());
        for p in hidden_programs() {
            println!("hidden: {} {} {}", p.pid, p.name, p.path.display());
        }
        for p in running_programs() {
            println!("{} {} {}", p.pid, p.name, p.path.display());
        }
    }

    #[test]
    fn wine_paths_are_found_in_the_prefix() {
        let root = std::env::temp_dir().join(format!("gobloon-wine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let prefix = root.join("pfx");
        std::fs::create_dir_all(prefix.join("drive_c/Games/Flight")).unwrap();
        std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
        let exe = prefix.join("drive_c/Games/Flight/Flight.exe");
        std::fs::write(&exe, "").unwrap();
        let found = unix_path(r"C:\Games\Flight\Flight.exe", &Some(prefix.clone())).unwrap();
        assert_eq!(found, std::fs::canonicalize(&exe).unwrap());
        assert_eq!(
            unix_path(r"C:\Games\Missing.exe", &Some(prefix.clone())),
            None
        );
        assert_eq!(unix_path("Flight.exe", &Some(prefix)), None);
        let env = b"HOME=/home/h0use\0STEAM_COMPAT_DATA_PATH=/s/compatdata/1\0";
        assert_eq!(wine_prefix(env), Some(PathBuf::from("/s/compatdata/1/pfx")));
        let env = b"WINEPREFIX=/w\0STEAM_COMPAT_DATA_PATH=/s\0";
        assert_eq!(wine_prefix(env), Some(PathBuf::from("/w")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn this_process_is_a_program() {
        let me = process(std::process::id()).unwrap();
        assert_eq!(me.path, std::env::current_exe().unwrap());
    }
}
