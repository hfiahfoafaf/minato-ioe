use std::time::Duration;

use tokio::process::{Child, Command};

/// Isolates a spawned child into its own Unix process group so GENIO can terminate
/// the entire owned browser process tree without affecting unrelated browser instances.
pub fn configure_isolated_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = cmd;
    }
}

/// Terminates a GENIO-owned child process (and its Unix process group) with a bounded
/// graceful SIGTERM window before escalating to SIGKILL, preventing orphan processes.
pub async fn terminate_child_tree(child: &mut Child, grace: Duration) {
    #[cfg(unix)]
    {
        if let Some(pid) = child.id()
            && let Ok(pgid) = i32::try_from(pid)
            && pgid > 0
        {
            // Safety: `pgid` is the positive PID/PGID of the child spawned with `process_group(0)`.
            unsafe {
                let _ = libc::killpg(pgid, libc::SIGTERM);
            }

            if tokio::time::timeout(grace, child.wait()).await.is_ok() {
                return;
            }

            // Safety: escalate to SIGKILL on the same GENIO-owned process group after timeout.
            unsafe {
                let _ = libc::killpg(pgid, libc::SIGKILL);
            }
        }
        let _ = child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    }

    #[cfg(not(unix))]
    {
        let _ = grace;
        let _ = child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn terminates_isolated_unix_process_group_cleanly() {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg("sleep 30 & wait");
        configure_isolated_process_group(&mut cmd);

        let mut child = cmd.spawn().expect("spawn test process group");
        tokio::time::sleep(Duration::from_millis(60)).await;

        terminate_child_tree(&mut child, Duration::from_millis(300)).await;
        assert!(child.try_wait().unwrap().is_some());
    }
}
