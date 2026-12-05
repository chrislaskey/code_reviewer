//! Which devices want a notification when a session's agent finishes (each
//! device's bell, kept in `session_notifications.json` by session name), the
//! notifications waiting for each device to collect them. A phone's push
//! token is the template's, `accounts::push_tokens`.
//! See decision 29 in `docs/decisions.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::app::sessions::private_file::{read_json_or_default, write_private_json};

/// The most notifications kept for a device that isn't collecting them.
const MAX_WAITING_PER_DEVICE: usize = 20;

/// Session name → the ids of the devices whose bell is on for it.
type Bells = BTreeMap<String, BTreeSet<String>>;

/// One agent finishing, for one device to show.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SessionNotification {
    pub session_name: String,
    pub title: String,
    pub body: String,
}

/// The bells, and the notifications not yet collected.
pub struct SessionNotifications {
    path: PathBuf,
    bells: Mutex<Bells>,
    waiting: Mutex<HashMap<String, VecDeque<SessionNotification>>>,
    added: Notify,
}

impl SessionNotifications {
    /// The bells in their file in `data_directory`, or none when there is
    /// no file.
    pub fn open(data_directory: &Path) -> Result<Self, String> {
        let path = data_directory.join("session_notifications.json");
        Ok(Self {
            bells: Mutex::new(read_json_or_default(&path)?),
            path,
            waiting: Mutex::new(HashMap::new()),
            added: Notify::new(),
        })
    }

    /// No bells yet, kept from now on in their file in `data_directory`.
    pub fn empty(data_directory: &Path) -> Self {
        Self {
            path: data_directory.join("session_notifications.json"),
            bells: Mutex::new(Bells::default()),
            waiting: Mutex::new(HashMap::new()),
            added: Notify::new(),
        }
    }

    /// Whether `device_id`'s bell is on for `session_name`.
    pub fn is_enabled(&self, session_name: &str, device_id: &str) -> bool {
        lock(&self.bells)
            .get(session_name)
            .is_some_and(|devices| devices.contains(device_id))
    }

    /// Turns `device_id`'s bell for `session_name` on or off.
    pub fn set_enabled(
        &self,
        session_name: &str,
        device_id: &str,
        enabled: bool,
    ) -> Result<(), String> {
        self.change_bells(|bells| {
            if enabled {
                bells
                    .entry(session_name.to_string())
                    .or_default()
                    .insert(device_id.to_string());
            } else if let Some(devices) = bells.get_mut(session_name) {
                devices.remove(device_id);
                if devices.is_empty() {
                    bells.remove(session_name);
                }
            }
        })
    }

    /// The ids of the devices whose bell is on for `session_name`.
    pub fn list_device_ids_for(&self, session_name: &str) -> Vec<String> {
        lock(&self.bells)
            .get(session_name)
            .map(|devices| devices.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// The sessions with at least one bell on.
    pub fn list_watched_session_names(&self) -> Vec<String> {
        lock(&self.bells).keys().cloned().collect()
    }

    /// Turns off every bell of these sessions, for sessions that are gone.
    pub fn remove_sessions(&self, session_names: &[String]) -> Result<(), String> {
        self.change_bells(|bells| {
            for name in session_names {
                bells.remove(name);
            }
        })
    }

    /// Turns off every bell of a device and drops what it hadn't collected.
    pub fn remove_device(&self, device_id: &str) -> Result<(), String> {
        lock(&self.waiting).remove(device_id);
        self.change_bells(|bells| {
            for devices in bells.values_mut() {
                devices.remove(device_id);
            }
            bells.retain(|_, devices| !devices.is_empty());
        })
    }

    /// Queues `notification` for each device whose bell is on for its session.
    pub fn add(&self, notification: SessionNotification) {
        let device_ids = lock(&self.bells)
            .get(&notification.session_name)
            .cloned()
            .unwrap_or_default();
        let mut waiting = lock(&self.waiting);
        for device_id in device_ids {
            let queue = waiting.entry(device_id).or_default();
            if queue.len() == MAX_WAITING_PER_DEVICE {
                queue.pop_front();
            }
            queue.push_back(notification.clone());
        }
        drop(waiting);
        self.added.notify_waiters();
    }

    /// The notifications waiting for `device_id`, else the ones added within
    /// `timeout`, else none.
    pub async fn wait_for(&self, device_id: &str, timeout: Duration) -> Vec<SessionNotification> {
        let added = self.added.notified();
        tokio::pin!(added);
        added.as_mut().enable();
        let taken = self.take_waiting(device_id);
        if !taken.is_empty() {
            return taken;
        }
        let _ = tokio::time::timeout(timeout, added).await;
        self.take_waiting(device_id)
    }

    fn take_waiting(&self, device_id: &str) -> Vec<SessionNotification> {
        lock(&self.waiting)
            .remove(device_id)
            .map(Vec::from)
            .unwrap_or_default()
    }

    /// Changes the bells and writes them, keeping the old ones if the write fails.
    fn change_bells(&self, change: impl FnOnce(&mut Bells)) -> Result<(), String> {
        let mut bells = lock(&self.bells);
        let mut changed = bells.clone();
        change(&mut changed);
        if changed != *bells {
            write_private_json(&self.path, &changed)?;
            *bells = changed;
        }
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding the lock leaves the value whole, so a poisoned one is still usable.
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_in(directory: &tempfile::TempDir) -> SessionNotifications {
        SessionNotifications::open(directory.path()).unwrap()
    }

    fn finished(session_name: &str) -> SessionNotification {
        SessionNotification {
            session_name: session_name.into(),
            title: session_name.into(),
            body: "Finished".into(),
        }
    }

    #[test]
    fn each_device_has_its_own_bell_and_the_bells_outlive_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let notifications = open_in(&directory);

        notifications.set_enabled("arc-a", "desktop", true).unwrap();
        notifications.set_enabled("arc-a", "phone", true).unwrap();
        notifications.set_enabled("arc-a", "phone", false).unwrap();

        let reopened = open_in(&directory);
        assert!(reopened.is_enabled("arc-a", "desktop"));
        assert!(!reopened.is_enabled("arc-a", "phone"));
        assert_eq!(reopened.list_watched_session_names(), ["arc-a"]);
    }

    #[test]
    fn removing_a_session_or_a_device_turns_its_bells_off() {
        let directory = tempfile::tempdir().unwrap();
        let notifications = open_in(&directory);
        notifications.set_enabled("arc-a", "desktop", true).unwrap();
        notifications.set_enabled("arc-b", "desktop", true).unwrap();
        notifications.set_enabled("arc-b", "phone", true).unwrap();

        notifications.remove_sessions(&["arc-a".into()]).unwrap();
        notifications.remove_device("desktop").unwrap();

        assert_eq!(notifications.list_watched_session_names(), ["arc-b"]);
        assert!(notifications.is_enabled("arc-b", "phone"));
        assert!(!notifications.is_enabled("arc-b", "desktop"));
    }

    #[tokio::test]
    async fn a_notification_goes_only_to_the_devices_whose_bell_is_on() {
        let directory = tempfile::tempdir().unwrap();
        let notifications = open_in(&directory);
        notifications.set_enabled("arc-a", "desktop", true).unwrap();

        notifications.add(finished("arc-a"));
        notifications.add(finished("arc-b"));

        assert_eq!(
            notifications.wait_for("desktop", Duration::ZERO).await,
            [finished("arc-a")]
        );
        assert!(
            notifications
                .wait_for("phone", Duration::ZERO)
                .await
                .is_empty()
        );
        assert!(
            notifications
                .wait_for("desktop", Duration::ZERO)
                .await
                .is_empty()
        );
    }

    #[tokio::test]
    async fn a_waiting_device_gets_a_notification_as_soon_as_it_is_added() {
        let directory = tempfile::tempdir().unwrap();
        let notifications = std::sync::Arc::new(open_in(&directory));
        notifications.set_enabled("arc-a", "desktop", true).unwrap();

        let waiter = {
            let notifications = std::sync::Arc::clone(&notifications);
            tokio::spawn(async move {
                notifications
                    .wait_for("desktop", Duration::from_secs(10))
                    .await
            })
        };
        tokio::task::yield_now().await;
        notifications.add(finished("arc-a"));

        assert_eq!(waiter.await.unwrap(), [finished("arc-a")]);
    }

    #[test]
    fn only_the_newest_notifications_are_kept_for_a_device_not_collecting_them() {
        let directory = tempfile::tempdir().unwrap();
        let notifications = open_in(&directory);
        notifications.set_enabled("arc-a", "phone", true).unwrap();

        for _ in 0..MAX_WAITING_PER_DEVICE + 5 {
            notifications.add(finished("arc-a"));
        }

        assert_eq!(
            notifications.take_waiting("phone").len(),
            MAX_WAITING_PER_DEVICE
        );
    }
}
