use super::{FRAME, WORKER_FLAG};
use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Instant};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};

mod usage;
#[cfg(target_os = "macos")]
pub use usage::{ChildUsage, child_usage};

pub(super) fn usage(process: Option<&mut Process>) -> Value {
    match process {
        Some(process) => usage::snapshot(&mut process.child),
        None => json!({"status":"NotRunning"}),
    }
}

pub(super) struct Process {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    pub used: Instant,
    pub wake: Option<Instant>,
}

impl Process {
    pub async fn start(exe: &Path, id: &str, script: &str) -> Result<Self, String> {
        Self::launch(exe, id, script, None).await
    }
    pub async fn launch(
        exe: &Path,
        id: &str,
        script: &str,
        actions: Option<Vec<String>>,
    ) -> Result<Self, String> {
        let mut command = Command::new(exe);
        command
            .arg(WORKER_FLAG)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let mut input = child.stdin.take().ok_or("Missing worker stdin")?;
        let output = BufReader::new(child.stdout.take().ok_or("Missing worker stdout")?);
        let line = format!("{}\n", json!({"id":id, "script":script,"actions":actions}));
        input
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        Ok(Self {
            child,
            input,
            output,
            used: Instant::now(),
            wake: None,
        })
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn exchange(&mut self, value: &Value) -> Result<Value, String> {
        let line = format!("{value}\n");
        if line.len() > FRAME as usize {
            return Err("Worker frame exceeds limit".into());
        }
        self.input
            .write_all(line.as_bytes())
            .await
            .map_err(|_| "Worker closed")?;
        let mut reply = Vec::new();
        (&mut self.output)
            .take(u64::from(FRAME))
            .read_until(b'\n', &mut reply)
            .await
            .map_err(|_| "Worker read failed")?;
        if reply.last() != Some(&b'\n') {
            return Err("Worker exited or returned an invalid frame".into());
        }
        serde_json::from_slice(&reply).map_err(|_| "Invalid worker JSON".into())
    }
}
