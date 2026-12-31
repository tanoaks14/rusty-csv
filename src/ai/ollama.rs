//! Opt-in localhost-only Ollama HTTP/1.1 adapter (zero external dependencies).
//!
//! Connects exclusively to loopback addresses by default (`127.0.0.1:11434`)
//! with a strict timeout, and falls back gracefully to [`LocalRuleProvider`]
//! when no local model server is listening.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use crate::ai::{LocalRuleProvider, Provider};
use crate::error::AppResult;

/// Local-model completion provider targeting an Ollama `/api/generate` endpoint.
#[derive(Debug, Clone)]
pub struct OllamaProvider {
    pub addr: SocketAddr,
    pub model: String,
    pub timeout: Duration,
}

impl OllamaProvider {
    /// Construct a default loopback provider (`127.0.0.1:11434`, 5s timeout).
    pub fn local_default(model: &str) -> Self {
        Self {
            addr: SocketAddr::from(([127, 0, 0, 1], 11_434)),
            model: model.to_owned(),
            timeout: Duration::from_secs(5),
        }
    }

    fn post_generate(&self, prompt: &str) -> Option<String> {
        let mut stream = TcpStream::connect_timeout(&self.addr, self.timeout).ok()?;
        let _ = stream.set_read_timeout(Some(self.timeout));
        let _ = stream.set_write_timeout(Some(self.timeout));
        let body = format!(
            "{{\"model\":\"{}\",\"prompt\":\"{}\",\"stream\":false}}",
            json_escape(&self.model),
            json_escape(prompt)
        );
        let req = format!(
            "POST /api/generate HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.addr,
            body.len()
        );
        stream.write_all(req.as_bytes()).ok()?;
        let mut resp = String::new();
        stream.take(1_048_576).read_to_string(&mut resp).ok()?;
        let (_, json_body) = resp.split_once("\r\n\r\n")?;
        extract_json_field(json_body, "response")
    }
}

/// Query loopback Ollama with sheet header context, falling back to `LocalRuleProvider`.
pub fn ask_with_headers(model: &str, question: &str, headers: &[String]) -> AppResult<String> {
    let ctx = format!("Headers: {}", headers.join(", "));
    let provider = OllamaProvider::local_default(model);
    provider.complete(question, &ctx)
}

impl Provider for OllamaProvider {
    fn complete(&self, prompt: &str, context: &str) -> AppResult<String> {
        let combined = if context.is_empty() {
            prompt.to_owned()
        } else {
            format!("{prompt}\nContext:\n{context}")
        };
        match self.post_generate(&combined) {
            Some(reply) => Ok(reply),
            None => LocalRuleProvider.complete(prompt, context),
        }
    }
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Extract a string value for `"key": "..."` from a flat JSON object.
fn extract_json_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = json.find(&needle)? + needle.len();
    let after_colon = json[start..].split_once(':')?.1.trim_start();
    let inner = after_colon.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                other => out.push(other),
            },
            '"' => return Some(out),
            c => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use super::{OllamaProvider, extract_json_field};
    use crate::ai::Provider;
    use crate::error::AppResult;

    #[test]
    fn round_trips_mock_loopback_ollama_and_falls_back() -> AppResult<()> {
        assert_eq!(
            extract_json_field("{\"response\":\"=SUM(A1:A5)\"}", "response"),
            Some("=SUM(A1:A5)".to_owned())
        );

        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            return Ok(());
        };
        let Ok(addr) = listener.local_addr() else {
            return Ok(());
        };
        let handle = thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf);
                let body = "{\"response\":\"=AVERAGE(B1:B10)\"}";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes());
            }
        });
        let provider = OllamaProvider {
            addr,
            model: "qwen".to_owned(),
            timeout: Duration::from_secs(2),
        };
        assert_eq!(provider.complete("avg B", "")?, "=AVERAGE(B1:B10)");
        let _ = handle.join();

        // Closed port falls back cleanly to LocalRuleProvider.
        let closed = OllamaProvider {
            addr,
            model: "qwen".to_owned(),
            timeout: Duration::from_millis(200),
        };
        assert!(
            closed
                .complete("explain", "=SUM(A1:A5)")?
                .contains("adds numeric")
        );
        Ok(())
    }
}
