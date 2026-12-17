//! The editor's control channel (docs/control-protocol.md): JSON lines on 127.0.0.1, one
//! `auth {token}` per connection, then one request per line and one reply per line.
//!
//! Only the app role holds the port and token. The CLI never sees them: it reaches the editor
//! through the app, which is also how the app tells an agent's edits from the human's.

use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// The editor's reply limit is 1 MiB per request; replies (screenshots are written to disk, not
/// inlined) stay well under this.
const MAX_REPLY: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct Link {
    port: u16,
    token: String,
}

impl Link {
    pub fn new(port: u16, token: String) -> Self {
        Self { port, token }
    }

    /// One control request on a fresh connection. A connection per call keeps a slow export
    /// from blocking a quick `status`, and the editor serves up to 16 at once.
    pub async fn call(&self, method: &str, params: Value, deadline: Duration) -> Result<Value, String> {
        match tokio::time::timeout(deadline, self.call_inner(method, params)).await {
            Ok(r) => r,
            Err(_) => Err(format!("FilmCraft did not answer `{method}` within {}s", deadline.as_secs())),
        }
    }

    /// `engine.execute` of one engine or UI command id.
    pub async fn execute(&self, command: &str, params: Value, deadline: Duration) -> Result<Value, String> {
        self.call("engine.execute", json!({"command": command, "params": params}), deadline).await
    }

    async fn call_inner(&self, method: &str, params: Value) -> Result<Value, String> {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).await.map_err(|e| format!("cannot reach the FilmCraft window: {e}"))?;
        let (read, mut write) = stream.into_split();
        let mut read = BufReader::new(read.take(MAX_REPLY));
        send(&mut write, &json!({"id": 1, "method": "auth", "params": {"token": self.token}})).await?;
        result(recv(&mut read).await?)?;
        send(&mut write, &json!({"id": 2, "method": method, "params": params})).await?;
        result(recv(&mut read).await?)
    }
}

async fn send(w: &mut tokio::net::tcp::OwnedWriteHalf, v: &Value) -> Result<(), String> {
    let line = format!("{v}\n");
    w.write_all(line.as_bytes()).await.map_err(|e| format!("control channel: {e}"))
}

async fn recv<R: tokio::io::AsyncBufRead + Unpin>(r: &mut R) -> Result<Value, String> {
    let mut buf = String::new();
    let n = r.read_line(&mut buf).await.map_err(|e| format!("control channel: {e}"))?;
    if n == 0 {
        return Err("FilmCraft closed the control connection".into());
    }
    serde_json::from_str(&buf).map_err(|_| "FilmCraft sent a reply that is not JSON".into())
}

/// `{"ok": true, "result": …}` or `{"ok": false, "error": "…"}`.
fn result(reply: Value) -> Result<Value, String> {
    if reply.get("ok") == Some(&Value::Bool(true)) {
        Ok(reply.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(reply.get("error").and_then(Value::as_str).unwrap_or("FilmCraft refused the request").to_string())
    }
}

/// A fresh 64-hex-character token, the form the editor's `FILMCRAFT_CONTROL_TOKEN` requires.
pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no randomness for the control token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A loopback port nothing is using right now. The editor binds it a moment later; the small
/// window in between is why startup retries rather than assumes.
pub fn free_port() -> Result<u16, String> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("no free loopback port: {e}"))?;
    l.local_addr().map(|a| a.port()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_what_the_editor_accepts() {
        let t = new_token().unwrap();
        assert_eq!(t.len(), 64);
        assert!(t.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(t, new_token().unwrap(), "a fresh token per session");
    }

    #[test]
    fn a_refusal_carries_the_editors_words() {
        assert_eq!(result(json!({"ok": true, "result": 3})), Ok(json!(3)));
        assert_eq!(result(json!({"ok": false, "error": "no"})), Err("no".to_string()));
    }

    /// A stand-in editor: checks the token, then answers one request by echoing its method.
    #[tokio::test]
    async fn a_call_signs_in_then_asks() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            let (r, mut w) = s.into_split();
            let mut r = BufReader::new(r);
            let auth = recv(&mut r).await.unwrap();
            let ok = auth["params"]["token"] == "t";
            w.write_all(format!("{}\n", json!({"id": 1, "ok": ok})).as_bytes()).await.unwrap();
            let req = recv(&mut r).await.unwrap();
            w.write_all(format!("{}\n", json!({"id": 2, "ok": true, "result": req["method"]})).as_bytes()).await.unwrap();
        });
        let link = Link::new(port, "t".into());
        assert_eq!(link.call("ui.inspect", json!({}), Duration::from_secs(5)).await, Ok(json!("ui.inspect")));
    }
}
