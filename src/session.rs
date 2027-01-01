//! PTY session: portable-pty + alacritty_terminal.
//!
//! One `Session` per tab. The reader thread owns the PTY read side and pushes
//! bytes into an async channel; the UI task drains it and feeds the terminal
//! state machine. Terminal events (title, exit) travel the same channel.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtyPair, PtySize};
use smol::channel::{bounded, Receiver, Sender};

use crate::image_osc::{compute_image_grid_size, Osc1337Scanner, OscScannerEvent};

/// An inline graphic placed on the terminal grid.
#[derive(Clone)]
pub struct PlacedImage {
    #[allow(dead_code)]
    pub id: usize,
    pub image: Arc<gpui::RenderImage>,
    pub anchor_line: i32,
    pub col: usize,
    pub cols: usize,
    pub rows: usize,
    pub is_alt_screen: bool,
}

/// Screen layout metrics for the floating scrollbar indicator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGeometry {
    pub bounds_right: f32,
    pub bounds_top: f32,
    pub bounds_bottom: f32,
    pub thumb_top: f32,
    pub thumb_height: f32,
    pub travel_space: f32,
    pub history: usize,
    pub offset: usize,
}


/// Minimal grid dimensions for `Term`.
pub struct TermSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// Messages flowing from the PTY side into the UI.
pub enum SessionMsg {
    /// Raw bytes from the shell.
    Output(Vec<u8>),
    /// Terminal events (title, exit, bell, ...).
    Event(Event),
}

/// Bridges alacritty events into the session channel (called on the UI thread
/// while feeding, and by the terminal itself for title changes).
#[derive(Clone)]
pub struct EventProxy {
    tx: Sender<SessionMsg>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let _ = self.tx.try_send(SessionMsg::Event(event));
    }
}

/// Which program a new session runs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Profile {
    /// PowerShell 7 (`pwsh`), falling back to Windows PowerShell.
    PowerShell,
    /// PowerShell 7 specifically.
    Pwsh,
    /// Command Prompt (`cmd.exe`).
    Cmd,
    /// `wsl.exe` â€” the default distro's login shell via Windows Subsystem for
    /// Linux. The ConPTY path is identical; wsl.exe maps the Windows cwd.
    Wsl,
    /// `wsl.exe -d <distro>` â€” a specific registered WSL distro.
    WslDistro(String),
    /// Git for Windows bash.
    GitBash,
    /// OpenCode CLI session.
    OpenCode,
    /// Claude Code CLI session.
    Claude,
    /// Antigravity CLI session.
    Antigravity,
    /// Custom tool session.
    CustomTool { name: String, path: String },
    /// Manually configured or imported profile (e.g. from Windows Terminal).
    Custom(crate::discovery::CustomProfile),
}

impl Profile {
    pub fn as_str(&self) -> &'static str {
        match self {
            Profile::PowerShell => "powershell",
            Profile::Pwsh => "pwsh",
            Profile::Cmd => "cmd",
            Profile::Wsl | Profile::WslDistro(_) => "wsl",
            Profile::GitBash => "gitbash",
            Profile::OpenCode => "opencode",
            Profile::Claude => "claude",
            Profile::Antigravity => "antigravity",
            Profile::CustomTool { .. } => "tool",
            Profile::Custom(_) => "custom",
        }
    }

    pub fn to_serialized_id(&self) -> String {
        match self {
            Profile::PowerShell => "powershell".to_string(),
            Profile::Pwsh => "pwsh".to_string(),
            Profile::Cmd => "cmd".to_string(),
            Profile::Wsl => "wsl".to_string(),
            Profile::WslDistro(distro) => format!("wsl:{distro}"),
            Profile::GitBash => "gitbash".to_string(),
            Profile::OpenCode => "opencode".to_string(),
            Profile::Claude => "claude".to_string(),
            Profile::Antigravity => "antigravity".to_string(),
            Profile::CustomTool { name, .. } => format!("tool:{name}"),
            Profile::Custom(cp) => format!("custom:{}", cp.id),
        }
    }

    pub fn from_name(s: &str) -> Self {
        if let Some(distro) = s.strip_prefix("wsl:") {
            return Profile::WslDistro(distro.to_string());
        }
        match s.to_ascii_lowercase().as_str() {
            "pwsh" | "powershell 7" => Profile::Pwsh,
            "cmd" | "command prompt" => Profile::Cmd,
            "wsl" => Profile::Wsl,
            "gitbash" | "git bash" | "bash" => Profile::GitBash,
            "opencode" => Profile::OpenCode,
            "claude" | "claude code" => Profile::Claude,
            "agy" | "antigravity" => Profile::Antigravity,
            other => {
                if crate::wsl::is_known_distro(other) {
                    Profile::WslDistro(other.to_string())
                } else {
                    Profile::PowerShell
                }
            }
        }
    }
}

#[cfg(windows)]
pub struct JobObject {
    handle: *mut core::ffi::c_void,
}

#[cfg(windows)]
impl JobObject {
    pub fn new() -> Option<Self> {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateJobObjectW(lpJobAttributes: *mut core::ffi::c_void, lpName: *const u16) -> *mut core::ffi::c_void;
            fn SetInformationJobObject(
                hJob: *mut core::ffi::c_void,
                JobObjectInformationClass: u32,
                lpJobObjectInformation: *const core::ffi::c_void,
                cbJobObjectInformationLength: u32,
            ) -> i32;
        }

        #[repr(C)]
        struct JOBOBJECT_BASIC_LIMIT_INFORMATION {
            per_process_user_time_limit: i64,
            per_job_user_time_limit: i64,
            limit_flags: u32,
            minimum_working_set_size: usize,
            maximum_working_set_size: usize,
            active_process_limit: u32,
            affinity: usize,
            priority_class: u32,
            scheduling_class: u32,
        }

        #[repr(C)]
        struct IO_COUNTERS {
            read_operation_count: u64,
            write_operation_count: u64,
            other_operation_count: u64,
            read_transfer_count: u64,
            write_transfer_count: u64,
            other_transfer_count: u64,
        }

        #[repr(C)]
        struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            basic_limit_information: JOBOBJECT_BASIC_LIMIT_INFORMATION,
            io_info: IO_COUNTERS,
            process_memory_limit: usize,
            job_memory_limit: usize,
            peak_process_memory_limit: usize,
            peak_job_memory_limit: usize,
        }

        const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
        const JOB_OBJECT_LIMIT_BREAKAWAY_OK: u32 = 0x0800;
        const JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK: u32 = 0x1000;
        const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;

        unsafe {
            let handle = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
            if handle.is_null() {
                return None;
            }

            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_BREAKAWAY_OK
                | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;

            let ok = SetInformationJobObject(
                handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );

            if ok == 0 {
                #[link(name = "kernel32")]
                unsafe extern "system" {
                    fn CloseHandle(hObject: *mut core::ffi::c_void) -> i32;
                }
                CloseHandle(handle);
                return None;
            }

            Some(Self { handle })
        }
    }

    pub fn assign_process(&self, pid: u32) -> bool {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: i32, dwProcessId: u32) -> *mut core::ffi::c_void;
            fn AssignProcessToJobObject(hJob: *mut core::ffi::c_void, hProcess: *mut core::ffi::c_void) -> i32;
            fn CloseHandle(hObject: *mut core::ffi::c_void) -> i32;
        }

        const PROCESS_SET_QUOTA: u32 = 0x0100;
        const PROCESS_TERMINATE: u32 = 0x0001;

        unsafe {
            let h_proc = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if h_proc.is_null() {
                return false;
            }
            let res = AssignProcessToJobObject(self.handle, h_proc);
            CloseHandle(h_proc);
            res != 0
        }
    }
}

#[cfg(windows)]
impl Drop for JobObject {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn CloseHandle(hObject: *mut core::ffi::c_void) -> i32;
            }
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(windows)]
pub fn init_process_job_object() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn AssignProcessToJobObject(hJob: *mut core::ffi::c_void, hProcess: *mut core::ffi::c_void) -> i32;
    }
    if let Some(job) = JobObject::new() {
        unsafe {
            // Assign our process to this job. All children spawned by Atlas will inherit it.
            let _ = AssignProcessToJobObject(job.handle, GetCurrentProcess());
        }
        // Leak the job handle deliberately so it stays alive until Atlas exits, at which point
        // the Windows kernel closes the job and terminates all child processes automatically.
        std::mem::forget(job);
    }
}

#[allow(dead_code)]
#[cfg(not(windows))]
pub fn init_process_job_object() {}

#[cfg(windows)]
pub fn terminate_process_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(not(windows))]
pub fn terminate_process_tree(_pid: u32) {}

#[cfg(windows)]
pub fn trim_working_set() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn SetProcessWorkingSetSize(hProcess: *mut core::ffi::c_void, dwMinimumWorkingSetSize: usize, dwMaximumWorkingSetSize: usize) -> i32;
    }
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}

/// Linux-side startup location for a WSL session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WslStartDir {
    /// The Linux user's `$HOME` (never Windows `%USERPROFILE%` or `/mnt/c/...`).
    Home,
    /// A Linux path (including `/mnt/...`) or a `~/...` shorthand.
    Directory(String),
}

/// Build extra `wsl.exe` argv entries for a WSL start directory.
///
/// `wsl.exe --cd ~` is treated as a literal directory name by WSL rather than
/// expanded to `$HOME`, so Home (and `~/...`) launches a small `/bin/sh` wrapper
/// that cds using Linux `$HOME` and then `exec`s the user's login shell.
/// Relative `~/...` paths are passed as a positional argv item (`$1`), never
/// interpolated into the shell script text.
pub fn wsl_launch_args(start: &WslStartDir) -> Vec<String> {
    let home_script = r#"cd "$HOME" || cd /; exec "${SHELL:-/bin/sh}" -l"#.to_string();
    match start {
        WslStartDir::Home => vec![
            "--cd".into(),
            "/".into(),
            "-e".into(),
            "/bin/sh".into(),
            "-c".into(),
            home_script,
        ],
        WslStartDir::Directory(path) if path == "~" => wsl_launch_args(&WslStartDir::Home),
        WslStartDir::Directory(path) => {
            if let Some(rest) = path.strip_prefix("~/") {
                vec![
                    "--cd".into(),
                    "/".into(),
                    "-e".into(),
                    "/bin/sh".into(),
                    "-c".into(),
                    r#"cd "$HOME/$1" 2>/dev/null || cd "$HOME"; exec "${SHELL:-/bin/sh}" -l"#.into(),
                    "atlas-wsl-start".into(),
                    rest.to_string(),
                ]
            } else {
                vec!["--cd".into(), path.clone()]
            }
        }
    }
}

pub struct Session {
    pub term: Term<EventProxy>,
    pub parser: Processor,
    pub cols: usize,
    pub rows: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    /// Grid size the pseudo-console most recently accepted. Kept separately
    /// from `cols`/`rows` so a rejected ConPTY resize is retried instead of
    /// silently leaving the child on a stale grid.
    pty_cols: usize,
    pty_rows: usize,
    /// Shell executable that was actually spawned ("pwsh" or
    /// "powershell.exe"), for the sidebar/status-bar labels.
    #[allow(dead_code)]
    pub shell: String,
    /// PID of the shell process; lets the UI poll its working directory
    /// (see `crate::cwd`).
    pub pid: Option<u32>,
    /// Scrollback limit the terminal was created with; used to prune inline
    /// images whose anchor has scrolled out of the buffer.
    scrollback_limit: usize,
    /// Last painted grid layout: (left, top, cell_width, cell_height).
    pub grid_bounds: Option<(f32, f32, f32, f32)>,
    /// Last painted scrollbar geometry for mouse drag & click hit testing.
    pub scrollbar_geometry: Option<ScrollbarGeometry>,
    /// Highest row on the visible screen containing active text or the prompt cursor.
    pub max_active_row: usize,
    /// Active inline images anchored to the terminal scrollback grid.
    pub placed_images: Vec<PlacedImage>,
    /// Pending HUD notifications parsed from OSC 1338 stream sequences.
    pub hud_notifications: Vec<String>,
    next_image_id: usize,
    osc_scanner: Osc1337Scanner,
    writer: Option<Box<dyn Write + Send>>,
    master: Box<dyn MasterPty>,
    child: Box<dyn Child + Send + Sync>,
    #[cfg(windows)]
    _job: Option<JobObject>,
}

impl Session {
    /// Spawn a shell in a new PTY for the given profile.
    ///
    /// Returns the session plus the receiver for its output/event stream. The
    /// receiver must be drained (see `AtlasView::watch`), otherwise the UI
    /// never repaints.
    pub fn spawn(
        cols: usize,
        rows: usize,
        cwd: Option<PathBuf>,
        profile: Profile,
        scrollback_lines: usize,
        wsl_cd: Option<WslStartDir>,
    ) -> anyhow::Result<(Session, Receiver<SessionMsg>)> {
        let pty_system = native_pty_system();
        let pixel_width = (cols as f32 * 8.0).round() as u16;
        let pixel_height = (rows as f32 * 16.0).round() as u16;
        let pair = pty_system.openpty(PtySize {
            rows: rows as u16,
            cols: cols as u16,
            pixel_width,
            pixel_height,
        })?;

        let PtyPair { master, slave } = pair;

        let mut opencode_path = None;
        if matches!(profile, Profile::OpenCode) {
            opencode_path = crate::discovery::find_tool_in_system("opencode");
        }
        let mut claude_path = None;
        if matches!(profile, Profile::Claude) {
            claude_path = crate::discovery::find_tool_in_system("claude");
        }
        let mut agy_path = None;
        if matches!(profile, Profile::Antigravity) {
            agy_path = crate::discovery::find_tool_in_system("agy")
                .or_else(|| crate::discovery::find_tool_in_system("antigravity"));
        }

        // Prefer explicit Linux-side WSL start directories over the Windows cwd
        // of wsl.exe. Linux `~` values use the `$HOME` wrapper built above.
        let effective_wsl_cd = if matches!(profile, Profile::Wsl | Profile::WslDistro(_)) {
            wsl_cd.or_else(|| {
                cwd.as_ref().and_then(|dir| {
                    let s = dir.to_string_lossy().replace('\\', "/");
                    if s == "~" {
                        Some(WslStartDir::Home)
                    } else if s.starts_with('/') || s.starts_with("~/") {
                        Some(WslStartDir::Directory(s))
                    } else {
                        None
                    }
                })
            })
        } else {
            None
        };

        let candidates_vec: Vec<String> = match &profile {
            Profile::PowerShell | Profile::Pwsh => vec!["pwsh".into(), "powershell.exe".into()],
            Profile::Cmd => vec!["cmd.exe".into()],
            Profile::Wsl | Profile::WslDistro(_) => vec!["wsl.exe".into()],
            // Never fall back to a bare `bash.exe`: on Windows that name is
            // usually the Microsoft Store WSL launcher (WindowsApps), not Git
            // for Windows. Resolve Git's own bash explicitly so the Git Bash
            // profile cannot silently open a WSL distro.
            Profile::GitBash => crate::discovery::git_bash_candidates(),
            Profile::OpenCode => {
                let mut v = Vec::new();
                if let Some(ref path) = opencode_path {
                    if path.ends_with(".cmd") || path.ends_with(".bat") {
                        let p = std::path::Path::new(path);
                        let exe_candidate = p.with_extension("exe");
                        if exe_candidate.is_file() {
                            v.push(exe_candidate.to_string_lossy().to_string());
                        } else {
                            v.push("cmd.exe".into());
                        }
                    } else {
                        v.push(path.clone());
                    }
                }
                v.push("opencode.exe".into());
                v.push("cmd.exe".into());
                v
            }
            Profile::Claude => {
                let mut v = Vec::new();
                if let Some(ref path) = claude_path {
                    if path.ends_with(".cmd") || path.ends_with(".bat") {
                        v.push("cmd.exe".into());
                    } else {
                        v.push(path.clone());
                    }
                }
                v.push("claude.exe".into());
                v.push("cmd.exe".into());
                v
            }
            Profile::Antigravity => {
                let mut v = Vec::new();
                if let Some(ref path) = agy_path {
                    if path.ends_with(".cmd") || path.ends_with(".bat") {
                        v.push("cmd.exe".into());
                    } else {
                        v.push(path.clone());
                    }
                }
                v.push("agy.exe".into());
                v.push("antigravity.exe".into());
                v.push("cmd.exe".into());
                v
            }
            Profile::CustomTool { path, .. } => {
                if path.ends_with(".cmd") || path.ends_with(".bat") {
                    vec!["cmd.exe".into()]
                } else {
                    vec![path.clone()]
                }
            }
            Profile::Custom(cp) => vec![cp.path.clone()],
        };
        let mut child: Option<Box<dyn Child + Send + Sync>> = None;
        let mut shell_used = candidates_vec.last().cloned().unwrap_or_else(|| "powershell.exe".into());
        for shell in &candidates_vec {
            let mut cmd = CommandBuilder::new(shell);
            match &profile {
                Profile::PowerShell | Profile::Pwsh => {
                    cmd.arg("-NoLogo");
                    cmd.arg("-NoExit");
                    cmd.arg("-Command");
                    cmd.arg(
                        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; \
                         $OutputEncoding=[System.Text.Encoding]::UTF8; \
                         [Console]::InputEncoding=[System.Text.Encoding]::UTF8; \
                         try { if ($PSStyle.Progress) { $PSStyle.Progress.View = 'Classic' } } catch {}; \
                         function global:atlas { \
                             if (Test-Path \"$env:ATLAS_DIR\\atlas.exe\") { \
                                 & \"$env:ATLAS_DIR\\atlas.exe\" @args \
                             } else { \
                                 $p = Start-Process -FilePath \"$env:ATLAS_EXE\" -ArgumentList $args -NoNewWindow -Wait -PassThru; \
                                 $global:LASTEXITCODE = $p.ExitCode; \
                                 $null = $p \
                             } \
                         }; \
                         function global:atlas-terminal { \
                             if (Test-Path \"$env:ATLAS_DIR\\atlas.exe\") { \
                                 & \"$env:ATLAS_DIR\\atlas.exe\" @args \
                             } else { \
                                 $p = Start-Process -FilePath \"$env:ATLAS_EXE\" -ArgumentList $args -NoNewWindow -Wait -PassThru; \
                                 $global:LASTEXITCODE = $p.ExitCode; \
                                 $null = $p \
                             } \
                         }; \
                         function global:z { \
                             if ($args.Count -eq 0) { atlas jump --list; return }; \
                             $t = (atlas jump @args).Trim(); \
                             if ($t -and (Test-Path $t)) { Set-Location $t } else { Write-Host \"Directory not found: $args\" -ForegroundColor Yellow } \
                         }; \
                         function global:jump { global:z @args }; \
                         $atlas_old = (Get-Command prompt -ErrorAction SilentlyContinue).ScriptBlock; \
                         function prompt { \
                             try { \
                                 $loc = $ExecutionContext.SessionState.Path.CurrentLocation.Path; \
                                 [System.Environment]::CurrentDirectory = $loc; \
                                 if ($loc -and ($loc -ne $global:LAST_ATLAS_DIR)) { \
                                     $global:LAST_ATLAS_DIR = $loc; \
                                     atlas jump --add \"$loc\"; \
                                 } \
                             } catch {}; \
                             if ($atlas_old) { & $atlas_old } else { 'PS ' + (Get-Location) + '> ' } \
                         }; \
                         try { \
                             if (Get-Command Register-ArgumentCompleter -ErrorAction SilentlyContinue) { \
                                 Register-ArgumentCompleter -CommandName @('z', 'jump', 'cd', 'Set-Location') -ScriptBlock { \
                                     param($c, $p, $w, $a, $f) \
                                     $preds = atlas jump --predict \"$w\"; \
                                     $preds | ForEach-Object { if ($_) { [System.Management.Automation.CompletionResult]::new($_, $_, 'ProviderContainer', $_) } } \
                                 } \
                             }; \
                             if (Get-Command Set-PSReadLineOption -ErrorAction SilentlyContinue) { \
                                 Set-PSReadLineOption -PredictionViewStyle InlineView -ErrorAction SilentlyContinue; \
                             } \
                         } catch {}; \
                         function global:update-opencode { \
                             Write-Host 'Checking for OpenCode updates...' -ForegroundColor Cyan; \
                             if (Get-Command pnpm -ErrorAction SilentlyContinue) { \
                                 pnpm update -g @opencode/cli \
                             } elseif (Get-Command npm -ErrorAction SilentlyContinue) { \
                                 npm update -g @opencode/cli \
                             } elseif (Get-Command bun -ErrorAction SilentlyContinue) { \
                                 bun update -g @opencode/cli \
                             } elseif (Get-Command scoop -ErrorAction SilentlyContinue) { \
                                 scoop update opencode \
                             } elseif (Get-Command winget -ErrorAction SilentlyContinue) { \
                                 winget upgrade opencode \
                             } else { \
                                 opencode upgrade \
                             } \
                         };"
                    );
                }
                Profile::Cmd => {}
                Profile::Wsl => {}
                Profile::WslDistro(distro) => {
                    cmd.arg("-d");
                    cmd.arg(distro);
                }
                Profile::GitBash => {
                    cmd.arg("--login");
                    cmd.arg("-i");
                }
                Profile::OpenCode => {
                    if shell == "cmd.exe" {
                        cmd.arg("/k");
                        if let Some(ref path) = opencode_path {
                            cmd.arg(path);
                        } else {
                            cmd.arg("opencode");
                        }
                    }
                }
                Profile::Claude => {
                    if shell == "cmd.exe" {
                        cmd.arg("/k");
                        if let Some(ref path) = claude_path {
                            cmd.arg(path);
                        } else {
                            cmd.arg("claude");
                        }
                    }
                }
                Profile::Antigravity => {
                    if shell == "cmd.exe" {
                        cmd.arg("/k");
                        if let Some(ref path) = agy_path {
                            cmd.arg(path);
                        } else {
                            cmd.arg("agy");
                        }
                    }
                }
                Profile::CustomTool { path, .. } => {
                    if shell == "cmd.exe" {
                        cmd.arg("/k");
                        cmd.arg(path);
                    }
                }
                Profile::Custom(cp) => {
                    for arg in &cp.args {
                        cmd.arg(arg);
                    }
                }
            }
            if let Some(start) = effective_wsl_cd.as_ref() {
                for arg in wsl_launch_args(start) {
                    cmd.arg(arg);
                }
            }
            // Ensure package manager bins and developer tools are discoverable
            if let Ok(exe) = std::env::current_exe() {
                cmd.env("ATLAS_EXE", &exe);
                if let Some(exe_dir) = exe.parent() {
                    cmd.env("ATLAS_DIR", exe_dir);
                    let shim_cmd = exe_dir.join("atlas.cmd");
                    let cmd_content = "@echo off\r\nif exist \"%~dp0atlas.exe\" (\r\n  \"%~dp0atlas.exe\" %*\r\n) else (\r\n  start /b /wait \"\" \"%~dp0atlas-terminal.exe\" %*\r\n)\r\n";
                    let _ = std::fs::write(&shim_cmd, cmd_content);

                    let shim_sh = exe_dir.join("atlas");
                    let sh_content = "#!/usr/bin/env sh\nif [ -f \"$(dirname \"$0\")/atlas.exe\" ]; then\n  exec \"$(dirname \"$0\")/atlas.exe\" \"$@\"\nelse\n  exec \"$(dirname \"$0\")/atlas-terminal.exe\" \"$@\"\nfi\n";
                    let _ = std::fs::write(&shim_sh, sh_content);
                }
            }
            // Real-time Windows Registry refresh & well-known CLI/prompt engines enrichment
            let enriched_path = crate::discovery::build_enriched_path();
            cmd.env("PATH", enriched_path);
            if let Some(comspec) = std::env::var_os("COMSPEC") {
                cmd.env("COMSPEC", comspec);
            }
            // Terminal identity every CLI tool reads for colour, locale and
            // capability detection. Without these, native tools fall back to
            // the Windows console defaults.
            cmd.env("TERM", "xterm-256color");
            cmd.env("COLORTERM", "truecolor");
            cmd.env("LANG", "en_US.UTF-8");
            cmd.env("LC_ALL", "en_US.UTF-8");
            cmd.env("WT_SESSION", "1");
            cmd.env("TERM_PROGRAM", "Atlas");
            cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
            if matches!(profile, Profile::Wsl | Profile::WslDistro(_)) {
                // wsl.exe starts a Linux process from a Windows one; only
                // variables listed in WSLENV are copied into the distro. Without
                // this, fastfetch and other CLIs inside WSL see no terminal
                // identity at all (TERM_PROGRAM is what they report).
                let mut wsl_env = std::env::var("WSLENV").unwrap_or_default();
                for var in ["TERM_PROGRAM", "TERM_PROGRAM_VERSION", "COLORTERM", "TERM", "ATLAS_EXE", "ATLAS_DIR"] {
                    // Already listed, with or without a WSLENV flag (`/p`, `/u`â€¦).
                    let listed = wsl_env
                        .split(':')
                        .any(|entry| entry.split('/').next() == Some(var));
                    if listed {
                        continue;
                    }
                    if !wsl_env.is_empty() {
                        wsl_env.push(':');
                    }
                    wsl_env.push_str(var);
                    wsl_env.push_str("/u");
                }
                cmd.env("WSLENV", wsl_env);
            }
            if effective_wsl_cd.is_none() {
                if let Some(dir) = cwd.as_ref() {
                    if dir.is_dir() {
                        cmd.cwd(dir.clone());
                    }
                }
            }
            match slave.spawn_command(cmd) {
                Ok(spawned) => {
                    child = Some(spawned);
                    shell_used = shell.clone();
                    break;
                }
                Err(_) => continue,
            }
        }
        let child =
            child.ok_or_else(|| anyhow::anyhow!("no shell found (tried {candidates_vec:?})"))?;
        if matches!(profile, Profile::GitBash) {
            // The whole point of the explicit resolver: prove which bash won.
            crate::log_line(&format!("git bash: using {shell_used}"));
        }
        let pid = child.process_id();
        drop(slave);

        let mut reader = master.try_clone_reader()?;
        let writer = master.take_writer()?;

        let (tx, rx) = bounded::<SessionMsg>(512);
        let proxy = EventProxy { tx: tx.clone() };
        let term = Term::new(
            Config {
                scrolling_history: scrollback_lines,
                ..Config::default()
            },
            &TermSize { cols, rows },
            proxy,
        );
        let parser = Processor::new();

        // Reader thread: PTY -> channel. Ends when the PTY closes (child exit
        // or session drop), emitting a final Exit event so the UI can show the
        // restart affordance.
        std::thread::Builder::new()
            .name("atlas-pty-reader".into())
            .spawn(move || {
                let mut buffer = [0u8; 8192];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx
                                .send_blocking(SessionMsg::Output(buffer[..n].to_vec()))
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                }
                let _ = tx.send_blocking(SessionMsg::Event(Event::Exit));
            })?;

        #[cfg(windows)]
        let _job = JobObject::new().map(|job| {
            if let Some(p) = pid {
                job.assign_process(p);
            }
            job
        });

        Ok((
            Session {
                term,
                parser,
                cols,
                rows,
                cell_width: 8.0,
                cell_height: 16.0,
                pty_cols: cols,
                pty_rows: rows,
                shell: shell_used.to_string(),
                pid,
                scrollback_limit: scrollback_lines,
                grid_bounds: None,
                scrollbar_geometry: None,
                max_active_row: 0,
                placed_images: Vec::new(),
                hud_notifications: Vec::new(),
                next_image_id: 1,
                osc_scanner: Osc1337Scanner::new(),
                writer: Some(writer),
                master,
                child,
                #[cfg(windows)]
                _job,
            },
            rx,
        ))
    }

    /// Feed PTY bytes into the terminal state machine, intercepting inline images.
    pub fn feed(&mut self, bytes: &[u8]) {
        let events = self.osc_scanner.process(bytes);

        for event in events {
            match event {
                OscScannerEvent::Bytes(clean_bytes) => {
                    let was_alt_screen = self.term.mode().contains(TermMode::ALT_SCREEN);

                    // Clear placed images on full screen/scrollback reset (ED 3: \x1b[3J or RIS: \x1bc)
                    if clean_bytes.windows(4).any(|w| w == b"\x1b[3J")
                        || clean_bytes.windows(2).any(|w| w == b"\x1bc")
                    {
                        self.placed_images.clear();
                    }

                    if !clean_bytes.is_empty() {
                        self.parser.advance(&mut self.term, &clean_bytes);
                    }

                    let is_alt_screen = self.term.mode().contains(TermMode::ALT_SCREEN);
                    if was_alt_screen && !is_alt_screen {
                        // Exited alternate screen: purge images placed in alternate screen
                        self.placed_images.retain(|img| !img.is_alt_screen);
                    }
                }
                OscScannerEvent::SideBySideCompensation => {
                    // Fastfetch side-by-side compensation sequence detected and absorbed.
                }
                OscScannerEvent::HudNotification(payload) => {
                    self.hud_notifications.push(payload);
                }
                OscScannerEvent::Image(decoded) => {
                    let is_alt_screen = self.term.mode().contains(TermMode::ALT_SCREEN);
                    let (img_cols, img_rows) = compute_image_grid_size(
                        decoded.pixel_width,
                        decoded.pixel_height,
                        &decoded.params,
                        self.cell_width,
                        self.cell_height,
                        self.cols,
                        self.rows,
                    );

                    let (cursor_col, cursor_line) = {
                        let cursor = self.term.renderable_content().cursor;
                        (cursor.point.column.0, cursor.point.line.0)
                    };

                    // Robust column positioning:
                    // If cursor_col is past half the screen or would cause the image to overflow
                    // the screen's right edge, snap to column 0. Otherwise keep cursor_col (e.g. 1 for padding).
                    let col = if cursor_col + img_cols > self.cols || cursor_col > self.cols / 2 {
                        0
                    } else {
                        cursor_col
                    };

                    let history = if is_alt_screen {
                        0
                    } else {
                        self.term.history_size() as i32
                    };
                    // For side-by-side inline graphics (e.g. Fastfetch on the left with specs on the right),
                    // apply 2 rows of vertical padding so the image sits in the vertical center ("f waset")
                    // directly beneath the title and separator, rather than being attached to the prompt line.
                    let is_side_by_side = col <= 2 && img_cols * 2 <= self.cols;
                    let v_pad = if is_side_by_side && !is_alt_screen { 2 } else { 0 };
                    let anchor_line = history + cursor_line + v_pad;

                    let id = self.next_image_id;
                    self.next_image_id += 1;

                    self.placed_images.push(PlacedImage {
                        id,
                        image: decoded.render_image,
                        anchor_line,
                        col,
                        cols: img_cols,
                        rows: img_rows,
                        is_alt_screen,
                    });
                }
            }
        }

        // Prune images whose anchor line has scrolled past the configured
        // scrollback limit.
        let cur_history = self.term.history_size() as i32;
        let limit = self.scrollback_limit as i32;
        self.placed_images
            .retain(|img| img.is_alt_screen || img.anchor_line >= cur_history - limit);
        // Memory optimization: cap retained scrollback images to the 5 newest
        // to avoid uncompressed image texture memory accumulation.
        if self.placed_images.len() > 5 {
            let overflow = self.placed_images.len() - 5;
            self.placed_images.drain(0..overflow);
        }
    }

    /// Send bytes to the shell.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        if let Some(writer) = self.writer.as_mut() {
            let _ = writer.write_all(bytes);
            let _ = writer.flush();
        }
    }

    /// Resize PTY + terminal grid. No-op when unchanged or degenerate.
    ///
    /// The terminal grid always tracks the requested size, but the
    /// pseudo-console is retried until it accepts the size: ConPTY can
    /// transiently reject a resize (e.g. while the shell is still starting),
    /// and a resize dropped here desyncs the child's idea of the grid from
    /// ours â€” output then wraps at the stale width while the UI shows the
    /// new one. `prepaint` calls this every frame, so a failed resize heals
    /// on the next paint.
    pub fn resize(&mut self, cols: usize, rows: usize, cell_width: f32, cell_height: f32) {
        if cols == 0 || rows == 0 {
            return;
        }
        self.cell_width = cell_width;
        self.cell_height = cell_height;
        if self.cols != cols || self.rows != rows {
            let old_cols = self.cols;
            let old_rows = self.rows;
            let is_alt = self.term.mode().contains(TermMode::ALT_SCREEN);

            // Critical scrollback and viewport preservation on expand/zoom-out:
            // Alacritty's default grow_lines moves visible lines off the screen
            // into history (via scroll_up) if history < lines_added, and immediately
            // calls decrease_scroll_limit which discards lines from history permanently.
            // On Windows ConPTY, this wipes the visible prompt/top lines and causes
            // irreversible scrollback data loss. We snapshot and restore the exact
            // screen and history grids when the visible viewport expands.
            if !is_alt && rows > old_rows && old_rows > 0 && old_cols > 0 {
                let lines_added = rows - old_rows;
                let old_history = self.term.history_size();
                let saved_screen: Vec<alacritty_terminal::grid::Row<alacritty_terminal::term::cell::Cell>> =
                    (0..old_rows).map(|r| self.term.grid()[alacritty_terminal::index::Line(r as i32)].clone()).collect();
                let saved_history: Vec<alacritty_terminal::grid::Row<alacritty_terminal::term::cell::Cell>> =
                    (1..=old_history).map(|h| self.term.grid()[alacritty_terminal::index::Line(-(h as i32))].clone()).collect();
                let saved_cursor = self.term.grid().cursor.clone();
                let saved_display_offset = self.term.renderable_content().display_offset;
                let template = self.term.grid().cursor.template.clone();

                self.cols = cols;
                self.rows = rows;
                self.term.resize(TermSize { cols, rows });

                let dropped = lines_added.min(old_history);
                if dropped > 0 {
                    self.term.grid_mut().scroll_up(
                        &(alacritty_terminal::index::Line(0)..alacritty_terminal::index::Line(rows as i32)),
                        dropped,
                    );
                }

                // Restore all preserved scrollback history lines
                for h in 1..=old_history {
                    let target = &mut self.term.grid_mut()[alacritty_terminal::index::Line(-(h as i32))];
                    let src = &saved_history[h - 1];
                    let copy_cols = src.len().min(cols);
                    for c in 0..copy_cols {
                        target[alacritty_terminal::index::Column(c)] = src[alacritty_terminal::index::Column(c)].clone();
                    }
                    for c in copy_cols..cols {
                        target[alacritty_terminal::index::Column(c)] = template.clone();
                    }
                }

                // Restore visible rows at 0..old_rows
                for r in 0..old_rows {
                    let target = &mut self.term.grid_mut()[alacritty_terminal::index::Line(r as i32)];
                    let src = &saved_screen[r];
                    let copy_cols = src.len().min(cols);
                    for c in 0..copy_cols {
                        target[alacritty_terminal::index::Column(c)] = src[alacritty_terminal::index::Column(c)].clone();
                    }
                    for c in copy_cols..cols {
                        target[alacritty_terminal::index::Column(c)] = template.clone();
                    }
                }

                // Reset newly expanded bottom rows to clean blank template
                for r in old_rows..rows {
                    let target = &mut self.term.grid_mut()[alacritty_terminal::index::Line(r as i32)];
                    for c in 0..cols {
                        target[alacritty_terminal::index::Column(c)] = template.clone();
                    }
                }

                // Restore cursor and display offset
                self.term.grid_mut().cursor = saved_cursor;
                if saved_display_offset > 0 {
                    let cur_offset = self.term.renderable_content().display_offset;
                    self.term.scroll_display(alacritty_terminal::grid::Scroll::Delta(
                        saved_display_offset as i32 - cur_offset as i32,
                    ));
                }
            } else {
                self.cols = cols;
                self.rows = rows;
                self.term.resize(TermSize { cols, rows });
            }
        }
        let p_width = (cols as f32 * cell_width).round() as u16;
        let p_height = (rows as f32 * cell_height).round() as u16;
        if self.pty_cols != cols || self.pty_rows != rows {
            let size = PtySize {
                rows: rows as u16,
                cols: cols as u16,
                pixel_width: p_width,
                pixel_height: p_height,
            };
            if self.master.resize(size).is_ok() {
                self.pty_cols = cols;
                self.pty_rows = rows;
            }
            // On failure the stale pty size stays recorded so the next
            // call retries instead of assuming success.
        }
    }

    pub fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    #[allow(dead_code)]
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        if let Some(pid) = self.pid {
            terminate_process_tree(pid);
        }
        trim_working_set();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Killing the child closes the ConPTY; the reader thread then exits
        // and the channel closes, which stops the UI watcher task.
        let _ = self.child.kill();
        if let Some(pid) = self.pid {
            terminate_process_tree(pid);
        }
        trim_working_set();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::index::{Column, Line};

    #[test]
    fn test_wsl_launch_args_handles_home_tilde_and_absolute_paths_safely() {
        let home = wsl_launch_args(&WslStartDir::Home);
        assert!(home.windows(2).any(|w| w[0] == "-e" && w[1] == "/bin/sh"));
        assert_eq!(home.first().map(String::as_str), Some("--cd"));
        assert_eq!(wsl_launch_args(&WslStartDir::Directory("~".into())), home);

        let tilde = wsl_launch_args(&WslStartDir::Directory(
            "~/my dir; touch pwned".to_string(),
        ));
        // User input is appended as positional $1, never interpolated into sh -c script.
        assert_eq!(
            tilde.last().map(String::as_str),
            Some("my dir; touch pwned")
        );
        assert!(!tilde[5].contains("touch pwned"));

        assert_eq!(
            wsl_launch_args(&WslStartDir::Directory("/mnt/c/Projects".to_string())),
            vec!["--cd".to_string(), "/mnt/c/Projects".to_string()]
        );
    }

    #[test]
    fn test_resize_data_loss_prevention_logic() {
        let (tx, _rx) = bounded::<SessionMsg>(512);
        let proxy = EventProxy { tx };
        let mut term = Term::new(
            Config {
                scrolling_history: 1000,
                ..Config::default()
            },
            &TermSize { cols: 80, rows: 10 },
            proxy,
        );

        let mut parser: Processor = Processor::new();
        // Write 15 lines of output so 5 lines scroll into history
        for i in 0..15 {
            let line = format!("Line {:02}\r\n", i);
            parser.advance(&mut term, line.as_bytes());
        }

        let old_history = term.history_size();
        assert!(old_history > 0, "Expected lines in scrollback history");

        let old_rows = 10;
        let _old_cols = 80;
        let new_rows = 16;
        let new_cols = 80;
        let lines_added = new_rows - old_rows;

        // Snapshot
        let saved_screen: Vec<alacritty_terminal::grid::Row<alacritty_terminal::term::cell::Cell>> =
            (0..old_rows).map(|r| term.grid()[Line(r as i32)].clone()).collect();
        let saved_history: Vec<alacritty_terminal::grid::Row<alacritty_terminal::term::cell::Cell>> =
            (1..=old_history).map(|h| term.grid()[Line(-(h as i32))].clone()).collect();
        let saved_cursor = term.grid().cursor.clone();
        let template = term.grid().cursor.template.clone();

        term.resize(TermSize { cols: new_cols, rows: new_rows });

        // Apply our data loss prevention
        let dropped = lines_added.min(old_history);
        if dropped > 0 {
            term.grid_mut().scroll_up(&(Line(0)..Line(new_rows as i32)), dropped);
        }

        for h in 1..=old_history {
            let target = &mut term.grid_mut()[Line(-(h as i32))];
            let src = &saved_history[h - 1];
            let copy_cols = src.len().min(new_cols);
            for c in 0..copy_cols {
                target[Column(c)] = src[Column(c)].clone();
            }
        }

        for r in 0..old_rows {
            let target = &mut term.grid_mut()[Line(r as i32)];
            let src = &saved_screen[r];
            let copy_cols = src.len().min(new_cols);
            for c in 0..copy_cols {
                target[Column(c)] = src[Column(c)].clone();
            }
        }

        for r in old_rows..new_rows {
            let target = &mut term.grid_mut()[Line(r as i32)];
            for c in 0..new_cols {
                target[Column(c)] = template.clone();
            }
        }
        term.grid_mut().cursor = saved_cursor;

        // Verify that history size is completely preserved
        assert_eq!(term.history_size(), old_history, "History size must not shrink on resize");

        // Verify that visible lines are intact
        let cell_0 = term.grid()[Line(0)][Column(0)].c;
        let orig_0 = saved_screen[0][Column(0)].c;
        assert_eq!(cell_0, orig_0, "Top line content must be preserved");
    }

    #[test]
    fn test_wsl_launch_args_positional_safety() {
        let home = wsl_launch_args(&WslStartDir::Home);
        assert!(home.windows(2).any(|w| w[0] == "-e" && w[1] == "/bin/sh"));
        assert_eq!(wsl_launch_args(&WslStartDir::Directory("~".into())), home);

        let tilde = wsl_launch_args(&WslStartDir::Directory("~/dir; echo pwned".into()));
        assert_eq!(tilde.last().map(String::as_str), Some("dir; echo pwned"));
        assert!(!tilde[5].contains("echo pwned"));

        assert_eq!(
            wsl_launch_args(&WslStartDir::Directory("/mnt/c/Projects".into())),
            vec!["--cd".to_string(), "/mnt/c/Projects".to_string()]
        );
    }
}