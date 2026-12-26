//! The providers over a real connection: a small server on this machine answers in the wire format
//! of each kind. No model is called.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arc_base::Cancel;
use archbuilder_assist::provider::http::{Http, Timeouts};
use archbuilder_assist::provider::{
    Client, Kind, Message, Provider, ProviderConfig, Reply, Request, Stop, Tool, ToolResult,
};
use serde_json::{Value, json};

/// A request the server received: its first line and headers, and its body.
type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// What the server does with one connection.
enum Answer {
    /// Status line, extra headers, content type and body.
    Send(&'static str, &'static str, &'static str, String),
    /// The start of a stream, then silence.
    Stall(String),
    /// Closes the connection in the middle of a promised body.
    Break,
}

fn json_answer(body: &Value) -> Answer {
    Answer::Send("200 OK", "", "application/json", body.to_string())
}

fn events(body: &str) -> Answer {
    Answer::Send(
        "200 OK",
        "",
        "text/event-stream; charset=utf-8",
        body.to_owned(),
    )
}

fn read_request(stream: &TcpStream) -> (String, Value) {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        head.push_str(&line);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (head, serde_json::from_slice(&body).unwrap())
}

/// Serves the answers in order, one per connection, and returns the address and what it received.
fn serve(answers: Vec<Answer>) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Seen::default();
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&stream);
            log.lock().unwrap().push(request);
            match answer {
                Answer::Send(status, extra, kind, body) => {
                    let head = format!(
                        "HTTP/1.1 {status}\r\n{extra}content-type: {kind}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    // Small pieces, so that events and characters are cut.
                    for part in body.as_bytes().chunks(7) {
                        if stream.write_all(part).is_err() {
                            break;
                        }
                        let _ = stream.flush();
                    }
                }
                Answer::Stall(start) => {
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n{start}"
                    );
                    let _ = stream.flush();
                    std::thread::sleep(Duration::from_secs(20));
                }
                Answer::Break => {
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 500\r\n\r\n{",
                    );
                }
            }
        }
    });
    (address, seen)
}

fn config(kind: Kind, address: &str, stream: bool) -> ProviderConfig {
    ProviderConfig {
        base_url: if kind == Kind::Chat {
            format!("{address}/v1")
        } else {
            address.to_owned()
        },
        model: "test-model".to_owned(),
        key_env: None,
        stream,
        ..ProviderConfig::new(kind)
    }
}

fn client(config: ProviderConfig) -> Client<Http> {
    let timeouts = Timeouts {
        connect: Duration::from_secs(2),
        silence: Duration::from_millis(600),
        total: Duration::from_secs(10),
    };
    Client::new(config, Http::new(timeouts)).unwrap()
}

fn request() -> Request {
    Request {
        system: "Be brief.".to_owned(),
        messages: vec![Message::User("Kaç oda var?".to_owned())],
        tools: vec![Tool {
            name: "find_objects".to_owned(),
            description: "Lists objects.".to_owned(),
            schema: json!({ "type": "object", "properties": { "kind": { "type": "string" } } }),
        }],
    }
}

/// Sends the request and returns the reply with the text that was streamed.
fn send(client: &Client<Http>, request: &Request) -> arc_base::Result<(Reply, String)> {
    let mut said = String::new();
    let reply = client.complete(request, &Cancel::new(), &mut |t| said.push_str(t))?;
    Ok((reply, said))
}

/// Adds the reply and one result per call.
fn answer(request: &mut Request, reply: Reply, content: &str, is_error: bool) {
    let results = reply
        .calls
        .iter()
        .map(|c| ToolResult {
            id: c.id.clone(),
            content: content.to_owned(),
            is_error,
        })
        .collect();
    request.messages.push(Message::Assistant(reply));
    request.messages.push(Message::Results(results));
}

const MESSAGES_TOOL_STREAM: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[],"stop_reason":null,"usage":{"input_tokens":20,"cache_read_input_tokens":100,"output_tokens":1}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"c2ln"}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: ping
data: {"type":"ping"}

event: content_block_start
data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Odalara "}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"bakıyorum."}}

event: content_block_stop
data: {"type":"content_block_stop","index":1}

event: content_block_start
data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"find_objects","input":{}}}

event: content_block_delta
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"kind\":"}}

event: content_block_delta
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"room\"}"}}

event: content_block_stop
data: {"type":"content_block_stop","index":2}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":42}}

event: message_stop
data: {"type":"message_stop"}

"#;

#[test]
fn messages_two_turns_streamed_then_whole() {
    let last = json!({
        "id": "msg_2", "type": "message", "role": "assistant", "model": "test-model",
        "content": [{ "type": "text", "text": "Yedi oda var." }],
        "stop_reason": "end_turn", "usage": { "input_tokens": 9, "output_tokens": 5 },
    });
    let (address, seen) = serve(vec![events(MESSAGES_TOOL_STREAM), json_answer(&last)]);
    let client = client(config(Kind::Messages, &address, true));
    let mut request = request();

    let (reply, said) = send(&client, &request).unwrap();
    assert_eq!(
        (reply.text.as_str(), said.as_str()),
        ("Odalara bakıyorum.", "Odalara bakıyorum.")
    );
    assert_eq!(reply.stop, Stop::Tools);
    assert_eq!(
        (reply.usage.input, reply.usage.cached, reply.usage.output),
        (120, 100, 42)
    );
    assert_eq!(reply.calls.len(), 1);
    assert_eq!(reply.calls[0].input, json!({ "kind": "room" }));
    assert_eq!(reply.calls[0].malformed, None);

    answer(&mut request, reply, "7 rooms", false);
    let (reply, said) = send(&client, &request).unwrap();
    assert_eq!((reply.stop, said.as_str()), (Stop::Done, "Yedi oda var."));

    let seen = seen.lock().unwrap();
    let (head, first) = &seen[0];
    assert!(head.starts_with("POST /v1/messages HTTP/1.1"), "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("anthropic-version: 2026-10-21")
    );
    assert_eq!(first["system"], "Be brief.");
    assert_eq!(first["stream"], true);
    assert_eq!(first["tools"][0]["input_schema"]["type"], "object");
    for removed in ["temperature", "top_p", "top_k", "thinking", "tool_choice"] {
        assert!(first.get(removed).is_none(), "{removed}");
    }
    // The model's turn goes back unchanged, with the thinking block and its signature.
    let turn = &seen[1].1["messages"];
    assert_eq!(turn[0], first["messages"][0]);
    assert_eq!(turn[1]["role"], "assistant");
    assert_eq!(
        turn[1]["content"][0],
        json!({ "type": "thinking", "thinking": "", "signature": "c2ln" })
    );
    assert_eq!(turn[1]["content"][2]["input"], json!({ "kind": "room" }));
    assert_eq!(
        turn[2],
        json!({ "role": "user", "content": [
            { "type": "tool_result", "tool_use_id": "toolu_1", "content": "7 rooms", "is_error": false },
        ]})
    );
}

const CHAT_TOOL_STREAM: &str = r#"data: {"id":"c1","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","content":"Bakıyorum"},"finish_reason":null}]}

data: {"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"find_objects","arguments":""}}]},"finish_reason":null}]}

data: {"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"kind\": \"do"}}]},"finish_reason":null}]}

data: {"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"or\"}"}}]},"finish_reason":null}]}

data: {"id":"c1","choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"id":"call_b","type":"function","function":{"name":"find_objects","arguments":"{\"kind\": \"window"}}]},"finish_reason":null}]}

data: {"id":"c1","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}

data: {"id":"c1","choices":[],"usage":{"prompt_tokens":30,"completion_tokens":12,"total_tokens":42}}

data: [DONE]

"#;

#[test]
fn chat_two_turns_with_a_malformed_call() {
    let last = json!({
        "choices": [{ "index": 0, "finish_reason": "stop",
            "message": { "role": "assistant", "content": "Bitti.", "refusal": null } }],
        "usage": { "prompt_tokens": 4, "completion_tokens": 2 },
    });
    let (address, seen) = serve(vec![events(CHAT_TOOL_STREAM), json_answer(&last)]);
    let client = client(config(Kind::Chat, &address, true));
    let mut request = request();

    let (reply, said) = send(&client, &request).unwrap();
    assert_eq!(
        (said.as_str(), reply.stop.clone()),
        ("Bakıyorum", Stop::Tools)
    );
    assert_eq!((reply.usage.input, reply.usage.output), (30, 12));
    assert_eq!(reply.calls[0].input, json!({ "kind": "door" }));
    assert!(
        reply.calls[1]
            .malformed
            .as_deref()
            .unwrap()
            .contains("not valid JSON")
    );

    answer(&mut request, reply, "no", true);
    let (reply, _) = send(&client, &request).unwrap();
    assert_eq!((reply.text.as_str(), reply.stop), ("Bitti.", Stop::Done));

    let seen = seen.lock().unwrap();
    assert!(seen[0].0.starts_with("POST /v1/chat/completions HTTP/1.1"));
    assert!(
        !seen[0].0.to_ascii_lowercase().contains("authorization"),
        "no key, no header"
    );
    assert_eq!(seen[0].1["max_tokens"], 16_000);
    let turn = &seen[1].1["messages"];
    assert_eq!(turn[0], json!({ "role": "system", "content": "Be brief." }));
    // Every argument text that goes back is valid JSON, also that of the broken call.
    let sent = |i: usize| {
        let text = turn[2]["tool_calls"][i]["function"]["arguments"]
            .as_str()
            .unwrap();
        serde_json::from_str::<Value>(text).unwrap()
    };
    assert_eq!((sent(0), sent(1)), (json!({ "kind": "door" }), json!({})));
    assert_eq!(
        turn[3],
        json!({ "role": "tool", "tool_call_id": "call_a", "content": "Error: no" })
    );
    assert_eq!(turn[4]["tool_call_id"], "call_b");
}

#[test]
fn local_runtimes_that_bend_the_format_are_read() {
    // The arguments as an object, no identifiers, and "stop" for a turn that calls tools.
    let whole = json!({ "choices": [{ "finish_reason": "stop", "message": {
        "role": "assistant", "content": null,
        "tool_calls": [{ "function": { "name": "find_objects", "arguments": { "kind": "wall" } } }],
    } }] });
    let stream = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"x\",\"function\":{\"name\":\"a\",\"arguments\":\"{}\"}},{\"id\":\"y\",\"function\":{\"name\":\"b\",\"arguments\":\"{}\"}}]},\"finish_reason\":\"stop\"}]}\n\n";
    let (address, _) = serve(vec![json_answer(&whole), events(stream)]);
    let client = client(config(Kind::Chat, &address, false));
    let (reply, _) = send(&client, &request()).unwrap();
    assert_eq!(
        (reply.stop, reply.calls[0].id.as_str()),
        (Stop::Tools, "call_0")
    );
    assert_eq!(reply.calls[0].input, json!({ "kind": "wall" }));
    let (reply, _) = send(&client, &request()).unwrap();
    let names: Vec<_> = reply.calls.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["a", "b"]);
}

#[test]
fn a_server_that_wants_the_newer_limit_field_gets_it() {
    let refusal = json!({ "error": { "type": "invalid_request_error", "param": "max_tokens",
        "message": "Unsupported parameter: use 'max_completion_tokens' instead." } });
    let done = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "ok" } }] });
    let (address, seen) = serve(vec![
        Answer::Send(
            "400 Bad Request",
            "",
            "application/json",
            refusal.to_string(),
        ),
        json_answer(&done),
    ]);
    send(&client(config(Kind::Chat, &address, false)), &request()).unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen[1].1.get("max_tokens").is_none());
    assert_eq!(seen[1].1["max_completion_tokens"], 16_000);
}

#[test]
fn rate_limits_are_retried_and_then_reported() {
    let busy = || {
        let body = json!({ "type": "error",
            "error": { "type": "rate_limit_error", "message": "Slow down" } });
        Answer::Send(
            "429 Too Many Requests",
            "retry-after: 0\r\n",
            "application/json",
            body.to_string(),
        )
    };
    let done = json!({ "content": [{ "type": "text", "text": "ok" }], "stop_reason": "end_turn" });
    let (address, seen) = serve(vec![busy(), json_answer(&done), busy(), busy(), busy()]);
    let client = client(config(Kind::Messages, &address, false));
    assert_eq!(send(&client, &request()).unwrap().0.text, "ok");
    let error = send(&client, &request()).unwrap_err();
    assert_eq!(error.code(), "ab.assist.provider_busy");
    assert_eq!(error.arguments()["message"], "Slow down".into());
    assert_eq!(error.details()["type"], "rate_limit_error".into());
    assert_eq!(seen.lock().unwrap().len(), 5);

    // A pause longer than half a minute is not waited for.
    let (address, seen) = serve(vec![Answer::Send(
        "429 Too Many Requests",
        "retry-after: 3600\r\n",
        "application/json",
        "{}".to_owned(),
    )]);
    let error = send(
        &self::client(config(Kind::Messages, &address, false)),
        &request(),
    )
    .unwrap_err();
    assert_eq!(
        (error.code(), seen.lock().unwrap().len()),
        ("ab.assist.provider_busy", 1)
    );
}

#[test]
fn errors_and_broken_answers_have_their_codes() {
    let error_body =
        |kind: &str| json!({ "error": { "type": kind, "message": "why" } }).to_string();
    let cases = vec![
        (
            Answer::Send(
                "401 Unauthorized",
                "",
                "application/json",
                error_body("authentication_error"),
            ),
            "ab.assist.key_refused",
        ),
        (
            Answer::Send(
                "404 Not Found",
                "",
                "application/json",
                error_body("not_found_error"),
            ),
            "ab.assist.provider_error",
        ),
        (
            Answer::Send(
                "302 Found",
                "location: http://example.com/\r\n",
                "text/html",
                String::new(),
            ),
            "ab.assist.provider_error",
        ),
        (
            Answer::Send("200 OK", "", "text/html", "<html>".to_owned()),
            "ab.assist.reply_invalid",
        ),
        (
            json_answer(&json!({ "hello": 1 })),
            "ab.assist.reply_invalid",
        ),
        (events("data: {broken\n\n"), "ab.assist.reply_invalid"),
        // A stream that ends in the middle is not taken for a complete answer.
        (
            events(
                "data: {\"type\":\"content_block_start\",\"content_block\":{\"type\":\"text\",\"text\":\"half\"}}\n\n",
            ),
            "ab.assist.reply_invalid",
        ),
        (
            events(
                "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
            ),
            "ab.assist.provider_busy",
        ),
        (Answer::Break, "ab.assist.unreachable"),
        (Answer::Stall(String::new()), "ab.assist.timeout"),
    ];
    for (answer, code) in cases {
        let (address, _) = serve(vec![answer]);
        let error = send(&client(config(Kind::Messages, &address, true)), &request()).unwrap_err();
        assert_eq!(
            error.code(),
            code,
            "{:?} {:?}",
            error.arguments(),
            error.source_chain()
        );
    }
    // Nobody listens.
    let free = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    // The usual time limits: Windows takes about two seconds to refuse a connection.
    let config = config(Kind::Chat, &format!("http://{free}"), true);
    let client = Client::new(config, Http::default()).unwrap();
    let error = send(&client, &request()).unwrap_err();
    assert_eq!(error.code(), "ab.assist.unreachable");
}

#[test]
fn a_running_answer_stops_at_once() {
    let start = "data: {\"type\":\"content_block_start\",\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n";
    let (address, _) = serve(vec![Answer::Stall(start.to_owned())]);
    let client = Client::new(config(Kind::Messages, &address, true), Http::default()).unwrap();
    let cancel = Cancel::new();
    let began = Instant::now();
    let mut said = String::new();
    let error = client
        .complete(&request(), &cancel, &mut |text| {
            said.push_str(text);
            cancel.cancel();
        })
        .unwrap_err();
    assert_eq!((error.code(), said.as_str()), ("base.cancelled", "Hello"));
    assert!(began.elapsed() < Duration::from_secs(3));
}

#[test]
fn the_key_is_sent_in_its_header_and_shown_nowhere() {
    // A variable that every test run has: its value stands in for a key.
    let (name, key) = ("CARGO_PKG_NAME", std::env::var("CARGO_PKG_NAME").unwrap());
    let echo = json!({ "error": { "type": "invalid_request_error", "message": format!("bad {key} here") } });
    for (kind, header) in [
        (Kind::Messages, format!("x-api-key: {key}")),
        (Kind::Chat, format!("authorization: bearer {key}")),
    ] {
        let (address, seen) = serve(vec![
            Answer::Send("400 Bad Request", "", "application/json", echo.to_string()),
            events(&format!("data: {echo}\n\n")),
        ]);
        let config = ProviderConfig {
            key_env: Some(name.to_owned()),
            ..config(kind, &address, true)
        };
        assert_eq!(config.key_is_set(), Some(true));
        let client = client(config);
        for _ in 0..2 {
            let error = send(&client, &request()).unwrap_err();
            assert!(!format!("{error:?}").contains(&key), "{error:?}");
            assert_eq!(error.arguments()["message"], "bad [key] here".into());
        }
        assert!(!client.show(&request()).1.to_string().contains(&key));
        assert!(
            seen.lock().unwrap()[0]
                .0
                .to_ascii_lowercase()
                .contains(&header)
        );
    }
    let config = ProviderConfig {
        key_env: Some("ARCHBUILDER_NO_SUCH_VARIABLE".to_owned()),
        ..config(Kind::Chat, "http://127.0.0.1:9", true)
    };
    let error = send(&client(config), &request()).unwrap_err();
    assert_eq!(error.code(), "ab.assist.key_missing");
}

/// One short request to the provider of the environment (`ARCHBUILDER_ASSIST_PROVIDER` and the
/// others). It costs money with a paid provider, so it runs only on request:
/// `cargo test -p archbuilder-assist --features http --test provider_http -- --ignored`.
#[test]
#[ignore = "calls the provider named in the environment"]
fn live() {
    let config = ProviderConfig::from_env()
        .unwrap()
        .expect("a provider in the environment");
    let client = Client::new(config, Http::default()).unwrap();
    let mut request = request();
    request.messages = vec![Message::User("List the rooms with the tool.".to_owned())];
    let (reply, _) = send(&client, &request).unwrap();
    assert_eq!(reply.stop, Stop::Tools);
}
