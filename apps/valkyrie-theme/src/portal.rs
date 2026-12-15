//! Pure-Rust XDG Desktop Portal `FileChooser` client over `zbus 5`.
//! Opens KDE's dark Nordic file dialog (`xdg-desktop-portal-kde`) on ValkyrieOS with zero GTK.

use std::{collections::HashMap, path::PathBuf};

use zbus::{
    zvariant::{OwnedObjectPath, OwnedValue, Value},
    Connection, Proxy,
};

fn decode_file_uri(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://localhost").or_else(|| uri.strip_prefix("file://"))?;
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let decoded = String::from_utf8(out).ok()?;
    decoded.starts_with('/').then(|| PathBuf::from(decoded))
}

async fn open_chooser(title: &str, directory: bool, multiple: bool) -> Vec<PathBuf> {
    let Ok(conn) = Connection::session().await else {
        return Vec::new();
    };
    let token = format!(
        "valkyrie_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos())
    );
    let unique = conn.unique_name().map(|n| n.as_str().trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let expected_path = format!("/org/freedesktop/portal/desktop/request/{unique}/{token}");

    let Ok(req_proxy) = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        expected_path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .await
    else {
        return Vec::new();
    };
    let Ok(mut stream) = req_proxy.receive_signal("Response").await else {
        return Vec::new();
    };

    let Ok(portal) = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )
    .await
    else {
        return Vec::new();
    };

    let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
    opts.insert("handle_token", Value::from(token.as_str()));
    opts.insert("directory", Value::from(directory));
    opts.insert("multiple", Value::from(multiple));

    let call: zbus::Result<OwnedObjectPath> = portal.call("OpenFile", &("", title, opts)).await;
    if call.is_err() {
        return Vec::new();
    }

    use futures_lite::StreamExt;
    let Some(msg) = stream.next().await else {
        return Vec::new();
    };
    let Ok((code, results)): Result<(u32, HashMap<String, OwnedValue>), _> = msg.body().deserialize() else {
        return Vec::new();
    };
    if code != 0 {
        return Vec::new();
    }
    let Some(uris_val) = results.get("uris") else {
        return Vec::new();
    };
    let uris: Vec<String> = Vec::<String>::try_from(uris_val.clone()).unwrap_or_default();
    uris.iter().filter_map(|u| decode_file_uri(u)).collect()
}

/// Ask the desktop portal for one local folder.
pub async fn pick_folder(title: String) -> Option<PathBuf> {
    open_chooser(&title, true, false).await.into_iter().next()
}

/// Ask the desktop portal for one or more local files.
pub async fn pick_files(title: String) -> Vec<PathBuf> {
    open_chooser(&title, false, true).await
}

/// Ask the desktop portal for a save-as file path.
pub async fn save_file(title: String, suggested_name: String) -> Option<PathBuf> {
    let conn = Connection::session().await.ok()?;
    let token = format!(
        "valkyrie_save_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos())
    );
    let unique = conn.unique_name().map(|n| n.as_str().trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let expected_path = format!("/org/freedesktop/portal/desktop/request/{unique}/{token}");

    let req_proxy = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        expected_path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .await
    .ok()?;
    let mut stream = req_proxy.receive_signal("Response").await.ok()?;

    let portal = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )
    .await
    .ok()?;

    let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
    opts.insert("handle_token", Value::from(token.as_str()));
    if !suggested_name.is_empty() {
        opts.insert("current_name", Value::from(suggested_name.as_str()));
    }

    let _: OwnedObjectPath = portal.call("SaveFile", &("", title.as_str(), opts)).await.ok()?;

    use futures_lite::StreamExt;
    let msg = stream.next().await?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize().ok()?;
    if code != 0 {
        return None;
    }
    let uris_val = results.get("uris")?;
    let uris: Vec<String> = Vec::<String>::try_from(uris_val.clone()).ok()?;
    uris.iter().find_map(|u| decode_file_uri(u))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_percent_encoded_file_uris() {
        assert_eq!(
            decode_file_uri("file:///home/user/My%20Music/Track%2001.flac"),
            Some(PathBuf::from("/home/user/My Music/Track 01.flac"))
        );
        assert_eq!(decode_file_uri("https://example.com"), None);
    }
}
