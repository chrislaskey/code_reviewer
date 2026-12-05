//! The server's two buckets, chosen at start by its settings, on
//! the S3 API at `STORAGE_ENDPOINT` (AWS when unset) in `STORAGE_REGION`,
//! with `STORAGE_ACCESS_KEY_ID` and `STORAGE_SECRET_ACCESS_KEY`:
//!
//! - `STORAGE_BUCKET`, read by anyone at `STORAGE_PUBLIC_URL`, where
//!   pictures go. Unset, the upload routes answer 503.
//! - `STORAGE_PRIVATE_BUCKET`, read through signed URLs only, where
//!   files go. Unset, the files routes answer 503.
//!
//! `bin/storage` runs Garage for dev and sets them.

use app_core::services::storage::{S3Settings, Storage};
use secrecy::SecretString;

use crate::settings::Settings;

/// The bucket anyone reads, for pictures.
pub fn open_public(settings: &Settings) -> Result<Option<Storage>, String> {
    let Some(bucket) = variable(settings, "STORAGE_BUCKET") else {
        tracing::info!("storage: STORAGE_BUCKET is unset, so uploads are off");
        return Ok(None);
    };
    let public_url = required(settings, "STORAGE_BUCKET", "STORAGE_PUBLIC_URL")?;
    open(settings, "STORAGE_BUCKET", bucket, Some(public_url))
}

/// The bucket read through signed URLs only, for files.
pub fn open_private(settings: &Settings) -> Result<Option<Storage>, String> {
    let Some(bucket) = variable(settings, "STORAGE_PRIVATE_BUCKET") else {
        tracing::info!("storage: STORAGE_PRIVATE_BUCKET is unset, so files are off");
        return Ok(None);
    };
    open(settings, "STORAGE_PRIVATE_BUCKET", bucket, None)
}

fn open(
    settings: &Settings,
    named_by: &str,
    bucket: String,
    public_url: Option<String>,
) -> Result<Option<Storage>, String> {
    let s3_settings = S3Settings {
        endpoint: variable(settings, "STORAGE_ENDPOINT"),
        region: required(settings, named_by, "STORAGE_REGION")?,
        access_key_id: required(settings, named_by, "STORAGE_ACCESS_KEY_ID")?,
        secret_access_key: SecretString::from(required(
            settings,
            named_by,
            "STORAGE_SECRET_ACCESS_KEY",
        )?),
        public_url,
        bucket,
    };
    tracing::info!(
        "storage: bucket {} at {}",
        s3_settings.bucket,
        s3_settings.endpoint.as_deref().unwrap_or("AWS")
    );
    Storage::s3(s3_settings)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn variable(settings: &Settings, name: &str) -> Option<String> {
    settings.get(name).filter(|value| !value.is_empty())
}

fn required(settings: &Settings, named_by: &str, name: &str) -> Result<String, String> {
    variable(settings, name).ok_or_else(|| format!("{named_by} is set, so {name} is needed too"))
}
