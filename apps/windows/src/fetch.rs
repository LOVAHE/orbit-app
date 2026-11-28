use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

const MAX_HEAD: usize = 64 * 1024;

pub fn blob_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn request(port: u16, token: &str, id: &str) -> String {
    format!("GET /api/local/blob/{id} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: orbit_sid={token}\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n")
}

pub fn get_blob(port: u16, token: &str, id: &str, out: &mut dyn Write) -> io::Result<u64> {
    if !blob_id_ok(id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid file id",
        ));
    }
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(request(port, token, id).as_bytes())?;
    read_response(stream, out)
}

pub fn read_response<R: Read>(source: R, out: &mut dyn Write) -> io::Result<u64> {
    let mut reader = BufReader::new(source);
    let mut head = 0usize;
    let status = read_line(&mut reader, &mut head)?;
    let code = status
        .strip_prefix("HTTP/1.")
        .and_then(|rest| rest.get(2..5))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| invalid("not an HTTP response"))?;
    let mut length = None;
    let mut chunked = false;
    loop {
        let line = read_line(&mut reader, &mut head)?;
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(invalid("malformed header"));
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(
                value
                    .parse::<u64>()
                    .map_err(|_| invalid("malformed length"))?,
            );
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("chunked"));
        }
    }
    if code != 200 {
        let reason = match code {
            404 => "the file is no longer available",
            401 | 403 => "the file was refused",
            _ => "the file could not be fetched",
        };
        return Err(io::Error::other(reason));
    }
    if chunked {
        read_chunked(&mut reader, out, &mut head)
    } else if let Some(length) = length {
        let copied = io::copy(&mut (&mut reader).take(length), out)?;
        if copied != length {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the file ended early",
            ));
        }
        Ok(copied)
    } else {
        io::copy(&mut reader, out)
    }
}

fn read_chunked<R: BufRead>(
    reader: &mut R,
    out: &mut dyn Write,
    head: &mut usize,
) -> io::Result<u64> {
    let mut total = 0u64;
    loop {
        *head = 0;
        let line = read_line(reader, head)?;
        let size = line.split(';').next().unwrap_or("").trim();
        let size = u64::from_str_radix(size, 16).map_err(|_| invalid("malformed chunk"))?;
        if size == 0 {
            loop {
                *head = 0;
                if read_line(reader, head)?.is_empty() {
                    return Ok(total);
                }
            }
        }
        let copied = io::copy(&mut reader.by_ref().take(size), out)?;
        if copied != size {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the file ended early",
            ));
        }
        total += copied;
        *head = 0;
        if !read_line(reader, head)?.is_empty() {
            return Err(invalid("malformed chunk"));
        }
    }
}

fn read_line<R: BufRead>(reader: &mut R, head: &mut usize) -> io::Result<String> {
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take((MAX_HEAD - *head) as u64 + 1)
        .read_until(b'\n', &mut line)?;
    *head += read;
    if read == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the connection closed early",
        ));
    }
    if *head > MAX_HEAD || line.last() != Some(&b'\n') {
        return Err(invalid("header too long"));
    }
    line.pop();
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| invalid("header is not text"))
}

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn parse(raw: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        read_response(raw, &mut out).map(|n| {
            assert_eq!(n as usize, out.len());
            out
        })
    }

    #[test]
    fn ids_are_restricted() {
        assert!(blob_id_ok("aZ09-_"));
        for bad in ["", "a/b", "..", "a b", "a%2F", "é", &"a".repeat(129)] {
            assert!(!blob_id_ok(bad), "{bad}");
        }
    }

    #[test]
    fn request_carries_host_and_cookie() {
        let r = request(4100, "tok", "abc");
        assert!(r.starts_with("GET /api/local/blob/abc HTTP/1.1\r\n"));
        assert!(r.contains("\r\nHost: 127.0.0.1:4100\r\n"));
        assert!(r.contains("\r\nCookie: orbit_sid=tok\r\n"));
        assert!(r.ends_with("\r\n\r\n"));
    }

    #[test]
    fn reads_a_sized_body() {
        let body = parse(
            b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\ncontent-type: text/plain\r\n\r\nhelloEXTRA",
        )
        .unwrap();
        assert_eq!(body, b"hello");
    }

    #[test]
    fn reads_a_chunked_body() {
        let body = parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\na;x=y\r\n0123456789\r\n0\r\nTrailer: 1\r\n\r\n").unwrap();
        assert_eq!(body, b"abc0123456789");
    }

    #[test]
    fn reads_to_the_end_without_length() {
        assert_eq!(
            parse(b"HTTP/1.0 200 OK\r\n\r\nall of it").unwrap(),
            b"all of it"
        );
    }

    #[test]
    fn refuses_errors_and_truncation() {
        assert!(parse(b"HTTP/1.1 404 Not Found\r\ncontent-length: 4\r\n\r\ngone").is_err());
        assert!(parse(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nshort").is_err());
        assert!(parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab").is_err());
        assert!(parse(b"SSH-2.0-x\r\n\r\n").is_err());
        let mut huge = b"HTTP/1.1 200 OK\r\nX: ".to_vec();
        huge.extend(std::iter::repeat_n(b'a', MAX_HEAD + 10));
        assert!(parse(&huge).is_err());
    }

    #[test]
    fn fetches_from_a_local_server() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut buf = [0u8; 1024];
            while !seen.ends_with(b"\r\n\r\n") {
                let n = socket.read(&mut buf).unwrap();
                seen.extend_from_slice(&buf[..n]);
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\n\r\ndata")
                .unwrap();
            String::from_utf8(seen).unwrap()
        });
        let mut out = Vec::new();
        assert_eq!(get_blob(port, "secret", "id1", &mut out).unwrap(), 4);
        assert_eq!(out, b"data");
        let seen = server.join().unwrap();
        assert!(seen.contains("Cookie: orbit_sid=secret"));
        assert!(seen.contains(&format!("Host: 127.0.0.1:{port}")));
        assert!(get_blob(port, "secret", "../x", &mut Vec::new()).is_err());
    }
}
