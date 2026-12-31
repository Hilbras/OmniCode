//! The MCP server document `<home>/mcp.json`: one reader and one atomic writer
//! shared by every host (CLI, daemon) so the file never gains a second format.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::config::{ServerConfig, parse_servers};

/// `<home>/mcp.json`.
pub fn config_path(home: &Path) -> PathBuf {
    home.join("mcp.json")
}

/// Read the document; a missing file is an empty map. A malformed document is
/// an error naming the path (never silently reset).
pub fn load(home: &Path) -> Result<BTreeMap<String, ServerConfig>, String> {
    let path = config_path(home);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let value: Value =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    parse_servers(&value)
}

/// Serialize the document as `{"mcpServers": {...}}`.
pub fn document(servers: &BTreeMap<String, ServerConfig>) -> Value {
    let mut map = serde_json::Map::new();
    for (name, config) in servers {
        map.insert(name.clone(), config.to_json());
    }
    json!({ "mcpServers": map })
}

/// Write the document atomically (temp file + rename), owner-only permissions.
pub fn save(home: &Path, servers: &BTreeMap<String, ServerConfig>) -> Result<(), String> {
    let path = config_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let text = serde_json::to_vec_pretty(&document(servers)).map_err(|error| error.to_string())?;
    let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        std::io::Write::write_all(&mut file, &text)?;
        file.sync_all()
    };
    write().map_err(|error| format!("{}: {error}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_empty_and_saves_round_trip_privately() {
        let home = tempfile::tempdir().expect("tempdir");
        assert!(load(home.path()).expect("load").is_empty());
        let mut servers = BTreeMap::new();
        servers.insert(
            "fs".to_string(),
            ServerConfig::parse(&json!({ "command": "fs-server", "args": ["--root", "."] }))
                .expect("parse"),
        );
        save(home.path(), &servers).expect("save");
        assert_eq!(load(home.path()).expect("reload"), servers);
        let text = std::fs::read_to_string(config_path(home.path())).expect("text");
        assert!(text.starts_with("{\n  \"mcpServers\": {"), "{text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(config_path(home.path()))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn malformed_documents_name_the_path_instead_of_resetting() {
        let home = tempfile::tempdir().expect("tempdir");
        std::fs::write(config_path(home.path()), "{ not json").expect("write");
        let error = load(home.path()).expect_err("malformed");
        assert!(error.contains("mcp.json"), "{error}");
    }
}
