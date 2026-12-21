//! Claude Desktop as a way to design: it drives this app through the design-canvas MCP server
//! (`canvas-mcp/src/server.js`, run with Node). Connecting adds that server to Claude Desktop's
//! `claude_desktop_config.json` (a backup of the old file is kept); the other servers there stay
//! as they are.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The server's name in Claude Desktop's settings.
pub const SERVER: &str = "design-canvas";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    /// Claude Desktop isn't installed (no settings folder).
    NotInstalled,
    /// The MCP server (canvas-mcp/src/server.js) wasn't found next to the app.
    NoServer,
    /// Node.js isn't installed.
    NoNode,
    /// Ready to connect.
    NotConnected,
    /// Claude Desktop's settings already have the server.
    Connected,
}

/// Claude Desktop's settings file (Windows: the Store app's folder when that is the one in use).
pub fn config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let roaming = std::env::var_os("APPDATA").map(PathBuf::from)?.join("Claude");
        if roaming.is_dir() {
            return Some(roaming.join("claude_desktop_config.json"));
        }
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
        let packaged = std::fs::read_dir(local.join("Packages")).ok()?.flatten().map(|e| e.path()).find(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("Claude_"))
        })?;
        Some(packaged.join("LocalCache").join("Roaming").join("Claude").join("claude_desktop_config.json"))
    }
    #[cfg(target_os = "macos")]
    {
        Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/Claude/claude_desktop_config.json"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Some(PathBuf::from(std::env::var_os("HOME")?).join(".config/Claude/claude_desktop_config.json"))
    }
}

/// The MCP server script: `DESIGN_CANVAS_MCP`, else `canvas-mcp/src/server.js` in a folder above the app.
pub fn server_js() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("DESIGN_CANVAS_MCP").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().map(|d| d.join("canvas-mcp").join("src").join("server.js")).find(|p| p.is_file())
}

/// Node.js: on the PATH, else where its installer puts it.
pub fn node() -> Option<PathBuf> {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    let on_path = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|p| p.is_file()));
    on_path.or_else(|| {
        [r"C:\Program Files\nodejs\node.exe", "/usr/local/bin/node", "/opt/homebrew/bin/node", "/usr/bin/node"]
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    })
}

fn read(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}))
}

pub fn status() -> Status {
    let Some(cfg) = config_path() else { return Status::NotInstalled };
    if !cfg.parent().is_some_and(Path::is_dir) {
        return Status::NotInstalled;
    }
    if read(&cfg)["mcpServers"][SERVER].is_object() {
        return Status::Connected;
    }
    if server_js().is_none() {
        return Status::NoServer;
    }
    if node().is_none() {
        return Status::NoNode;
    }
    Status::NotConnected
}

/// Add (or update) the server in Claude Desktop's settings. Keeps a `.bak` copy of the old file.
pub fn connect() -> Result<PathBuf, String> {
    let cfg = config_path().ok_or("Claude Desktop's settings folder wasn't found")?;
    let server = server_js().ok_or("the design-canvas server (canvas-mcp/src/server.js) wasn't found next to the app")?;
    let node = node().ok_or("Node.js isn't installed (nodejs.org)")?;
    let mut v = read(&cfg);
    if !v.is_object() {
        return Err(format!("{} isn't a settings object; fix or delete it first", cfg.display()));
    }
    if cfg.is_file() {
        std::fs::copy(&cfg, cfg.with_extension("json.bak")).map_err(|e| format!("couldn't back up the settings: {e}"))?;
    }
    if !v["mcpServers"].is_object() {
        v["mcpServers"] = json!({});
    }
    v["mcpServers"][SERVER] = json!({"command": node.to_string_lossy(), "args": [server.to_string_lossy()]});
    let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    std::fs::write(&cfg, text).map_err(|e| format!("couldn't write {}: {e}", cfg.display()))?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    #[test]
    fn status_never_panics() {
        let _ = super::status();
    }
}
