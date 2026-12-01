//! Safe execution of external conversion tools.
//!
//! * Arguments are passed as a vector — never through a shell — so file names
//!   cannot inject commands.
//! * Input paths are always absolute, so a name such as `-rf.pdf` can't be
//!   mistaken for an option.
//! * Each tool runs in its own process group so cancellation also kills any
//!   helpers it spawned (LibreOffice forks `soffice.bin`).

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

fn kill_group(pid: Option<u32>) {
    if let Some(pid) = pid {
        // SAFETY: plain syscall; negative pid targets the process group we created.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
}

/// Run a tool to completion. Each stdout line is passed to `on_line`
/// (used for progress parsing). stderr is captured (bounded) for logs.
pub async fn run(
    spec: Spec<'_>,
    cancel: &CancellationToken,
    mut on_line: impl FnMut(&str),
) -> Result<Output, ConvertError> {
    let mut cmd = Command::new(spec.program);
    cmd.args(&spec.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .process_group(0);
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
    let pid = child.id();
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
            kill_group(pid);
            return Err(ConvertError::Cancelled);
        }
        _ = tokio::time::sleep(spec.timeout) => {
            kill_group(pid);
            return Err(ConvertError::TimedOut);
        }
    };
    // Reap any helpers left in the group (e.g. LibreOffice's oosplash).
    kill_group(pid);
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

    #[tokio::test]
    async fn filenames_are_not_interpreted_by_a_shell() {
        let dir = tempfile::tempdir().unwrap();
        let evil = dir.path().join("$(touch pwned); `id`.txt");
        std::fs::write(&evil, "x").unwrap();
        let out = run(Spec::new("cat").arg(&evil), &CancellationToken::new(), |_| {}).await.unwrap();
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
        let err = run(Spec::new("sleep").arg("30"), &token, |_| {}).await.err().unwrap();
        assert!(matches!(err, ConvertError::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn timeout_is_enforced() {
        let err = run(
            Spec::new("sleep").arg("30").timeout(Duration::from_millis(150)),
            &CancellationToken::new(),
            |_| {},
        )
        .await
        .err()
        .unwrap();
        assert!(matches!(err, ConvertError::TimedOut));
    }

    #[tokio::test]
    async fn stdout_lines_are_streamed() {
        let mut seen = vec![];
        run(Spec::new("printf").arg("a\nb\n"), &CancellationToken::new(), |l| seen.push(l.to_string()))
            .await
            .unwrap();
        assert_eq!(seen, ["a", "b"]);
    }
}
