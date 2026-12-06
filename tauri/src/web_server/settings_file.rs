//! The desktop's `server.toml`, written on first start with the port
//! and every other key commented out, from `axum/app_web.example.toml`.
//! The keys the app sets itself are left out, since the file could not
//! change them. Readable by its owner alone, since a person may add a
//! secret to it.

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const EXAMPLE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../axum/app_web.example.toml"
));
/// Arc's own server settings, the same as `.env.example`'s for `bin/dev`:
/// accounts made by hand, password alone, nothing sold, no support or
/// forum, one community each.
const SERVER_SETTINGS: &str = "\
[server_settings]
accounts_sign_up = false
accounts_sign_in_code = false
accounts_purchasing = false
support = false
forum = false
communities = \"single\"
";
/// The keys the app sets over the file, see `web_server::set_app_values`.
const KEYS_THE_APP_SETS: [&str; 3] = ["database_url", "svelte_dist", "svelte_ops_dist"];

const HEADER: &str = "\
# The server Arc runs while it is open. Each key is the web server's
# setting of that name, as in `axum/app_web.example.toml`; environment
# variables are not read. The app keeps the database in `server/` beside
# this file. Quit and open Arc again after a change. An unknown key stops
# the server at start.
";

/// Writes the file at `path` with `port` when there is none.
pub fn write_if_missing(path: &Path, port: u16) -> Result<(), String> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    file.write_all(text(port).as_bytes())
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The header, then the example's keys after its own header, with `port`
/// set and the keys the app sets left out, then Arc's `[server_settings]`
/// in place of the example's commented one.
fn text(port: u16) -> String {
    let keys = EXAMPLE
        .split_once("\n\n")
        .map_or(EXAMPLE, |(_header, keys)| keys);
    let lines: Vec<String> = keys
        .lines()
        .take_while(|line| !line.starts_with("# server_settings,"))
        .filter(|line| {
            !KEYS_THE_APP_SETS
                .iter()
                .any(|key| line.starts_with(&format!("# {key} =")))
        })
        .map(|line| {
            if line.starts_with("# port =") {
                format!("port = {port}")
            } else {
                line.to_string()
            }
        })
        .collect();
    format!(
        "{HEADER}\n{}\n\n{SERVER_SETTINGS}",
        lines.join("\n").trim_end()
    )
}

#[cfg(test)]
mod tests {
    use app_core::app::server_settings::{Communities, ServerSettings};
    use app_web::settings::Settings;

    use super::*;

    #[test]
    fn settings_file_sets_the_port_alone() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("dev").join("server.toml");
        write_if_missing(&path, 4821).unwrap();

        let settings = Settings::from_file(&path).unwrap();
        assert_eq!(settings.get("PORT").as_deref(), Some("4821"));
        assert_eq!(settings.get("HOST"), None);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# server_name ="), "{text}");
        assert!(!text.contains("database_url"), "{text}");
    }

    #[test]
    fn settings_file_is_arcs_single_community_password_server() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.toml");
        write_if_missing(&path, 4821).unwrap();

        let settings = Settings::from_file(&path).unwrap();
        let json = settings.get("SERVER_SETTINGS").unwrap();
        let parsed = ServerSettings::parse_strict(&json).unwrap();
        assert!(!parsed.accounts_sign_in_code);
        assert_eq!(parsed.communities, Communities::Single);
    }

    #[test]
    fn settings_file_is_kept_when_it_exists() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.toml");
        std::fs::write(&path, "port = 4900\n").unwrap();
        write_if_missing(&path, 4821).unwrap();

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "port = 4900\n");
    }

    #[cfg(unix)]
    #[test]
    fn settings_file_is_readable_by_its_owner_alone() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.toml");
        write_if_missing(&path, 4821).unwrap();

        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
