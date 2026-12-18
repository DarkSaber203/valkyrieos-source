//! Bounded HTTP transport. HTML parsing and rendering live in Ratatoskr's own engine.
use std::{
    io::{Cursor, Write},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

use iced::widget::image::Handle;
use tempfile::{Builder, NamedTempFile};

const PAGE_LIMIT: usize = 4 * 1024 * 1024;
const IMAGE_LIMIT: usize = 6 * 1024 * 1024;
const PIXEL_LIMIT: u64 = 12 * 1024 * 1024;
const MARKER: &str = "\nRATATOSKR_META:";

#[derive(Clone, Debug)]
pub struct Session {
    jar: Arc<NamedTempFile>,
    gate: Arc<Mutex<()>>,
}

impl Session {
    pub fn new() -> Result<Self, String> {
        let mut builder = Builder::new();
        builder.prefix("ratatoskr-cookies-");
        let jar = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|dir| std::path::Path::new(dir).is_dir())
            .map_or_else(|| builder.tempfile(), |dir| builder.tempfile_in(dir))
            .map_err(|e| format!("Could not create the temporary session cookie jar: {e}"))?;
        Ok(Self {
            jar: Arc::new(jar),
            gate: Arc::new(Mutex::new(())),
        })
    }
}

#[derive(Clone, Debug)]
pub enum Method {
    Get,
    Post(Vec<u8>),
}

#[derive(Clone, Debug)]
pub struct PageRequest {
    pub url: String,
    pub method: Method,
}

#[derive(Clone, Debug)]
pub struct PageData {
    pub final_url: String,
    pub html: String,
}

#[derive(Clone, Debug)]
pub struct ImageData {
    pub handle: Handle,
    pub width: u32,
    pub height: u32,
}

fn base_command(limit: usize, timeout: &str, follow: bool) -> Command {
    let mut command = Command::new("curl");
    command.args([
        "--fail",
        "--silent",
        "--show-error",
        "--compressed",
        "--max-time",
        timeout,
        "--max-redirs",
        "5",
        "--max-filesize",
        &limit.to_string(),
        "--proto",
        "=http,https",
        "--user-agent",
        "Ratatoskr/0.2 (ValkyrieOS; experimental)",
    ]);
    if follow {
        command.arg("--location");
    }
    command
}

pub fn page(request: &PageRequest, session: Option<&Session>) -> Result<PageData, String> {
    let _gate = session
        .map(|s| s.gate.lock().map_err(|_| "Cookie session is unavailable."))
        .transpose()?;
    let first = page_once(request, session)?;
    if request.url.starts_with("https://") && !first.page.final_url.starts_with("https://") {
        return Err("Page redirected from HTTPS to HTTP; request blocked.".into());
    }
    if matches!(request.method, Method::Post(_)) && (300..400).contains(&first.status) {
        if !matches!(first.status, 301 | 302 | 303) {
            return Err("The form redirected with a method-preserving response; this browser will not resend its body.".into());
        }
        let redirected = vefr_engine::normalize_url(&first.redirect)
            .ok_or("Form redirect has an unsupported address.")?;
        if origin(&redirected) != origin(&request.url) {
            return Err(
                "Form redirected to another site; use a full browser for this flow.".into(),
            );
        }
        if request.url.starts_with("https://") && !redirected.starts_with("https://") {
            return Err("Form redirected from HTTPS to HTTP; request blocked.".into());
        }
        let second = page_once(
            &PageRequest {
                url: redirected,
                method: Method::Get,
            },
            session,
        )?
        .page;
        if request.url.starts_with("https://") && !second.final_url.starts_with("https://") {
            return Err("Page redirected from HTTPS to HTTP; request blocked.".into());
        }
        return Ok(second);
    }
    Ok(first.page)
}

struct Part {
    page: PageData,
    status: u16,
    redirect: String,
}

fn page_once(request: &PageRequest, session: Option<&Session>) -> Result<Part, String> {
    let mut command = base_command(PAGE_LIMIT, "20", matches!(request.method, Method::Get));
    command.args([
        "--proto-redir",
        if request.url.starts_with("https://") {
            "=https"
        } else {
            "=http,https"
        },
    ]);
    if let Some(session) = session {
        let path = session.jar.path();
        command
            .arg("--cookie")
            .arg(path)
            .arg("--cookie-jar")
            .arg(path);
    }
    let write_out = format!("{MARKER}%{{url_effective}}\n%{{http_code}}\n%{{redirect_url}}");
    command.arg("--write-out").arg(write_out);
    if matches!(request.method, Method::Post(_)) {
        command.args([
            "--header",
            "Content-Type: application/x-www-form-urlencoded",
            "--data-binary",
            "@-",
        ]);
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command.arg("--").arg(&request.url);
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start curl: {e}"))?;
    if let Method::Post(body) = &request.method {
        child
            .stdin
            .take()
            .ok_or("Could not open request body pipe.")?
            .write_all(body)
            .map_err(|e| format!("Could not send form data: {e}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("Could not finish request: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Network request failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let bytes = &output.stdout;
    if bytes.len() > PAGE_LIMIT + 2048 {
        return Err("Page exceeds the 4 MiB limit.".into());
    }
    let marker = MARKER.as_bytes();
    let index = bytes
        .windows(marker.len())
        .rposition(|part| part == marker)
        .ok_or("Could not read the final page address.")?;
    let meta = String::from_utf8_lossy(&bytes[index + marker.len()..]);
    let mut lines = meta.lines();
    let final_url = lines.next().unwrap_or("").trim().to_string();
    let final_url = vefr_engine::normalize_url(&final_url)
        .ok_or("Page redirected to an unsupported address.")?;
    let status = lines.next().unwrap_or("0").parse().unwrap_or(0);
    let redirect = lines.next().unwrap_or("").trim().to_string();
    Ok(Part {
        page: PageData {
            final_url,
            html: String::from_utf8_lossy(&bytes[..index]).into_owned(),
        },
        status,
        redirect,
    })
}

pub fn image(url: &str, session: Option<&Session>) -> Result<ImageData, String> {
    let _gate = session
        .map(|s| s.gate.lock().map_err(|_| "Cookie session is unavailable."))
        .transpose()?;
    let mut command = base_command(IMAGE_LIMIT, "12", true);
    command.args([
        "--proto-redir",
        if url.starts_with("https://") {
            "=https"
        } else {
            "=http,https"
        },
    ]);
    if let Some(session) = session {
        command.arg("--cookie").arg(session.jar.path());
    }
    let output = command
        .arg("--")
        .arg(url)
        .output()
        .map_err(|e| format!("Could not start curl: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "Could not fetch image: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() > IMAGE_LIMIT {
        return Err("Image exceeds the 6 MiB limit.".into());
    }
    let (width, height) = image::ImageReader::new(Cursor::new(&output.stdout))
        .with_guessed_format()
        .map_err(|e| format!("Unknown image format: {e}"))?
        .into_dimensions()
        .map_err(|e| format!("Could not read image size: {e}"))?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > PIXEL_LIMIT {
        return Err("Image dimensions exceed the 12-megapixel limit.".into());
    }
    let decoded = image::load_from_memory(&output.stdout)
        .map_err(|e| format!("Could not decode image: {e}"))?
        .to_rgba8();
    Ok(ImageData {
        handle: Handle::from_rgba(width, height, decoded.into_raw()),
        width,
        height,
    })
}

fn origin(url: &str) -> Option<&str> {
    let scheme = url.find("://")? + 3;
    let end = url[scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |n| scheme + n);
    Some(&url[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
        time::Duration,
    };

    fn read_request(stream: &mut std::net::TcpStream, expected_body: &str) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0; 2048];
        loop {
            let count = stream.read(&mut buf).unwrap();
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..count]);
            let text = String::from_utf8_lossy(&bytes);
            if text.contains("\r\n\r\n")
                && (expected_body.is_empty() || text.contains(expected_body))
            {
                break;
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn post_uses_temporary_cookies_and_piped_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let request = read_request(&mut first, "");
            assert!(request.starts_with("GET /login "));
            first.write_all(b"HTTP/1.1 200 OK\r\nSet-Cookie: sid=test; Path=/; HttpOnly\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK").unwrap();
            let (mut second, _) = listener.accept().unwrap();
            let request = read_request(&mut second, "user=alice&pass=secret");
            assert!(request.starts_with("POST /login "));
            assert!(request.to_ascii_lowercase().contains("cookie: sid=test"));
            assert!(request.contains("user=alice&pass=secret"));
            second
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\nWelcome",
                )
                .unwrap();
        });
        let session = Session::new().unwrap();
        let url = format!("http://{address}/login");
        page(
            &PageRequest {
                url: url.clone(),
                method: Method::Get,
            },
            Some(&session),
        )
        .unwrap();
        let response = page(
            &PageRequest {
                url,
                method: Method::Post(b"user=alice&pass=secret".to_vec()),
            },
            Some(&session),
        )
        .unwrap();
        server.join().unwrap();
        assert_eq!(response.html, "Welcome");
    }

    #[test]
    fn fetches_and_decodes_bounded_png() {
        let mut bytes = Vec::new();
        image::DynamicImage::new_rgba8(2, 2)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_request(&mut stream, "");
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
            stream.write_all(&bytes).unwrap();
        });
        let decoded = super::image(&format!("http://{address}/logo.png"), None).unwrap();
        server.join().unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 2));
    }

    #[test]
    fn post_redirect_becomes_same_origin_get() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let request = read_request(&mut first, "choice=yes");
            assert!(request.starts_with("POST /submit "));
            first.write_all(b"HTTP/1.1 303 See Other\r\nLocation: /done\r\nSet-Cookie: done=1; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            let (mut second, _) = listener.accept().unwrap();
            let request = read_request(&mut second, "");
            assert!(request.starts_with("GET /done "));
            assert!(request.to_ascii_lowercase().contains("cookie: done=1"));
            second
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nDone")
                .unwrap();
        });
        let session = Session::new().unwrap();
        let response = page(
            &PageRequest {
                url: format!("http://{address}/submit"),
                method: Method::Post(b"choice=yes".to_vec()),
            },
            Some(&session),
        )
        .unwrap();
        server.join().unwrap();
        assert_eq!(response.final_url, format!("http://{address}/done"));
        assert_eq!(response.html, "Done");
    }
}
