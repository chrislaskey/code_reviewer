//! A link in the app's own scheme that opens it with a server's address
//! filled in: `<identifier>://servers/new?url=<https address>`, the QR
//! code the desktop shows a phone, see `web_server_phone_sign_in` and
//! `docs/plans/phone-sign-in-qr-code.md`. On an iPhone the deep-link
//! plugin hands the link over, also when it launched the app. Its
//! address waits here until the pages take it, and they are told when
//! one arrives; they open the accounts page's Custom server with it. Any
//! other link is logged and ignored.

use std::sync::Mutex;

use tauri::{State, Url};

/// Emitted when a link brought a server's address to take.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub const OPENED_EVENT: &str = "server_link_opened";

/// The address of the last link opened, until the pages take it.
#[derive(Default)]
pub struct ServerLinks(Mutex<Option<String>>);

/// Listens for the links the app is opened with, the one that launched it
/// too.
#[cfg(target_os = "ios")]
pub fn start(app: &tauri::App) {
    use tauri::{Emitter, Manager};
    use tauri_plugin_deep_link::DeepLinkExt;

    fn opened(app: &tauri::AppHandle, links: Vec<Url>) {
        let identifier = &app.config().identifier;
        for link in links {
            let Some(url) = server_url_of(&link, identifier) else {
                log::info!("ignored a link the app was opened with: {link}");
                continue;
            };
            keep(&app.state::<ServerLinks>(), url);
            if let Err(error) = app.emit(OPENED_EVENT, ()) {
                log::warn!("could not tell the pages a server link was opened: {error}");
            }
        }
    }

    let handle = app.handle().clone();
    match app.deep_link().get_current() {
        Ok(Some(links)) => opened(&handle, links),
        Ok(None) => {}
        Err(error) => log::warn!("could not read the link the app was opened with: {error}"),
    }
    app.deep_link()
        .on_open_url(move |event| opened(&handle, event.urls()));
}

/// The server's address a link brought, once; none when there is none.
#[tauri::command]
pub fn server_links_take(links: State<'_, ServerLinks>) -> Option<String> {
    match links.0.lock() {
        Ok(mut guard) => guard.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn keep(links: &ServerLinks, url: String) {
    match links.0.lock() {
        Ok(mut guard) => *guard = Some(url),
        Err(poisoned) => *poisoned.into_inner() = Some(url),
    }
}

/// The `https` address in `<identifier>://servers/new?url=<address>`;
/// none for any other link.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn server_url_of(link: &Url, identifier: &str) -> Option<String> {
    if link.scheme() != identifier || link.host_str() != Some("servers") || link.path() != "/new" {
        return None;
    }
    let (_, address) = link.query_pairs().find(|(name, _)| name == "url")?;
    let url = Url::parse(&address).ok()?;
    if url.scheme() != "https" || url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTIFIER: &str = "com.chrislaskey.arc";

    fn server_url(link: &str) -> Option<String> {
        server_url_of(&Url::parse(link).unwrap(), IDENTIFIER)
    }

    #[test]
    fn server_links_the_address_of_a_new_server_link() {
        assert_eq!(
            server_url(
                "com.chrislaskey.arc://servers/new?url=https%3A%2F%2Fmac.tail1234.ts.net%3A4821"
            )
            .as_deref(),
            Some("https://mac.tail1234.ts.net:4821")
        );
    }

    #[test]
    fn server_links_ignore_any_other_link() {
        for link in [
            "com.other.app://servers/new?url=https%3A%2F%2Fmac.tail1234.ts.net%3A4821",
            "com.chrislaskey.arc://accounts/sign-in?code=abc",
            "com.chrislaskey.arc://servers/delete?url=https%3A%2F%2Fmac.tail1234.ts.net",
            "com.chrislaskey.arc://servers/new",
            "com.chrislaskey.arc://servers/new?url=http%3A%2F%2Fmac.tail1234.ts.net%3A4821",
            "com.chrislaskey.arc://servers/new?url=javascript%3Aalert(1)",
            "com.chrislaskey.arc://servers/new?url=not%20a%20url",
        ] {
            assert_eq!(server_url(link), None, "{link}");
        }
    }

    #[test]
    fn server_links_are_taken_once() {
        let links = ServerLinks::default();
        keep(&links, "https://mac.tail1234.ts.net:4821".to_string());
        let taken = links.0.lock().unwrap().take();
        assert_eq!(taken.as_deref(), Some("https://mac.tail1234.ts.net:4821"));
        assert_eq!(links.0.lock().unwrap().take(), None);
    }
}
