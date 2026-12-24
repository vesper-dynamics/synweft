//! Loopback-only OpenAI-compatible model discovery and streaming chat client.
//!
//! Uses pure `std::net::TcpStream` against `127.0.0.1` only (never external hosts)
//! so Synweft stays zero-unsafe, locked, and offline-first. Supports Ollama,
//! llama.cpp, vLLM, and any local server exposing `/v1/models` and
//! `/v1/chat/completions` with Server-Sent Events (`stream: true`).
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

const DEFAULT_PORT: u16 = 11434;
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_CONTEXT_BYTES: usize = 14_000;

/// Validated loopback endpoint for local inference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalEndpoint {
    pub port: u16,
    pub model: String,
}

impl LocalEndpoint {
    /// Resolve default loopback port from `SYNWEFT_PORT`, `WEFT_PORT`, or `11434`.
    pub fn default_port() -> u16 {
        std::env::var("SYNWEFT_PORT")
            .or_else(|_| std::env::var("WEFT_PORT"))
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|&p| p > 0)
            .unwrap_or(DEFAULT_PORT)
    }

    /// Resolve an optional default model from `SYNWEFT_MODEL` or `WEFT_MODEL`.
    pub fn env_model() -> Option<String> {
        std::env::var("SYNWEFT_MODEL")
            .or_else(|_| std::env::var("WEFT_MODEL"))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
    }
}

/// One message in a bounded chat request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChatMessage {
    pub role: &'static str,
    pub content: String,
}

/// Streaming events delivered from the background reader thread to GPUI.
#[derive(Debug, Clone)]
pub(crate) enum StreamEvent {
    /// Incremental assistant text delta.
    Delta(String),
    /// Stream finished cleanly.
    Done,
    /// Transport, HTTP, or parse error.
    Error(String),
}

/// Build a bounded system prompt from the active view, draft, optional anchored
/// passage, revolving context window, and live Git state/diff.
pub(crate) fn build_system_prompt(
    active_view: &str,
    doc_name: &str,
    doc_text: &str,
    selection: Option<&str>,
    scope: &str,
    revolving_labels: &[String],
    git_context: Option<&str>,
) -> String {
    let mut prompt = String::from(
        "You are Synweft's local AI collaborator. Answer clearly and concisely. \
         You are reading the user's active workspace (editor draft, Git status/diff, and conversation) directly—never ask them to copy-paste it.",
    );
    prompt.push_str("\n\nCurrent focus page: ");
    prompt.push_str(active_view);
    prompt.push_str("\nActive document: ");
    prompt.push_str(doc_name);
    if !revolving_labels.is_empty() {
        prompt.push_str("\nActive context window: ");
        prompt.push_str(&revolving_labels.join(", "));
    }
    if let Some(git) = git_context
        && !git.trim().is_empty()
    {
        prompt.push_str("\n\nActive Git context:\n");
        prompt.push_str(&truncate_utf8(git, 6000));
    }
    if let Some(sel) = selection
        && !sel.trim().is_empty()
    {
        prompt.push_str("\n\nSelected / anchored passage:\n```\n");
        prompt.push_str(&truncate_utf8(sel, 3000));
        prompt.push_str("\n```");
    }
    if scope != "Selection only" {
        let excerpt = truncate_utf8(doc_text, MAX_CONTEXT_BYTES);
        prompt.push_str("\n\nDocument content:\n```\n");
        prompt.push_str(&excerpt);
        if excerpt.len() < doc_text.len() {
            prompt.push_str("\n… [truncated to budget]");
        }
        prompt.push_str("\n```");
    }
    prompt
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// Query `GET http://127.0.0.1:<port>/v1/models` and return discovered model IDs.
pub(crate) fn discover_models(port: u16) -> Result<Vec<String>, String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|_| format!("No local model server on 127.0.0.1:{port}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let req = format!(
        "GET /v1/models HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|_| "Failed to query local models".to_owned())?;

    let mut reader = BufReader::new(stream);
    let (status, chunked) = read_http_headers(&mut reader)?;
    if status != 200 {
        return Err(format!("Local server returned HTTP {status}"));
    }
    let body = read_http_body(&mut reader, chunked)?;
    parse_model_list(&body)
}

/// Parse an OpenAI `/v1/models` JSON response into sorted, validated model IDs.
pub(crate) fn parse_model_list(body: &[u8]) -> Result<Vec<String>, String> {
    let parsed: Value =
        serde_json::from_slice(body).map_err(|_| "Invalid JSON from /v1/models".to_owned())?;
    let mut models: Vec<String> = parsed["data"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item["id"].as_str())
                .filter(|id| {
                    !id.trim().is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)
                })
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    models.sort();
    models.dedup();
    Ok(models)
}

/// Spawn a background thread streaming `POST /v1/chat/completions` over loopback.
pub(crate) fn spawn_stream(
    endpoint: LocalEndpoint,
    messages: Vec<ChatMessage>,
    cancel: Arc<AtomicBool>,
) -> mpsc::Receiver<StreamEvent> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        if let Err(err) = run_stream(&endpoint, &messages, &cancel, &tx) {
            if !cancel.load(Ordering::Relaxed) {
                let _ = tx.send(StreamEvent::Error(err));
            }
        } else {
            let _ = tx.send(StreamEvent::Done);
        }
    });
    rx
}

fn run_stream(
    endpoint: &LocalEndpoint,
    messages: &[ChatMessage],
    cancel: &Arc<AtomicBool>,
    tx: &mpsc::Sender<StreamEvent>,
) -> Result<(), String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|_| format!("Cannot connect to 127.0.0.1:{}", endpoint.port))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let payload = json!({
        "model": endpoint.model,
        "stream": true,
        "messages": messages.iter().map(|m| json!({"role": m.role, "content": m.content})).collect::<Vec<_>>(),
    });
    let body = serde_json::to_vec(&payload).map_err(|_| "Failed to encode request".to_owned())?;
    let headers = format!(
        "POST /v1/chat/completions HTTP/1.1\r\n\
         Host: 127.0.0.1:{}\r\n\
         Content-Type: application/json\r\n\
         Accept: text/event-stream\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n",
        endpoint.port,
        body.len()
    );
    stream
        .write_all(headers.as_bytes())
        .and_then(|_| stream.write_all(&body))
        .map_err(|_| "Failed to send request to local model".to_owned())?;

    let mut reader = BufReader::new(stream);
    let (status, chunked) = read_http_headers(&mut reader)?;
    if status != 200 {
        return Err(format!("Local model returned HTTP {status}"));
    }
    if chunked {
        stream_chunked_sse(&mut reader, cancel, tx)
    } else {
        stream_plain_sse(&mut reader, cancel, tx)
    }
}

fn read_http_headers<R: BufRead>(reader: &mut R) -> Result<(u16, bool), String> {
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|_| "Local server closed connection".to_owned())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "Malformed HTTP response from local server".to_owned())?;

    let mut chunked = false;
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .map_err(|_| "Interrupted reading HTTP headers".to_owned())?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
            chunked = true;
        }
    }
    Ok((status, chunked))
}

fn read_http_body<R: BufRead>(reader: &mut R, chunked: bool) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    if chunked {
        loop {
            let mut size_line = String::new();
            let n = reader
                .read_line(&mut size_line)
                .map_err(|_| "Interrupted reading chunk size".to_owned())?;
            if n == 0 {
                break;
            }
            let hex = size_line.trim().split(';').next().unwrap_or("");
            let len = usize::from_str_radix(hex, 16)
                .map_err(|_| "Invalid chunked encoding".to_owned())?;
            if len == 0 {
                break;
            }
            if out.len() + len > MAX_RESPONSE_BYTES {
                return Err("Response exceeded local budget".to_owned());
            }
            let start = out.len();
            out.resize(start + len, 0);
            reader
                .read_exact(&mut out[start..])
                .map_err(|_| "Truncated chunk body".to_owned())?;
            let mut crlf = String::new();
            let _ = reader.read_line(&mut crlf);
        }
    } else {
        let mut limited = reader.take(MAX_RESPONSE_BYTES as u64);
        limited
            .read_to_end(&mut out)
            .map_err(|_| "Failed to read HTTP body".to_owned())?;
    }
    Ok(out)
}

fn stream_plain_sse<R: BufRead>(
    reader: &mut R,
    cancel: &Arc<AtomicBool>,
    tx: &mpsc::Sender<StreamEvent>,
) -> Result<(), String> {
    let mut line = String::new();
    let mut total = 0usize;
    while !cancel.load(Ordering::Relaxed) {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|_| "Stream interrupted".to_owned())?;
        if n == 0 {
            break;
        }
        if handle_sse_line(&line, &mut total, tx)? {
            break;
        }
    }
    Ok(())
}

fn stream_chunked_sse<R: BufRead>(
    reader: &mut R,
    cancel: &Arc<AtomicBool>,
    tx: &mpsc::Sender<StreamEvent>,
) -> Result<(), String> {
    let mut pending = String::new();
    let mut total = 0usize;
    while !cancel.load(Ordering::Relaxed) {
        let mut size_line = String::new();
        let n = reader
            .read_line(&mut size_line)
            .map_err(|_| "Stream interrupted".to_owned())?;
        if n == 0 {
            break;
        }
        let hex = size_line.trim().split(';').next().unwrap_or("");
        if hex.is_empty() {
            continue;
        }
        let len =
            usize::from_str_radix(hex, 16).map_err(|_| "Invalid SSE chunk size".to_owned())?;
        if len == 0 {
            break;
        }
        let mut buf = vec![0u8; len];
        reader
            .read_exact(&mut buf)
            .map_err(|_| "Truncated SSE chunk".to_owned())?;
        let mut crlf = String::new();
        let _ = reader.read_line(&mut crlf);

        pending.push_str(&String::from_utf8_lossy(&buf));
        while let Some(pos) = pending.find('\n') {
            let line: String = pending.drain(..=pos).collect();
            if handle_sse_line(&line, &mut total, tx)? {
                return Ok(());
            }
        }
    }
    if !pending.is_empty() {
        let _ = handle_sse_line(&pending, &mut total, tx)?;
    }
    Ok(())
}

/// Process one SSE line. Returns `Ok(true)` when `[DONE]` is reached.
pub(crate) fn handle_sse_line(
    line: &str,
    total_bytes: &mut usize,
    tx: &mpsc::Sender<StreamEvent>,
) -> Result<bool, String> {
    let trimmed = line.trim();
    let Some(data) = trimmed.strip_prefix("data:") else {
        return Ok(false);
    };
    let payload = data.trim();
    if payload.is_empty() {
        return Ok(false);
    }
    if payload == "[DONE]" {
        return Ok(true);
    }
    let parsed: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return Ok(false),
    };
    if let Some(delta) = parsed["choices"][0]["delta"]["content"].as_str()
        && !delta.is_empty()
    {
        *total_bytes += delta.len();
        if *total_bytes > MAX_RESPONSE_BYTES {
            return Err("Assistant reply exceeded local byte cap".to_owned());
        }
        let _ = tx.send(StreamEvent::Delta(delta.to_owned()));
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_model_list_and_streams_sse_deltas() {
        let json_body =
            br#"{"data":[{"id":"qwen3:4b-instruct"},{"id":"gemma4:12b"},{"id":"gemma4:12b"}]}"#;
        let models = parse_model_list(json_body).unwrap();
        assert_eq!(models, vec!["gemma4:12b", "qwen3:4b-instruct"]);

        let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n\
                   data: {\"choices\":[{\"delta\":{\"content\":\"Synweft\"}}]}\n\n\
                   data: [DONE]\n";
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut cursor = std::io::Cursor::new(sse.as_bytes());
        stream_plain_sse(&mut cursor, &cancel, &tx).unwrap();
        drop(tx);
        let combined: String = rx
            .into_iter()
            .filter_map(|e| match e {
                StreamEvent::Delta(s) => Some(s),
                _ => None,
            })
            .collect();
        assert_eq!(combined, "Hello Synweft");
    }

    #[test]
    fn builds_bounded_system_prompt_with_selection_and_context() {
        let prompt = build_system_prompt(
            "Git",
            "concept.md",
            "# Synweft\nBody",
            Some("Body"),
            "Active draft",
            &["concept.md".into()],
            Some("Branch: main\nFile diff: concept.md"),
        );
        assert!(prompt.contains("concept.md"));
        assert!(prompt.contains("Selected / anchored passage"));
        assert!(prompt.contains("# Synweft"));
        assert!(prompt.contains("Active Git context"));
    }
}
