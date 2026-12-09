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

fn launch_gui() -> std::io::Result<()> {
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
