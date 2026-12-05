//! Where the server's pushes to phones go, chosen at start by its
//! settings, never committed:
//! `APPLE_PUSH_KEY` (the APNs key's `.p8`, its newlines as they are or
//! as `\n`), `APPLE_PUSH_KEY_ID`, `APPLE_PUSH_TEAM_ID` and
//! `APPLE_PUSH_TOPIC`, the app's bundle id. None set, the server pushes
//! nothing and logs each push skipped; some set and not the others is a
//! mistake, refused at start. See `app_core::services::push` and
//! `docs/design/notifications.md`.

use secrecy::SecretString;

use app_core::services::push::PushSender;
use app_core::services::push::apple::ApplePush;

use crate::settings::Settings;

const REQUIRED: [&str; 4] = [
    "APPLE_PUSH_KEY",
    "APPLE_PUSH_KEY_ID",
    "APPLE_PUSH_TEAM_ID",
    "APPLE_PUSH_TOPIC",
];

pub fn open(settings: &Settings) -> Result<Option<PushSender>, String> {
    let values: Vec<Option<String>> = REQUIRED
        .iter()
        .map(|name| setting(settings, name))
        .collect();
    if values.iter().all(Option::is_none) {
        tracing::info!("push: off, no APPLE_PUSH_KEY");
        return Ok(None);
    }
    let missing: Vec<&str> = REQUIRED
        .iter()
        .zip(&values)
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| *name)
        .collect();
    if !missing.is_empty() {
        return Err(format!("push: missing {}", missing.join(", ")));
    }
    let [key, key_id, team_id, topic] =
        [0, 1, 2, 3].map(|at| values[at].clone().unwrap_or_default());
    let key = SecretString::from(key.replace("\\n", "\n"));
    let apple = ApplePush::new(&key, key_id, team_id, topic).map_err(|error| error.to_string())?;
    tracing::info!("push: on, to iPhones through Apple");
    Ok(Some(PushSender::Apple(apple)))
}

fn setting(settings: &Settings, name: &str) -> Option<String> {
    settings.get(name).filter(|value| !value.trim().is_empty())
}
