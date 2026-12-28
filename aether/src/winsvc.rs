//! Windows service: `--service-install [options]`, `--service-uninstall`, and the hidden
//! `--service-run` that the service control manager starts.

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

const NAME: &str = "AetherX";

static STOP: AtomicBool = AtomicBool::new(false);
static STATUS_HANDLE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static RUNNER: OnceLock<fn(Vec<String>) -> u8> = OnceLock::new();
static ARGS: OnceLock<Vec<String>> = OnceLock::new();

#[repr(C)]
struct ServiceStatus {
    service_type: u32,
    current_state: u32,
    controls_accepted: u32,
    win32_exit_code: u32,
    specific_exit_code: u32,
    check_point: u32,
    wait_hint: u32,
}

#[repr(C)]
struct TableEntry {
    name: *const u16,
    main: Option<unsafe extern "system" fn(u32, *mut *mut u16)>,
}

#[link(name = "advapi32")]
extern "system" {
    fn StartServiceCtrlDispatcherW(table: *const TableEntry) -> i32;
    fn RegisterServiceCtrlHandlerExW(
        name: *const u16,
        handler: unsafe extern "system" fn(u32, u32, *mut c_void, *mut c_void) -> u32,
        context: *mut c_void,
    ) -> *mut c_void;
    fn SetServiceStatus(handle: *mut c_void, status: *const ServiceStatus) -> i32;
}

const STOPPED: u32 = 1;
const STOP_PENDING: u32 = 3;
const RUNNING: u32 = 4;

/// Resolves once the service control manager asks the service to stop. Never resolves otherwise.
pub async fn stop_requested() {
    while !STOP.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn wide(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text).encode_wide().chain(Some(0)).collect()
}

fn report(state: u32, exit: u8) {
    let status = ServiceStatus {
        service_type: 0x10, // SERVICE_WIN32_OWN_PROCESS
        current_state: state,
        // SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        controls_accepted: if state == RUNNING { 0x1 | 0x4 } else { 0 },
        // ERROR_SERVICE_SPECIFIC_ERROR, so the recovery actions see a failure.
        win32_exit_code: if exit == 0 { 0 } else { 1066 },
        specific_exit_code: u32::from(exit),
        check_point: 0,
        wait_hint: if state == STOP_PENDING { 20_000 } else { 0 },
    };
    // SAFETY: the handle came from RegisterServiceCtrlHandlerExW; `status` is valid for the call.
    unsafe { SetServiceStatus(STATUS_HANDLE.load(Ordering::SeqCst), &status) };
}

unsafe extern "system" fn handler(
    control: u32,
    _event: u32,
    _data: *mut c_void,
    _context: *mut c_void,
) -> u32 {
    match control {
        // SERVICE_CONTROL_STOP, SERVICE_CONTROL_SHUTDOWN
        1 | 5 => {
            report(STOP_PENDING, 0);
            STOP.store(true, Ordering::SeqCst);
            0
        }
        // SERVICE_CONTROL_INTERROGATE
        4 => 0,
        _ => 120, // ERROR_CALL_NOT_IMPLEMENTED
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut *mut u16) {
    let name = wide(NAME);
    // SAFETY: `name` is NUL terminated and `handler` lives as long as the program.
    let handle = unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), handler, null_mut()) };
    if handle.is_null() {
        return;
    }
    STATUS_HANDLE.store(handle, Ordering::SeqCst);
    report(RUNNING, 0);
    let exit = match (RUNNER.get(), ARGS.get()) {
        (Some(run), Some(args)) => run(args.clone()),
        _ => 1,
    };
    report(STOPPED, exit);
}

fn exe_path() -> io::Result<PathBuf> {
    std::env::current_exe()
}

/// Hands this process to the service control manager. Call before any thread is started.
fn dispatch(args: Vec<String>, run: fn(Vec<String>) -> u8) -> io::Result<()> {
    // A service starts in System32; the identity and wintun.dll are beside the program.
    if let Some(dir) = exe_path()?.parent() {
        std::env::set_current_dir(dir)?;
        if std::env::var_os("AETHER_LOG_FILE").is_none() {
            std::env::set_var("AETHER_LOG_FILE", dir.join("aetherx-service.log"));
        }
    }
    let _ = RUNNER.set(run);
    let _ = ARGS.set(args);
    let name = wide(NAME);
    let table = [
        TableEntry {
            name: name.as_ptr(),
            main: Some(service_main),
        },
        TableEntry {
            name: null(),
            main: None,
        },
    ];
    // SAFETY: the table ends with a null entry and outlives the call, which blocks until stop.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Quotes one argument the way the C runtime splits a command line.
fn quote(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

fn sc(args: &[&str]) -> io::Result<()> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let output = Command::new(PathBuf::from(root).join("System32").join("sc.exe"))
        .args(args)
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "sc {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stdout).trim()
    )))
}

fn install(options: &[String]) -> io::Result<()> {
    let exe = exe_path()?;
    // The service runs as SYSTEM: a program a normal user can replace would hand them the machine.
    let protected = std::env::var_os("ProgramFiles")
        .is_some_and(|root| exe.starts_with(PathBuf::from(root)));
    if !protected {
        return Err(io::Error::other(
            "copy aether.exe and wintun.dll into a folder under Program Files and install from there",
        ));
    }
    let defaults = ["--auto".to_string(), "--tun".to_string()];
    let options = if options.is_empty() {
        &defaults[..]
    } else {
        options
    };
    let mut command = format!("{} --service-run", quote(&exe.to_string_lossy()));
    for option in options {
        command.push(' ');
        command.push_str(&quote(option));
    }
    sc(&["create", NAME, "binPath=", &command, "start=", "auto"])?;
    sc(&["failure", NAME, "reset=", "86400", "actions=", "restart/5000/restart/10000/restart/60000"])?;
    sc(&["failureflag", NAME, "1"])?;
    sc(&["start", NAME])
}

fn uninstall() -> io::Result<()> {
    // Already stopped is not an error here.
    let _ = sc(&["stop", NAME]);
    std::thread::sleep(Duration::from_secs(8));
    sc(&["delete", NAME])?;
    crate::wfp::remove()
}

/// Handles the `--service-*` commands. `None` means the arguments are an ordinary run.
pub fn handle(args: &[String], run: fn(Vec<String>) -> u8) -> Option<io::Result<()>> {
    let rest = args.get(1..).unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("--service-install") => Some(install(rest)),
        Some("--service-uninstall") => Some(uninstall()),
        Some("--service-run") => Some(dispatch(rest.to_vec(), run)),
        _ => None,
    }
}
