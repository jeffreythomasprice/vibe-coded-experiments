use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use audio_recorder_schema::transcript::{Snippet, Transcript, TranscriptSource, TranscriptSourceDirection};

use crate::{
    config::{LlmProvider, LlmSettings},
    transcript::TRANSCRIPT_VERSION,
};

pub fn transcript_of(texts: &[&str]) -> Transcript {
    let source = TranscriptSource { description: "Mic".into(), direction: TranscriptSourceDirection::Input };
    Transcript {
        version: TRANSCRIPT_VERSION,
        created_at: "2026-11-23T10:00:00Z".into(),
        model: "m".into(),
        language: None,
        diarized: false,
        sources: [("input:mic".to_string(), source)].into_iter().collect(),
        speakers: Default::default(),
        snippets: texts
            .iter()
            .enumerate()
            .map(|(i, text)| Snippet {
                source: "input:mic".into(),
                speaker: None,
                segment: "tracks/mic-0.wav".into(),
                start_ns: i as u64 * 1_000_000_000,
                end_ns: i as u64 * 1_000_000_000 + 500_000_000,
                text: text.to_string(),
            })
            .collect(),
    }
}

pub fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("audio-recorder-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub type Requests = Arc<Mutex<Vec<(String, String)>>>;

pub fn fake_server(route: impl Fn(&str, &str) -> (u16, String) + Send + 'static) -> (String, Requests) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let seen = Requests::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        loop {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let mut data = Vec::new();
            let mut buf = [0u8; 8192];
            let (path, body) = loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                data.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&data).to_string();
                let path = text.split_whitespace().nth(1).unwrap_or_default().to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                        .unwrap_or(0);
                    if body.len() >= length || n == 0 {
                        break (path, body.to_string());
                    }
                } else if n == 0 {
                    break (path, String::new());
                }
            };
            let (status, payload) = route(&path, &body);
            log.lock().unwrap().push((path, body));
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
                payload.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (host, seen)
}

pub fn chat_reply(reply: &str) -> (u16, String) {
    (200, format!(r#"{{ "message": {{ "role": "assistant", "content": {reply:?} }}, "done": true, "done_reason": "stop" }}"#))
}

pub fn llm_for(host: String, num_ctx: impl Into<Option<u32>>) -> LlmSettings {
    let mut settings = LlmSettings::default();
    settings.provider = LlmProvider::Ollama;
    settings.ollama.host = host;
    settings.ollama.model = "m".into();
    settings.ollama.num_ctx = num_ctx.into();
    settings.max_output_tokens = 512;
    settings.timeout = std::time::Duration::from_secs(10);
    settings
}
