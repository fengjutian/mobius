//! The network, for the extensions that ask for it.
//!
//! An extension does not go to the network itself: it asks the **editor**,
//! and the editor does the request. The editor is the one that knows what
//! the person allowed and what not, and the one that has to say no when the
//! extension asked for more than it said it needed.
//!
//! The rules are short:
//!
//! * **Only HTTP and HTTPS.** A file of the machine is not the network.
//! * **The answer is not endless.** A body of more than eight mebibytes is
//!   cut off: an extension that wants to download the world has a download
//!   of its own to write.
//! * **The whole request is bounded.** Thirty seconds, and then the editor
//!   stops waiting.

use std::time::Duration;

use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient as _, HttpRequestExt as _, RedirectPolicy, Request, Url};

/// How much of the answer is read.
pub const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;

/// How long the whole request may take.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// What the network said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The number the server said: 200 is fine, 404 is not.
    pub status: u16,
    /// The body of the answer.
    pub body: String,
}

/// Does an HTTP request for an extension.
///
/// `method` is the method of the request (`GET`, `POST`, …), `url` is where
/// it goes, and `body` is what is sent with it.
pub fn fetch(method: &str, url: &str, body: Option<&str>) -> Result<Answer, String> {
    let url = Url::parse(url.trim()).map_err(|error| format!("扩展给的地址不是 URL：{error}"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("扩展只能访问 HTTP 或 HTTPS 的地址".to_owned());
    }
    let method = http_client::Method::from_bytes(method.trim().to_uppercase().as_bytes())
        .map_err(|_| format!("扩展给的请求方法 {method} 不是 HTTP 方法"))?;
    let body = match body {
        Some(body) => AsyncBody::from(body.to_owned()),
        None => AsyncBody::default(),
    };
    let request = Request::builder()
        .method(method)
        .uri(url.as_str())
        .follow_redirects(RedirectPolicy::FollowLimit(5))
        .timeout(TIMEOUT)
        .body(body)
        .map_err(|error| format!("扩展的请求做不出来：{error}"))?;
    let client = reqwest_client::ReqwestClient::proxy_and_user_agent(None, "CodeWeaver")
        .map_err(|_| "扩展的网络客户端起不来".to_owned())?;

    futures::executor::block_on(async {
        let mut response = client
            .send(request)
            .await
            .map_err(|error| format!("扩展的网络请求失败：{error}"))?;
        let status = response.status().as_u16();
        let mut total = 0usize;
        let mut text = Vec::new();
        let mut buffer = [0; 16 * 1024];
        loop {
            let read = response
                .body_mut()
                .read(&mut buffer)
                .await
                .map_err(|error| format!("扩展读不到网络的回答：{error}"))?;
            if read == 0 {
                break;
            }
            total += read;
            if total > MAX_ANSWER_BYTES {
                return Err("扩展的回答超过 8 MiB".to_owned());
            }
            text.extend_from_slice(&buffer[..read]);
        }
        Ok(Answer {
            status,
            body: String::from_utf8_lossy(&text).into_owned(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Write};
    use std::net::TcpListener;

    /// A server that says one thing and stops.
    fn a_server_that_says(what: &str) -> String {
        let what = what.to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").expect("the port is free");
        let address = listener.local_addr().expect("the address");
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a caller");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("the timeout");
            let mut reader = BufReader::new(&mut stream);
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
            }
            let length = what.len();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{what}"
            )
            .expect("the answer is written");
            stream.flush().ok();
        });
        format!("http://{address}/thing")
    }

    #[test]
    fn an_address_that_is_not_http_is_refused() {
        let said = fetch("GET", "file:///etc/passwd", None).expect_err("not http");
        assert!(said.contains("HTTP"), "got {said}");
    }

    #[test]
    fn a_method_that_is_not_a_method_is_refused() {
        let said = fetch("BLA BLA", "http://127.0.0.1:1/thing", None).expect_err("not a method");
        assert!(said.contains("HTTP 方法"), "got {said}");
    }

    #[test]
    fn the_answer_of_the_network_is_read() {
        let url = a_server_that_says("hello from the network");
        let answer = fetch("GET", &url, None).expect("the request goes through");
        assert_eq!(answer.status, 200);
        assert_eq!(answer.body, "hello from the network");
    }
}
