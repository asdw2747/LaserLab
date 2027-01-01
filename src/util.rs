use anyhow::{Context, Result, bail};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, Weak, mpsc};
use std::time::Duration;

use crate::progress::Reporter;

type SharedChild = Arc<Mutex<Child>>;

fn active_children_registry() -> &'static Mutex<Vec<Weak<Mutex<Child>>>> {
    static REGISTRY: OnceLock<Mutex<Vec<Weak<Mutex<Child>>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
}

fn spawn_tracked(cmd: &mut Command, what: &str) -> Result<SharedChild> {
    hide_console(cmd);
    let child = cmd
        .spawn()
        .with_context(|| format!("failed to start {what}: {cmd:?}"))?;
    let shared = Arc::new(Mutex::new(child));
    let registry = active_children_registry();
    let mut tracked = registry.lock().unwrap();
    tracked.retain(|weak| weak.strong_count() > 0);
    tracked.push(Arc::downgrade(&shared));
    Ok(shared)
}

/// Kill any child process still running (used during GUI shutdown and
/// cancellation so ffmpeg/tsMuxeR cannot keep locks on cache/temp files).
pub fn terminate_active_children() {
    let registry = active_children_registry();
    let tracked = registry.lock().unwrap();
    for weak in tracked.iter() {
        if let Some(child) = weak.upgrade() {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
            }
        }
    }
}

fn kill_and_wait(shared: &SharedChild) {
    if let Ok(mut child) = shared.lock() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn u16b(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}

pub fn u32b(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

/// MPEG-2 section CRC (polynomial 0x04C11DB7, no reflection).
pub fn crc32_mpeg(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= (byte as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

pub fn command_error(cmd: &Command) -> String {
    format!("{:?}", cmd)
}

pub fn run(cmd: &mut Command, what: &str) -> Result<()> {
    hide_console(cmd);
    let output = cmd
        .output()
        .with_context(|| format!("failed to start {what}: {cmd:?}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{what} failed with {}: {}\n{}",
            output.status,
            cmd_debug(cmd),
            stderr.trim()
        );
    }
    if std::env::var_os("LASERLAB_VERBOSE").is_some() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.trim().is_empty() {
            eprintln!("{}", stderr.trim());
        }
    }
    Ok(())
}

/// Run a process while polling the reporter's cancel flag. Stdout/stderr are
/// drained on reader threads so long-running tools cannot block on full pipes.
pub fn run_cancellable(cmd: &mut Command, what: &str, reporter: &Reporter) -> Result<()> {
    reporter.check_cancel()?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let shared = spawn_tracked(cmd, what)?;
    let (stdout, stderr) = {
        let mut child = shared.lock().unwrap();
        (child.stdout.take(), child.stderr.take())
    };
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let status = loop {
        if reporter.cancelled() {
            kill_and_wait(&shared);
            let _ = out_thread.join();
            let _ = err_thread.join();
            bail!("build cancelled");
        }
        let waited = {
            let mut child = shared.lock().unwrap();
            child.try_wait()
        };
        match waited {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(err) => {
                let _ = out_thread.join();
                let _ = err_thread.join();
                return Err(err).with_context(|| format!("could not wait for {what}"));
            }
        }
    };
    let _stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    let stderr_text = String::from_utf8_lossy(&stderr);
    if !status.success() {
        bail!(
            "{what} failed with {status}: {}\n{}",
            cmd_debug(cmd),
            stderr_text.trim()
        );
    }
    if std::env::var_os("LASERLAB_VERBOSE").is_some() && !stderr_text.trim().is_empty() {
        eprintln!("{}", stderr_text.trim());
    }
    Ok(())
}

/// Run a child while inheriting stdio (for CLI check subprocesses) with the
/// shared hidden-console treatment on Windows.
pub fn run_status(cmd: &mut Command, what: &str) -> Result<()> {
    hide_console(cmd);
    let status = cmd
        .status()
        .with_context(|| format!("could not run {what}: {cmd:?}"))?;
    if !status.success() {
        bail!("{what} reported a problem");
    }
    Ok(())
}

pub fn run_capture(cmd: &mut Command, what: &str) -> Result<Vec<u8>> {
    hide_console(cmd);
    let output = cmd
        .output()
        .with_context(|| format!("failed to start {what}: {cmd:?}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{what} failed with {}: {}\n{}",
            output.status,
            cmd_debug(cmd),
            stderr.trim()
        );
    }
    Ok(output.stdout)
}

fn cmd_debug(cmd: &Command) -> String {
    format!("{cmd:?}")
}

#[cfg(windows)]
pub(crate) fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub(crate) fn hide_console(_cmd: &mut Command) {}

fn tool_file_name(name: &str) -> String {
    #[cfg(windows)]
    {
        if name.to_ascii_lowercase().ends_with(".exe") {
            name.to_string()
        } else {
            format!("{name}.exe")
        }
    }
    #[cfg(not(windows))]
    {
        name.to_string()
    }
}

fn existing_tool(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        Some(path.to_path_buf())
    } else {
        None
    }
}

fn bundled_tool_candidates(exe: &Path, name: &str) -> Vec<PathBuf> {
    let file = tool_file_name(name);
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe.parent() {
        roots.push(dir.to_path_buf());
    }
    if let Ok(canonical) = std::fs::canonicalize(exe) {
        if let Some(dir) = canonical.parent() {
            let dir = dir.to_path_buf();
            if !roots.contains(&dir) {
                roots.push(dir);
            }
        }
    }
    let mut candidates = Vec::new();
    for root in roots {
        candidates.push(root.join("tools").join(&file));
        candidates.push(root.join(&file));
        if let Some(parent) = root.parent() {
            candidates.push(parent.join("tools").join(&file));
            candidates.push(parent.join(&file));
        }
    }
    candidates
}

fn resolve_bundled_tool(exe: &Path, name: &str) -> Option<PathBuf> {
    bundled_tool_candidates(exe, name)
        .into_iter()
        .find_map(|candidate| existing_tool(&candidate))
}

/// Locate a bundled tool next to the running executable (`tools/<name>`,
/// sibling `<name>`, or the parent folder variants), then fall back to the
/// current directory and `PATH`.
pub fn resolve_tool(name: &str) -> Option<PathBuf> {
    let env_name = name.to_ascii_uppercase();
    if let Some(value) = std::env::var_os(&env_name) {
        let path = PathBuf::from(value);
        if path.components().count() > 1 || path.is_file() {
            return existing_tool(&path).or(Some(path));
        }
        if let Some(found) = find_tool(&path.to_string_lossy()) {
            return Some(found);
        }
    }
    let file = tool_file_name(name);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(found) = resolve_bundled_tool(&exe, name) {
            return Some(found);
        }
    }
    if let Ok(dir) = std::env::current_dir() {
        if let Some(found) = existing_tool(&dir.join("tools").join(&file)) {
            return Some(found);
        }
    }
    #[cfg(debug_assertions)]
    {
        let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tools")
            .join(&file);
        if let Some(found) = existing_tool(&dev) {
            return Some(found);
        }
    }
    find_tool(name)
}

pub fn find_tool(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let candidates = [tool_file_name(name), name.to_string()];
    for dir in std::env::split_paths(&path) {
        for candidate in &candidates {
            let p = dir.join(candidate);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn ffmpeg() -> PathBuf {
    resolve_tool("ffmpeg").unwrap_or_else(|| PathBuf::from(tool_file_name("ffmpeg")))
}

pub fn ffprobe() -> PathBuf {
    resolve_tool("ffprobe").unwrap_or_else(|| PathBuf::from(tool_file_name("ffprobe")))
}

pub fn tsmuxer() -> PathBuf {
    resolve_tool("tsmuxer").unwrap_or_else(|| PathBuf::from(tool_file_name("tsmuxer")))
}

#[derive(Debug, Clone)]
pub struct ToolReport {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub tsmuxer: PathBuf,
    pub issues: Vec<String>,
}

impl ToolReport {
    pub fn ok(&self) -> bool {
        self.issues.is_empty()
    }
}

/// Check that ffmpeg/ffprobe are available and have the codecs this version
/// needs. Uses the same bundled-first lookup as encoding.
pub fn check_tools() -> ToolReport {
    let ffmpeg = ffmpeg();
    let ffprobe = ffprobe();
    let tsmuxer_path = tsmuxer();
    let mut issues = Vec::new();
    let mut probe_cmd = Command::new(&ffprobe);
    probe_cmd.arg("-version");
    hide_console(&mut probe_cmd);
    match probe_cmd.output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => issues.push(format!(
            "ffprobe failed ({}): {}",
            ffprobe.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(err) => issues.push(format!("ffprobe not found ({}): {err}", ffprobe.display())),
    }
    let mut enc_cmd = Command::new(&ffmpeg);
    enc_cmd.args(["-hide_banner", "-encoders"]);
    hide_console(&mut enc_cmd);
    match enc_cmd.output() {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout);
            for encoder in ["libx264", "ac3"] {
                if !text.lines().any(|line| {
                    line.split_whitespace()
                        .nth(1)
                        .is_some_and(|name| name == encoder)
                }) {
                    issues.push(format!("ffmpeg has no {encoder} encoder"));
                }
            }
        }
        Ok(output) => issues.push(format!(
            "ffmpeg failed ({}): {}",
            ffmpeg.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(err) => issues.push(format!("ffmpeg not found ({}): {err}", ffmpeg.display())),
    }
    let mut tsmuxer_cmd = Command::new(&tsmuxer_path);
    tsmuxer_cmd.arg("--version");
    hide_console(&mut tsmuxer_cmd);
    match tsmuxer_cmd.output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => issues.push(format!(
            "tsmuxer failed ({}): {}",
            tsmuxer_path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(err) => issues.push(format!(
            "tsmuxer not found ({}): {err}. Install tsMuxer with `tsmuxer` on PATH, or place tsmuxer.exe in the app's tools folder.",
            tsmuxer_path.display()
        )),
    }
    ToolReport {
        ffmpeg,
        ffprobe,
        tsmuxer: tsmuxer_path,
        issues,
    }
}

/// Run a command that writes ffmpeg `-progress pipe:1` lines to stdout.
/// The child is killed if the reporter's cancel flag is set.
pub fn run_ffmpeg(
    cmd: &mut Command,
    what: &str,
    duration: f64,
    reporter: &Reporter,
    label: &str,
    base: f32,
    span: f32,
) -> Result<()> {
    reporter.check_cancel()?;
    hide_console(cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let shared = spawn_tracked(cmd, what)?;
    let (stdout, stderr) = {
        let mut child = shared.lock().unwrap();
        (child.stdout.take(), child.stderr.take())
    };
    let stderr_text = Arc::new(Mutex::new(String::new()));
    let stderr_buf = Arc::clone(&stderr_text);
    let err_thread = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        if let Some(stderr) = stderr {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut guard = stderr_buf.lock().unwrap();
                guard.push_str(&line);
                guard.push('\n');
            }
        }
    });
    let (progress_tx, progress_rx) = mpsc::channel::<f32>();
    let out_thread = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        if let Some(stdout) = stdout {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(value) = line.strip_prefix("out_time_us=") {
                    if let Ok(us) = value.trim().parse::<i64>() {
                        if us >= 0 && duration > 0.0 {
                            let _ = progress_tx.send((us as f64 / 1_000_000.0 / duration) as f32);
                        }
                    }
                }
            }
        }
    });
    let status = loop {
        if reporter.cancelled() {
            kill_and_wait(&shared);
            let _ = out_thread.join();
            let _ = err_thread.join();
            bail!("build cancelled");
        }
        while let Ok(fraction) = progress_rx.try_recv() {
            reporter.progress(base + span * fraction.clamp(0.0, 1.0), label);
        }
        let waited = {
            let mut child = shared.lock().unwrap();
            child.try_wait()
        };
        match waited? {
            Some(status) => break status,
            None => std::thread::sleep(Duration::from_millis(80)),
        }
    };
    let _ = out_thread.join();
    let _ = err_thread.join();
    while let Ok(fraction) = progress_rx.try_recv() {
        reporter.progress(base + span * fraction.clamp(0.0, 1.0), label);
    }
    if !status.success() {
        let err = stderr_text.lock().unwrap().clone();
        bail!(
            "{what} failed with {status}: {}\n{}",
            cmd_debug(cmd),
            err.trim()
        );
    }
    Ok(())
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)
        .with_context(|| format!("could not create directory {}", path.display()))
}

pub fn copy_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        ensure_dir(parent)?;
    }
    std::fs::copy(from, to)
        .with_context(|| format!("could not copy {} to {}", from.display(), to.display()))?;
    Ok(())
}

/// Hard-link when the files are on the same filesystem (fast for a large
/// cached title), otherwise copy.
pub fn link_or_copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        ensure_dir(parent)?;
    }
    if to.exists() {
        let _ = std::fs::remove_file(to);
    }
    match std::fs::hard_link(from, to) {
        Ok(()) => Ok(()),
        Err(_) => copy_file(from, to),
    }
}

pub fn sanitize_clip_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push('_');
        }
    }
    if out.is_empty() {
        "disc".to_string()
    } else {
        out
    }
}

pub fn relative_to(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

pub fn fmt_time(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn parse_fps(s: &str) -> Result<(u32, u32)> {
    let (num, den) = s
        .split_once('/')
        .ok_or_else(|| anyhow::anyhow!("fps must look like 24000/1001"))?;
    let num: u32 = num.trim().parse()?;
    let den: u32 = den.trim().parse()?;
    if num == 0 || den == 0 {
        bail!("fps numerator and denominator must be positive");
    }
    Ok((num, den))
}

/// Per-user LaserLab configuration directory. `LASERLAB_CONFIG_DIR` overrides
/// the platform default (useful for tests and portable runs).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LASERLAB_CONFIG_DIR").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(PathBuf::from(appdata).join("LaserLab"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("LaserLab"),
            );
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
            return Some(PathBuf::from(dir).join("laserlab"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Some(PathBuf::from(home).join(".config").join("laserlab"));
        }
    }
    None
}

#[cfg(windows)]
fn startup_log_file() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(local).join("LaserLab").join("startup.log"));
    }
    Some(std::env::temp_dir().join("LaserLab").join("startup.log"))
}

#[cfg(windows)]
fn write_startup_log(message: &str) {
    let Some(path) = startup_log_file() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(file, "[v{}] {message}", env!("CARGO_PKG_VERSION"));
    }
}

#[cfg(windows)]
fn wide_string(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn show_message_box(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            utype: u32,
        ) -> i32;
    }
    let text = wide_string(message);
    let caption = wide_string("LaserLab");
    // MB_OK | MB_ICONERROR | MB_SETFOREGROUND
    const FLAGS: u32 = 0x0000_0010 | 0x0001_0000;
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), FLAGS);
    }
}

/// Report a startup error, writing `%LOCALAPPDATA%\LaserLab\startup.log` and
/// showing a native message box on Windows GUI-subsystem launches.
pub fn report_startup_error(context: &str, message: &str) {
    #[cfg(windows)]
    {
        write_startup_log(&format!("{context}: {message}"));
        show_message_box(&format!("{context}\n\n{message}"));
    }
    #[cfg(not(windows))]
    {
        eprintln!("{context}: {message}");
    }
}

/// Install a panic hook that logs crashes and shows a Windows message box so
/// GUI-subsystem startup failures are never silent.
pub fn install_startup_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = if let Some(text) = info.payload().downcast_ref::<&str>() {
            (*text).to_string()
        } else if let Some(text) = info.payload().downcast_ref::<String>() {
            text.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let message = format!(
            "LaserLab v{} encountered an unexpected error at {location}:\n{payload}",
            env!("CARGO_PKG_VERSION")
        );
        #[cfg(windows)]
        {
            write_startup_log(&message);
            show_message_box(&message);
        }
        #[cfg(not(windows))]
        let _ = &message;
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::Reporter;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    #[test]
    fn run_cancellable_kills_long_running_child_on_cancel() {
        let mut cmd = if cfg!(windows) {
            let mut cmd = Command::new("cmd");
            cmd.args(["/C", "ping -n 6 127.0.0.1 >NUL"]);
            cmd
        } else {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "sleep 5"]);
            cmd
        };
        let (tx, _rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let reporter = Reporter::channel(tx, Arc::clone(&cancel));
        let flag = Arc::clone(&cancel);
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let err = run_cancellable(&mut cmd, "fake tsMuxeR mux", &reporter).unwrap_err();
        trigger.join().unwrap();
        assert!(format!("{err:#}").contains("cancelled"));
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "cancellable child should stop promptly"
        );
    }

    #[test]
    fn bundled_tools_resolve_from_executable_directory_before_path() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("LaserLab");
        std::fs::create_dir_all(app.join("tools")).unwrap();
        let exe = app.join("LaserLab.exe");
        std::fs::write(&exe, b"fake exe").unwrap();
        let bundled = app.join("tools").join(tool_file_name("tsmuxer"));
        std::fs::write(&bundled, b"bundled tsmuxer").unwrap();

        let candidates = bundled_tool_candidates(&exe, "tsmuxer");
        assert_eq!(candidates.first(), Some(&bundled));
        assert_eq!(resolve_bundled_tool(&exe, "tsmuxer"), Some(bundled.clone()));

        let sibling = app.join(tool_file_name("tsmuxer"));
        std::fs::remove_file(&bundled).unwrap();
        std::fs::write(&sibling, b"sibling tsmuxer").unwrap();
        assert_eq!(resolve_bundled_tool(&exe, "tsmuxer"), Some(sibling));
    }
}
