//! The Model Context Protocol server (M26 step 3): a thin layer over the automation
//! channel.
//!
//! It speaks JSON-RPC 2.0 as newline-delimited JSON on stdin and stdout (the MCP stdio
//! transport): `initialize`, `tools/list`, `tools/call` and `ping`. Each tool is one
//! request on the app's control channel, so the app must run with `--control`. Logs go to
//! stderr; stdout carries protocol messages only.

use std::io::Write;

use gscore_automation::{Client, protocol};
use serde_json::{Value, json};

use super::Target;
use crate::CliError;

/// The MCP protocol version this server speaks.
const PROTOCOL_VERSION: &str = "2024-11-05";

/// The largest request line accepted, in bytes.
const MAX_LINE_BYTES: usize = 1024 * 1024;

/// One tool: the name an agent calls, the app method behind it and its input schema.
struct Tool {
    name: &'static str,
    method: &'static str,
    description: &'static str,
    schema: Value,
}

/// Every tool this server offers.
fn tools() -> Vec<Tool> {
    let empty = || json!({"type": "object", "properties": {}});
    vec![
        Tool {
            name: "guitarscore_info",
            method: "app.info",
            description: "The app's version and the methods of its automation channel.",
            schema: empty(),
        },
        Tool {
            name: "guitarscore_state",
            method: "app.state",
            description: "The open songs and the active one: cursor, selection, playback position and \
                 state, the audio output and the mixer's meters.",
            schema: empty(),
        },
        Tool {
            name: "guitarscore_issues",
            method: "app.issues",
            description: "The active song's model issues: bars that are not filled, a string with two \
                 notes, and so on, with their bar, track, voice and beat.",
            schema: empty(),
        },
        Tool {
            name: "guitarscore_open_song",
            method: "song.open",
            description: "Open a Guitar Pro file in the app and make it the active song.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The file to open."},
                },
                "required": ["path"],
            }),
        },
        Tool {
            name: "guitarscore_set_cursor",
            method: "cursor.set",
            description: "Move the edit cursor. Measures, tracks and strings are 1-based; the beat is \
                 0-based.",
            schema: json!({
                "type": "object",
                "properties": {
                    "measure": {"type": "integer", "minimum": 1},
                    "track": {"type": "integer", "minimum": 1},
                    "beat": {"type": "integer", "minimum": 0},
                    "string": {"type": "integer", "minimum": 1},
                },
            }),
        },
        Tool {
            name: "guitarscore_play",
            method: "play",
            description: "Play from a bar and, when `to_measure` is given, loop that range, as the app \
                 plays it. Returns once playback has started; use guitarscore_state to watch \
                 the position.",
            schema: json!({
                "type": "object",
                "properties": {
                    "from_measure": {"type": "integer", "minimum": 1},
                    "to_measure": {"type": "integer", "minimum": 1},
                    "track": {"type": "integer", "minimum": 1},
                    "loop": {"type": "boolean"},
                },
                "required": ["from_measure"],
            }),
        },
        Tool {
            name: "guitarscore_stop",
            method: "stop",
            description: "Stop playback.",
            schema: empty(),
        },
        Tool {
            name: "guitarscore_screenshot",
            method: "screenshot",
            description: "The app window as a PNG. With `path`, the file is written there and its name \
                 returned; without it the picture comes back as an image.",
            schema: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Where to write the PNG."},
                },
            }),
        },
        Tool {
            name: "guitarscore_render_audio",
            method: "audio.render",
            description: "Render a bar range through the app's own sound (SoundFont, modelled strings, \
                 tones and buses) to a WAV file, and return its path. Use it to listen to what \
                 the app plays.",
            schema: json!({
                "type": "object",
                "properties": {
                    "from_measure": {"type": "integer", "minimum": 1},
                    "to_measure": {"type": "integer", "minimum": 1},
                    "path": {"type": "string", "description": "The WAV file to write."},
                },
                "required": ["from_measure", "path"],
            }),
        },
        Tool {
            name: "guitarscore_find_control",
            method: "ui.find",
            description: "Find a control of the app window by its accessible name (a button's or \
                 checkbox's text, a field's label): its role, place (rect in points: x, y, \
                 width, height), whether it is enabled, covered by a window, and its value or \
                 on/off state. Several controls of the same name need `role`, `within` or `index`.",
            schema: json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "The control's name; case and a trailing ':' are ignored."},
                    "role": {"type": "string", "description": "An AccessKit role: Button, CheckBox, TextInput, ..."},
                    "within": {"type": "string", "description": "The name of a group or window it is in."},
                    "index": {"type": "integer", "minimum": 0, "description": "Which match, in reading order."},
                },
                "required": ["name"],
            }),
        },
        Tool {
            name: "guitarscore_click",
            method: "ui.click",
            description: "Click in the app window as a person would: on a control named like \
                 guitarscore_find_control's `name` (with `role`, `within`, `index`), or at `x`, \
                 `y` in points. Returns the app's state after the frame that saw the click.",
            schema: json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "role": {"type": "string"},
                    "within": {"type": "string"},
                    "index": {"type": "integer", "minimum": 0},
                    "x": {"type": "number"},
                    "y": {"type": "number"},
                    "button": {"type": "string", "enum": ["left", "right", "middle"]},
                    "count": {"type": "integer", "minimum": 1, "maximum": 3},
                },
            }),
        },
        Tool {
            name: "guitarscore_drag",
            method: "ui.drag",
            description: "Drag with a mouse button held down, from one point to another (egui \
                 points), as a person would: select bars, move a sync marker, resize the sync \
                 strip. Returns the app's state after the frame that saw the drag.",
            schema: json!({
                "type": "object",
                "properties": {
                    "from": {
                        "type": "object",
                        "properties": {"x": {"type": "number"}, "y": {"type": "number"}},
                        "required": ["x", "y"],
                    },
                    "to": {
                        "type": "object",
                        "properties": {"x": {"type": "number"}, "y": {"type": "number"}},
                        "required": ["x", "y"],
                    },
                    "button": {"type": "string", "enum": ["left", "right", "middle"]},
                    "steps": {"type": "integer", "minimum": 1, "maximum": 200},
                    "shift": {"type": "boolean"},
                    "alt": {"type": "boolean"},
                    "ctrl": {"type": "boolean"},
                    "command": {"type": "boolean"},
                },
                "required": ["from", "to"],
            }),
        },
        Tool {
            name: "guitarscore_press_key",
            method: "ui.key",
            description: "Press a key in the app window (egui's key names: \"A\", \"5\", \"Enter\", \
                 \"Left\", \"F5\"), with modifiers. Returns the app's state afterwards.",
            schema: json!({
                "type": "object",
                "properties": {
                    "key": {"type": "string"},
                    "text": {"type": "string", "description": "What the key types, if not the key itself."},
                    "shift": {"type": "boolean"},
                    "alt": {"type": "boolean"},
                    "ctrl": {"type": "boolean"},
                    "command": {"type": "boolean"},
                },
                "required": ["key"],
            }),
        },
    ]
}

/// Runs the server until its input closes.
pub(super) fn serve(target: &Target<'_>) -> Result<String, CliError> {
    eprintln!("gscore-cli mcp: reading MCP messages on stdin");
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut client: Option<Client> = None;
    loop {
        // A bounded read: a client that never sends a newline cannot make this grow.
        let line = protocol::read_line(&mut input, MAX_LINE_BYTES)
            .map_err(|e| CliError::Failed(format!("cannot read a request: {e}\n")))?;
        let Some(line) = line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(trimmed) {
            Ok(request) => request,
            Err(e) => {
                let error = rpc_error(Value::Null, -32700, &format!("not JSON: {e}"));
                write_line(&mut output, &error)?;
                continue;
            }
        };
        if let Some(response) = handle(&request, &mut client, target) {
            write_line(&mut output, &response)?;
        }
    }
    Ok(String::new())
}

/// Handles one JSON-RPC message; `None` for a notification.
pub(super) fn handle(
    request: &Value,
    client: &mut Option<Client>,
    target: &Target<'_>,
) -> Option<Value> {
    let id = request.get("id").cloned();
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    // A message without an id is a notification: do it, answer nothing.
    let notification = id.is_none();
    let id = id.unwrap_or(Value::Null);
    let response = match method.as_str() {
        "initialize" => {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {"tools": {}},
                    "serverInfo": {
                        "name": "guitarscore",
                        "version": gscore_version::VERSION,
                    },
                },
            })
        }
        "notifications/initialized" | "notifications/cancelled" => {
            return None;
        }
        "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
        "tools/list" => {
            let tools: Vec<Value> = tools()
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "inputSchema": tool.schema,
                    })
                })
                .collect();
            json!({"jsonrpc": "2.0", "id": id, "result": {"tools": tools}})
        }
        "tools/call" => handle_tool_call(&id, request, client, target),
        other => rpc_error(id, -32601, &format!("no method {other}")),
    };
    if notification { None } else { Some(response) }
}

/// Runs `tools/call` against the app.
fn handle_tool_call(
    id: &Value,
    request: &Value,
    client: &mut Option<Client>,
    target: &Target<'_>,
) -> Value {
    let Some(params) = request.get("params") else {
        return rpc_error(id.clone(), -32602, "tools/call needs params");
    };
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return rpc_error(id.clone(), -32602, "tools/call needs a tool name");
    };
    let Some(tool) = tools().into_iter().find(|tool| tool.name == name) else {
        return rpc_error(id.clone(), -32602, &format!("no tool {name}"));
    };
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return rpc_error(id.clone(), -32602, "a tool's arguments must be an object");
    }
    let (content, failed) = match call_app(tool.method, arguments, client, target) {
        Ok(value) => (content_of(value), false),
        Err(message) => (vec![json!({"type": "text", "text": message})], true),
    };
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": content,
            "isError": failed,
        },
    })
}

/// A tool result as MCP content: the result as pretty JSON, and an inline screenshot as an
/// image block (so a vision model sees the picture, not a page of base64).
fn content_of(mut value: Value) -> Vec<Value> {
    let image = value
        .as_object_mut()
        .and_then(|object| object.remove("png_base64"))
        .and_then(|data| data.as_str().map(str::to_owned));
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "null".to_owned());
    let mut content = vec![json!({"type": "text", "text": text})];
    if let Some(data) = image {
        content.push(json!({"type": "image", "data": data, "mimeType": "image/png"}));
    }
    content
}

/// Calls the app, connecting on the first tool call.
fn call_app(
    method: &str,
    arguments: Value,
    client: &mut Option<Client>,
    target: &Target<'_>,
) -> Result<Value, String> {
    if client.is_none() {
        *client = Some(target.connect().map_err(|e| e.to_string())?);
    }
    let Some(connected) = client.as_mut() else {
        return Err("the app is not connected".to_owned());
    };
    match connected.call(method, super::absolute_paths(arguments)) {
        Ok(value) => Ok(value),
        Err(message) => {
            // One error closes the connection either way: a transport failure needs a
            // reconnect, and reconnecting after an app error costs one loopback connect.
            *client = None;
            Err(message)
        }
    }
}

/// A JSON-RPC error response.
fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message},
    })
}

/// Writes one response line and flushes it.
fn write_line(output: &mut impl Write, value: &Value) -> Result<(), CliError> {
    let text = serde_json::to_string(value)
        .map_err(|e| CliError::Failed(format!("cannot write a reply: {e}\n")))?;
    output
        .write_all(text.as_bytes())
        .and_then(|()| output.write_all(b"\n"))
        .and_then(|()| output.flush())
        .map_err(|e| CliError::Failed(format!("cannot write a reply: {e}\n")))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn an_inline_screenshot_becomes_an_image_block() {
        let content = content_of(json!({"width": 2, "height": 1, "png_base64": "iVBORw=="}));
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["type"], "text");
        assert!(!content[0]["text"].as_str().unwrap().contains("iVBORw"));
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/png");
        assert_eq!(content[1]["data"], "iVBORw==");

        let plain = content_of(json!({"path": "/tmp/x.png"}));
        assert_eq!(plain.len(), 1);
    }

    #[test]
    fn initialize_names_the_protocol_and_the_server() {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
        let target = Target {
            addr: None,
            token: None,
            connection: None,
        };
        let response = handle(&request, &mut None, &target).unwrap();
        assert_eq!(response["id"], 1);
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert!(response["result"]["capabilities"]["tools"].is_object());
        assert_eq!(response["result"]["serverInfo"]["name"], "guitarscore");
    }

    #[test]
    fn notifications_are_not_answered() {
        let request = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let target = Target {
            addr: None,
            token: None,
            connection: None,
        };
        assert!(handle(&request, &mut None, &target).is_none());
    }

    #[test]
    fn every_tool_is_listed_with_a_schema() {
        let request = json!({"jsonrpc": "2.0", "id": "x", "method": "tools/list"});
        let target = Target {
            addr: None,
            token: None,
            connection: None,
        };
        let response = handle(&request, &mut None, &target).unwrap();
        let tools = response["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 7);
        for tool in tools {
            assert!(tool["name"].as_str().unwrap().starts_with("guitarscore_"));
            assert!(tool["inputSchema"].is_object());
            assert!(!tool["description"].as_str().unwrap().is_empty());
        }
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        for expected in [
            "guitarscore_state",
            "guitarscore_open_song",
            "guitarscore_play",
            "guitarscore_screenshot",
            "guitarscore_render_audio",
            "guitarscore_find_control",
            "guitarscore_click",
            "guitarscore_press_key",
        ] {
            assert!(names.contains(&expected), "{expected} is missing");
        }
    }

    #[test]
    fn tool_names_map_to_the_app_methods() {
        let names = [
            ("guitarscore_info", "app.info"),
            ("guitarscore_state", "app.state"),
            ("guitarscore_issues", "app.issues"),
            ("guitarscore_open_song", "song.open"),
            ("guitarscore_set_cursor", "cursor.set"),
            ("guitarscore_play", "play"),
            ("guitarscore_stop", "stop"),
            ("guitarscore_screenshot", "screenshot"),
            ("guitarscore_render_audio", "audio.render"),
        ];
        for (tool, method) in names {
            let found = tools()
                .into_iter()
                .find(|entry| entry.name == tool)
                .unwrap_or_else(|| panic!("{tool} is missing"));
            assert_eq!(found.method, method);
        }
    }

    #[test]
    fn an_unknown_tool_or_method_is_an_error() {
        let target = Target {
            addr: None,
            token: None,
            connection: None,
        };
        let unknown = json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "guitarscore_nope", "arguments": {}},
        });
        let response = handle(&unknown, &mut None, &target).unwrap();
        assert_eq!(response["error"]["code"], -32602);

        let unknown_method = json!({"jsonrpc": "2.0", "id": 3, "method": "nope"});
        let response = handle(&unknown_method, &mut None, &target).unwrap();
        assert_eq!(response["error"]["code"], -32601);
    }

    #[test]
    fn a_tool_call_without_an_app_says_how_to_start_it() {
        let target = Target {
            addr: Some("127.0.0.1:9"),
            token: Some("0123456789abcdef"),
            connection: None,
        };
        let request = json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {"name": "guitarscore_state", "arguments": {}},
        });
        let response = handle(&request, &mut None, &target).unwrap();
        assert_eq!(response["result"]["isError"], true);
        let text = response["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("connection") || text.contains("reach"),
            "{text}"
        );
    }
}
