//! The agent side: the editor's MCP endpoint (streamable HTTP on localhost) and `scriber mcp`,
//! the stdio bridge for agents that cannot speak HTTP.

mod constraint_tools;
mod http;
mod relay;
mod tools;

pub use http::url;
pub use tools::Server;

use crate::model::{Document, Workspace};
use rmcp::ServiceExt;
use std::sync::Arc;

pub const DEFAULT_PORT: u16 = 47821;

pub fn port() -> u16 {
    std::env::var("SCRIBER_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT)
}

/// Serve MCP over HTTP on 127.0.0.1 for the GUI's documents. Returns the bound port or an error to show in the status bar.
pub fn listen(ws: Workspace, repaint: Arc<dyn Fn() + Send + Sync>) -> anyhow::Result<u16> {
    let port = port();
    // Plain HTTP on localhost: every user on this machine can reach it.
    let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    listener.set_nonblocking(true)?;
    std::thread::Builder::new().name("mcp".into()).spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
            http::serve(listener, move || Server::new(ws.clone(), repaint.clone())).await;
        });
    })?;
    Ok(port)
}

/// `scriber mcp`: what stdio agents run. Bridges stdio to the editor (starting it when needed), or with `--headless` serves a GUI-less document on stdio.
pub fn relay(headless: bool) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    rt.block_on(async {
        if headless {
            let ws = Workspace::new(Document::new(300.0, 200.0));
            ws.set_recent(crate::gui::recent_files());
            let running = Server::new(ws, Arc::new(|| {})).serve(rmcp::transport::stdio()).await?;
            running.waiting().await?;
            return Ok(());
        }
        relay::bridge(port(), tokio::io::BufReader::new(tokio::io::stdin()), tokio::io::stdout(), launch_gui).await
    })
}

/// The lock file a running editor holds (`<config>/editor.lock`).
fn editor_lock() -> std::io::Result<std::fs::File> {
    let dir = crate::library::sources::config_dir();
    std::fs::create_dir_all(&dir)?;
    std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(dir.join("editor.lock"))
}

/// Called by the editor at start: holds the lock for as long as it runs (the OS lets go when it exits).
pub fn hold_editor_lock() {
    if let Ok(f) = editor_lock()
        && f.try_lock().is_ok()
    {
        std::mem::forget(f);
    }
}

/// Whether an editor is running (holds the lock), whether or not its MCP endpoint answers.
fn editor_running() -> bool {
    editor_lock().is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

fn launch_gui() -> std::io::Result<()> {
    // An editor that runs but does not answer (its port taken by another program) must not make every
    // agent request open one more window.
    if editor_running() {
        return Err(std::io::Error::other(format!(
            "Scriber is open but does not answer on port {}: another program may hold the port \
             (Scriber's status bar says why). Close Scriber and open it again, or set SCRIBER_PORT.",
            port()
        )));
    }
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        // Own process group, so the GUI survives when the agent stops this relay.
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        // Agents (WSL, the Claude app) run this relay inside a job object that kills its processes
        // when the agent's session ends; break away so the GUI outlives the agent that started it.
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        cmd.creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB);
        if cmd.spawn().is_ok() {
            return Ok(());
        }
        // A job that does not allow breaking away refuses the spawn: start it inside the job then.
        cmd.creation_flags(flags);
    }
    cmd.spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_second_editor_while_one_holds_the_lock() {
        assert!(!editor_running());
        hold_editor_lock();
        assert!(editor_running());
        // Refused before it would spawn anything.
        let err = launch_gui().unwrap_err().to_string();
        assert!(err.contains("does not answer on port"), "{err}");
    }
}
