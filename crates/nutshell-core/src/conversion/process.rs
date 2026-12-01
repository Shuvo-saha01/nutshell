//! Safe execution of external conversion tools.
//!
//! * Arguments are passed as a vector — never through a shell — so file names
//!   cannot inject commands.
//! * Input paths are always absolute, so a name such as `-rf.pdf` can't be
//!   mistaken for an option.
//! * Each tool runs in its own process group (a Job Object on Windows) so
//!   cancellation also kills any helpers it spawned (LibreOffice starts
//!   `soffice.bin`).
//! * On Windows, tools run without a console window.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use super::error::ConvertError;

pub struct Output {
    pub status: std::process::ExitStatus,
    pub stderr: String,
}

pub struct Spec<'a> {
    pub program: &'a str,
    pub args: Vec<OsString>,
    pub timeout: Duration,
    pub env: Vec<(&'a str, &'a str)>,
    pub cwd: Option<&'a Path>,
}

impl<'a> Spec<'a> {
    pub fn new(program: &'a str) -> Self {
        Spec { program, args: vec![], timeout: Duration::from_secs(600), env: vec![], cwd: None }
    }
    pub fn arg(mut self, a: impl Into<OsString>) -> Self {
        self.args.push(a.into());
        self
    }
    pub fn args<I, S>(mut self, it: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(it.into_iter().map(Into::into));
        self
    }
    pub fn timeout(mut self, t: Duration) -> Self {
        self.timeout = t;
        self
    }
    pub fn env(mut self, k: &'a str, v: &'a str) -> Self {
        self.env.push((k, v));
        self
    }
    pub fn cwd(mut self, p: &'a Path) -> Self {
        self.cwd = Some(p);
        self
    }
}

/// The tool and every process it starts, killed together.
#[cfg(unix)]
mod tree {
    use tokio::process::{Child, Command};

    pub fn configure(cmd: &mut Command) {
        cmd.process_group(0);
    }

    pub struct Tree(Option<u32>);

    impl Tree {
        pub fn adopt(child: &Child) -> std::io::Result<Tree> {
            Ok(Tree(child.id()))
        }

        pub fn kill(&self) {
            if let Some(pid) = self.0 {
                // SAFETY: plain syscall; negative pid targets the process group we created.
                unsafe {
                    libc::kill(-(pid as i32), libc::SIGKILL);
                }
            }
        }
    }
}

/// The tool and every process it starts, killed together.
///
/// Windows has no process groups that can be signalled, so the tool is
/// placed in a Job Object. It is started suspended and only resumed once it
/// is in the job, so not even its first child can escape. Closing the job
/// handle (on drop) kills anything still running in it.
#[cfg(windows)]
mod tree {
    use std::io;

    use tokio::process::{Child, Command};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
    };

    pub fn configure(cmd: &mut Command) {
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }

    /// Owned kernel handle, closed on drop.
    struct Handle(HANDLE);

    impl Handle {
        fn new(h: HANDLE) -> io::Result<Handle> {
            if h.is_null() || h == INVALID_HANDLE_VALUE {
                Err(io::Error::last_os_error())
            } else {
                Ok(Handle(h))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: we own the handle and close it exactly once.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Tree(Handle);

    // SAFETY: a job handle is a kernel object reference; the job APIs are
    // thread-safe and the handle is only closed in Drop.
    unsafe impl Send for Tree {}
    unsafe impl Sync for Tree {}

    impl Tree {
        /// Put the (suspended) child into a new kill-on-close job, then let it run.
        pub fn adopt(child: &Child) -> io::Result<Tree> {
            let process = child.raw_handle().ok_or_else(|| io::Error::other("process already exited"))?;
            let pid = child.id().ok_or_else(|| io::Error::other("process already exited"))?;
            // SAFETY: plain Win32 calls with valid arguments; the limit struct
            // outlives the call and its size is passed alongside.
            let job = unsafe {
                let job = Handle::new(CreateJobObjectW(std::ptr::null(), std::ptr::null()))?;
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const _,
                    std::mem::size_of_val(&limits) as u32,
                ) == 0
                    || AssignProcessToJobObject(job.0, process as HANDLE) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                job
            };
            resume_threads(pid)?;
            Ok(Tree(job))
        }

        pub fn kill(&self) {
            // SAFETY: valid job handle owned by self.
            unsafe { TerminateJobObject(self.0 .0, 1) };
        }
    }

    /// Resume the threads of a process created with CREATE_SUSPENDED (std
    /// doesn't expose the primary thread handle, so find it by snapshot).
    fn resume_threads(pid: u32) -> io::Result<()> {
        let mut resumed = 0;
        // SAFETY: the snapshot handle is owned by `snap`; THREADENTRY32 is
        // plain data initialised with its size as the API requires.
        unsafe {
            let snap = Handle::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0))?;
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            let mut more = Thread32First(snap.0, &mut entry) != 0;
            while more {
                if entry.th32OwnerProcessID == pid {
                    let thread = Handle::new(OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID))?;
                    if ResumeThread(thread.0) == u32::MAX {
                        return Err(io::Error::last_os_error());
                    }
                    resumed += 1;
                }
                more = Thread32Next(snap.0, &mut entry) != 0;
            }
        }
        if resumed == 0 {
            return Err(io::Error::other("couldn't find the process's main thread"));
        }
        Ok(())
    }
}

/// Run a tool to completion. Each stdout line is passed to `on_line`
/// (used for progress parsing). stderr is captured (bounded) for logs.
pub async fn run(
    spec: Spec<'_>,
    cancel: &CancellationToken,
    mut on_line: impl FnMut(&str),
) -> Result<Output, ConvertError> {
    // On Windows the tool may be installed outside PATH (see tools::locate).
    #[cfg(windows)]
    let mut cmd = Command::new(super::tools::locate(spec.program).map(OsString::from).unwrap_or_else(|| spec.program.into()));
    #[cfg(not(windows))]
    let mut cmd = Command::new(spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    tree::configure(&mut cmd);
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    if let Some(dir) = spec.cwd {
        cmd.current_dir(dir);
    }
    log::debug!("running {} with {} args", spec.program, spec.args.len());

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ConvertError::engine(format!("{} is not installed.", spec.program), e.to_string())
        } else {
            ConvertError::engine(format!("Couldn't start {}.", spec.program), e.to_string())
        }
    })?;
    let tree = tree::Tree::adopt(&child).map_err(|e| {
        // Started suspended on Windows; don't leave it behind.
        let _ = child.start_kill();
        ConvertError::engine(format!("Couldn't start {}.", spec.program), e.to_string())
    })?;
    let stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = (&mut stderr).take(64 * 1024).read_to_end(&mut buf).await;
        // drain the rest so the child never blocks on a full pipe
        let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut lines = BufReader::new(stdout).lines();
    let work = async {
        while let Ok(Some(line)) = lines.next_line().await {
            on_line(&line);
        }
        child.wait().await
    };

    let status = tokio::select! {
        res = work => res.map_err(|e| ConvertError::engine("The converter stopped unexpectedly.", e.to_string()))?,
        _ = cancel.cancelled() => {
            tree.kill();
            return Err(ConvertError::Cancelled);
        }
        _ = tokio::time::sleep(spec.timeout) => {
            tree.kill();
            return Err(ConvertError::TimedOut);
        }
    };
    // Reap any helpers left in the group (e.g. LibreOffice's oosplash).
    tree.kill();
    let stderr = stderr_task.await.unwrap_or_default();
    Ok(Output { status, stderr })
}

/// Trim tool stderr for logs: last few lines only, so logs never accumulate
/// large amounts of tool output (which can echo document text).
pub fn tail(s: &str) -> String {
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(6);
    lines[start..].join(" | ").chars().take(600).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tool that prints a file (sorted, on Windows: `sort` is the simplest
    /// program that does so and exists in Windows and Wine alike).
    #[cfg(unix)]
    fn print_file(p: &Path) -> Spec<'static> {
        Spec::new("cat").arg(p)
    }
    #[cfg(windows)]
    fn print_file(p: &Path) -> Spec<'static> {
        Spec::new("sort").arg(p)
    }

    /// A tool that runs for ~30 s.
    #[cfg(unix)]
    fn long_running() -> Spec<'static> {
        Spec::new("sleep").arg("30")
    }
    #[cfg(windows)]
    fn long_running() -> Spec<'static> {
        Spec::new("ping").args(["-n", "30", "127.0.0.1"])
    }

    #[tokio::test]
    async fn filenames_are_not_interpreted_by_a_shell() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let evil = dir.path().join("$(touch pwned); `id`.txt");
        #[cfg(windows)]
        let evil = dir.path().join("x & mkdir pwned & %PATH% ^ $(touch pwned); `id`.txt");
        std::fs::write(&evil, "x").unwrap();
        let out = run(print_file(&evil), &CancellationToken::new(), |_| {}).await.unwrap();
        assert!(out.status.success());
        assert!(!dir.path().join("pwned").exists());
        assert!(!Path::new("pwned").exists());
    }

    #[tokio::test]
    async fn cancellation_kills_the_process() {
        let token = CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            t2.cancel();
        });
        let start = std::time::Instant::now();
        let err = run(long_running(), &token, |_| {}).await.err().unwrap();
        assert!(matches!(err, ConvertError::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn timeout_is_enforced() {
        let err = run(long_running().timeout(Duration::from_millis(150)), &CancellationToken::new(), |_| {})
            .await
            .err()
            .unwrap();
        assert!(matches!(err, ConvertError::TimedOut));
    }

    #[tokio::test]
    async fn stdout_lines_are_streamed() {
        let mut seen = vec![];
        #[cfg(unix)]
        let spec = Spec::new("printf").arg("a\nb\n");
        #[cfg(windows)]
        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let spec = {
            let p = dir.path().join("lines.txt");
            std::fs::write(&p, "a\r\nb\r\n").unwrap();
            print_file(&p)
        };
        run(spec, &CancellationToken::new(), |l| seen.push(l.to_string())).await.unwrap();
        assert_eq!(seen, ["a", "b"]);
    }

    /// (pid, parent pid, exe name) of every running process.
    #[cfg(windows)]
    fn processes() -> Vec<(u32, u32, String)> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
        };
        let mut out = vec![];
        // SAFETY: snapshot handle closed below; entry initialised with its size.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snap, &mut e) != 0;
            while more {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                out.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
                more = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        out
    }

    /// The point of the Job Object: helpers the tool started die with it.
    #[cfg(windows)]
    #[tokio::test]
    async fn cancellation_kills_grandchildren() {
        let token = CancellationToken::new();
        let t2 = token.clone();
        let task = tokio::spawn(async move { run(Spec::new("cmd").args(["/c", "ping -n 30 127.0.0.1"]), &t2, |_| {}).await });
        let me = std::process::id();
        let mut pings = vec![];
        for _ in 0..200 {
            let all = processes();
            let children: Vec<u32> = all.iter().filter(|p| p.1 == me).map(|p| p.0).collect();
            pings = all
                .iter()
                .filter(|p| children.contains(&p.1) && p.2.eq_ignore_ascii_case("ping.exe"))
                .map(|p| p.0)
                .collect();
            if !pings.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!pings.is_empty(), "cmd never started ping");
        token.cancel();
        assert!(matches!(task.await.unwrap(), Err(ConvertError::Cancelled)));
        tokio::time::sleep(Duration::from_millis(500)).await;
        let alive: Vec<u32> = processes().into_iter().map(|p| p.0).filter(|pid| pings.contains(pid)).collect();
        assert!(alive.is_empty(), "grandchild survived cancellation: {alive:?}");
    }
}
