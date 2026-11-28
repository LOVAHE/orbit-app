use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

include!(concat!(env!("OUT_DIR"), "/ui.rs"));

fn kind(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, e)| e) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn find(path: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

pub fn present() -> bool {
    !FILES.is_empty()
}

pub async fn serve(req: Request) -> Response {
    let path = req.uri().path();
    let path = if path.ends_with('/') { format!("{path}index.html") } else { path.to_string() };
    match find(&path) {
        Some(body) => ([(header::CONTENT_TYPE, kind(&path))], body).into_response(),
        None => match find(&format!("{path}/index.html")) {
            Some(_) => axum::response::Redirect::temporary(&format!("{path}/")).into_response(),
            None => (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, kind(".html"))], find("/app/404.html").unwrap_or(b"")).into_response(),
        },
    }
}
