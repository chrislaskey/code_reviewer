//! What the desktop shows for a phone to sign in to its server: the
//! tailnet address, a link in the app's own scheme that opens Arc on the
//! phone with it, and that link as a QR code; else why there is none. See
//! `docs/plans/phone-sign-in-qr-code.md`. A build with no server of its
//! own answers `no_server`.

use serde::Serialize;
use tauri::AppHandle;

use crate::command_error::CommandError;

/// The address with its link and QR code, or why there is none.
#[derive(Debug, Serialize)]
#[serde(untagged)]
#[cfg_attr(not(all(feature = "server", desktop)), allow(dead_code))]
pub enum PhoneSignIn {
    Available {
        url: String,
        link: String,
        qr_code_svg: String,
    },
    Unavailable {
        reason: PhoneSignInUnavailable,
    },
}

/// Why a phone can't sign in to this app's server.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(all(feature = "server", desktop)), allow(dead_code))]
pub enum PhoneSignInUnavailable {
    NoServer,
    Starting,
    TailscaleNotInstalled,
    TailscaleNotUp,
    TailscaleServeFailed,
}

/// Where a phone signs in to this app's server.
#[tauri::command]
pub fn web_server_phone_sign_in_get(app: AppHandle) -> Result<PhoneSignIn, CommandError> {
    get(&app)
}

#[cfg(all(feature = "server", desktop))]
fn get(app: &AppHandle) -> Result<PhoneSignIn, CommandError> {
    use crate::web_server::{self, TailnetAddress, tailscale::TailscaleUnavailable};

    let reason = match web_server::tailnet_address(app) {
        None => PhoneSignInUnavailable::NoServer,
        Some(TailnetAddress::Starting) => PhoneSignInUnavailable::Starting,
        Some(TailnetAddress::Unavailable(TailscaleUnavailable::NotInstalled)) => {
            PhoneSignInUnavailable::TailscaleNotInstalled
        }
        Some(TailnetAddress::Unavailable(TailscaleUnavailable::NotUp)) => {
            PhoneSignInUnavailable::TailscaleNotUp
        }
        Some(TailnetAddress::Unavailable(TailscaleUnavailable::ServeFailed)) => {
            PhoneSignInUnavailable::TailscaleServeFailed
        }
        Some(TailnetAddress::Url(url)) => {
            let link = server_link(&app.config().identifier, &url);
            let qr_code_svg = qr_code_svg(&link)?;
            return Ok(PhoneSignIn::Available {
                url,
                link,
                qr_code_svg,
            });
        }
    };
    Ok(PhoneSignIn::Unavailable { reason })
}

#[cfg(not(all(feature = "server", desktop)))]
fn get(_app: &AppHandle) -> Result<PhoneSignIn, CommandError> {
    Ok(PhoneSignIn::Unavailable {
        reason: PhoneSignInUnavailable::NoServer,
    })
}

/// The link that opens the app with `url` filled in as a custom server:
/// `<identifier>://servers/new?url=<url>`. The scheme is the bundle
/// identifier, so no other app has it.
#[cfg(all(feature = "server", desktop))]
fn server_link(identifier: &str, url: &str) -> String {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

    const QUERY_VALUE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    let url = utf8_percent_encode(url, QUERY_VALUE);
    format!("{identifier}://servers/new?url={url}")
}

/// The QR code of `text` as an SVG document, dark on light, with the
/// quiet zone around it.
#[cfg(all(feature = "server", desktop))]
fn qr_code_svg(text: &str) -> Result<String, String> {
    use qrcode::QrCode;
    use qrcode::render::svg;

    /// The smallest side of the SVG, in pixels.
    const MIN_SIZE: u32 = 240;

    let code = QrCode::new(text.as_bytes())
        .map_err(|error| format!("could not make a QR code: {error}"))?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(MIN_SIZE, MIN_SIZE)
        .quiet_zone(true)
        .build())
}

#[cfg(all(test, feature = "server", desktop))]
mod tests {
    use super::*;

    #[test]
    fn web_server_phone_sign_in_link() {
        assert_eq!(
            server_link("com.chrislaskey.arc", "https://mac.tail1234.ts.net:4821"),
            "com.chrislaskey.arc://servers/new?url=https%3A%2F%2Fmac.tail1234.ts.net%3A4821"
        );
    }

    #[test]
    fn web_server_phone_sign_in_qr_code_svg() {
        let link = server_link("com.chrislaskey.arc", "https://mac.tail1234.ts.net:4821");
        let svg = qr_code_svg(&link).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
        assert!(qr_code_svg(&"a".repeat(8000)).is_err());
    }

    #[test]
    fn web_server_phone_sign_in_reasons_as_snake_case() {
        let answer = PhoneSignIn::Unavailable {
            reason: PhoneSignInUnavailable::TailscaleNotUp,
        };
        assert_eq!(
            serde_json::to_value(answer).unwrap(),
            serde_json::json!({ "reason": "tailscale_not_up" })
        );
    }
}
