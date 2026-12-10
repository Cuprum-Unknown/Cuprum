//! Bounds the EasyTier peer command and its stdout independently of pipe shutdown.

use std::io::{self, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::EasyTierProcess;

const QUERY_TIMEOUT: Duration = Duration::from_secs(2);
const WAIT_INTERVAL: Duration = Duration::from_millis(20);
const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
const OPERATION: &str = "easytier-cli peer list";

impl EasyTierProcess {
    pub fn peers_json(&self) -> io::Result<String> {
        self.peers_json_with_timeout(QUERY_TIMEOUT)
    }

    pub(in crate::easytier) fn peers_json_with_timeout(
        &self,
        timeout: Duration,
    ) -> io::Result<String> {
        let timeout = timeout.min(QUERY_TIMEOUT);
        let deadline = Instant::now() + timeout;
        let rpc = format!("127.0.0.1:{}", self.rpc_port());
        let mut command = Command::new(&self.cli);
        command
            .args(["-p", &rpc, "-o", "json", "peer", "list"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(super::CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let result = read_output(&mut child, deadline);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}

fn read_output(child: &mut Child, deadline: Instant) -> io::Result<String> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other(format!("{OPERATION}: stdout pipe missing")))?;
    let (send, receive) = mpsc::sync_channel(1);
    thread::Builder::new().spawn(move || {
        let mut content = Vec::new();
        let result = stdout.take(MAX_OUTPUT + 1).read_to_end(&mut content);
        let _ = send.send(result.map(|_| content));
    })?;
    let status = wait_until(child, deadline)?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "{OPERATION}: exited with {status}"
        )));
    }
    let bytes = receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => timed_out(),
            mpsc::RecvTimeoutError::Disconnected => {
                io::Error::other(format!("{OPERATION}: stdout reader stopped"))
            }
        })??;
    if bytes.len() as u64 > MAX_OUTPUT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{OPERATION}: output exceeds {MAX_OUTPUT} bytes"),
        ));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn wait_until(child: &mut Child, deadline: Instant) -> io::Result<ExitStatus> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(timed_out());
        }
        thread::sleep(remaining.min(WAIT_INTERVAL));
    }
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, format!("{OPERATION}: timed out"))
}

#[cfg(all(test, unix))]
#[test]
fn peer_query_times_out_and_terminates_the_cli() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    use crate::easytier::{LaunchConfig, spawn};
    use crate::logs::Logs;
    use crate::test_support::temp_dir;

    let directory = temp_dir("easytier-cli-timeout");
    let executable = directory.join("fake-easytier");
    fs::write(
        &executable,
        r#"#!/bin/sh
if test "$1" = "-p"; then echo "$$" > "${0%/*}/cli-pid"; fi
exec sleep 30
"#,
    )
    .unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    let process = spawn(
        LaunchConfig {
            core: executable.clone(),
            cli: executable,
            arguments: Vec::new(),
        },
        Arc::new(Logs::start(&directory)),
    )
    .unwrap();
    let started = Instant::now();
    let error = process
        .peers_json_with_timeout(Duration::from_millis(350))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(process.is_alive());
    let pid = fs::read_to_string(directory.join("cli-pid")).unwrap();
    assert!(
        !Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
    drop(process);
    fs::remove_dir_all(directory).unwrap();
}
