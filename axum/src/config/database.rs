//! The web server's database: what `DATABASE_URL` names, `sqlite:<path>`
//! relative to this crate, or `postgres://...`; the file under `data/`
//! when unset. Opened as the server, the system of record the apps sync
//! with.

use std::path::PathBuf;

use secrecy::{ExposeSecret, SecretString};

use app_core::database::Database;
use app_core::deployment::{Deployment, Role};

use crate::settings::Settings;

/// The database the server opens.
#[derive(Clone, Debug)]
pub enum DatabaseUrl {
    /// A SQLite file, created with its directory when missing.
    SqliteFile(PathBuf),
    /// A PostgreSQL database, its URL with the password in it.
    Postgres(SecretString),
}

impl DatabaseUrl {
    /// `DATABASE_URL`, a relative `sqlite:` path taken from this crate.
    pub fn from_settings(settings: &Settings) -> Result<DatabaseUrl, String> {
        let url = settings
            .get("DATABASE_URL")
            .unwrap_or_else(|| "sqlite:data/app.db".to_string());
        if let Some(path) = url.strip_prefix("sqlite:") {
            return Ok(DatabaseUrl::SqliteFile(
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path),
            ));
        }
        if url.starts_with("postgres://") || url.starts_with("postgresql://") {
            return Ok(DatabaseUrl::Postgres(SecretString::from(url)));
        }
        Err(format!(
            "DATABASE_URL must be sqlite:<path> or postgres://..., got '{url}'"
        ))
    }
}

/// The server's deployment over the database `url` names.
pub async fn open(url: &DatabaseUrl) -> Result<Deployment, String> {
    let database = open_database(url).await?;
    Ok(Deployment::new(database, Role::Server))
}

async fn open_database(url: &DatabaseUrl) -> Result<Database, String> {
    match url {
        DatabaseUrl::SqliteFile(path) => {
            tracing::info!("database {}", path.display());
            Database::open_sqlite_file(path)
                .await
                .map_err(|error| error.to_string())
        }
        DatabaseUrl::Postgres(url) => {
            tracing::info!("database PostgreSQL");
            Database::open_postgres(url.expose_secret())
                .await
                .map_err(|error| error.to_string())
        }
    }
}
