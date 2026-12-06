//! MCP (Model Context Protocol) server: lets an AI create, edit and paint
//! models in the running Arcana 3D.
//!
//! - The app listens on local HTTP (`http://127.0.0.1:7340/mcp`, "Streamable
//!   HTTP" transport answering in JSON).
//! - `arcana3d mcp` is a stdio bridge for clients that only speak stdio: it
//!   forwards each message to the app and launches the app if it is not open yet.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 7340;
const PROTOCOL: &str = "2025-06-18";

pub fn port() -> u16 {
    std::env::var("ARCANA_MCP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT)
}

pub fn url() -> String {
    format!("http://127.0.0.1:{}/mcp", port())
}

/// Result of a tool.
pub struct ToolOut {
    pub text: String,
    pub image_png: Option<Vec<u8>>,
    pub error: bool,
}

impl ToolOut {
    pub fn ok(text: impl Into<String>) -> ToolOut {
        ToolOut { text: text.into(), image_png: None, error: false }
    }
    pub fn err(text: impl Into<String>) -> ToolOut {
        ToolOut { text: text.into(), image_png: None, error: true }
    }
}

/// Tool request sent from the server thread to the interface.
pub struct Job {
    pub tool: String,
    pub args: Value,
    pub reply: Sender<ToolOut>,
}

/// Server running inside the app.
pub struct Server {
    pub jobs: Receiver<Job>,
    pub error: Option<String>,
}

const INSTRUCTIONS: &str = "Arcana 3D is a low-poly 3D editor with pixel-art textures. \
Coordinates: Y up, 1 unit = 1 block; the default grid step is 1/4. Each face has its \
own rectangle in the texture, with a fixed density of pixels per unit (default 16 px). \
Suggested flow: get_scene -> add_shape/create_mesh -> transform/extrude/boolean/join -> \
paint_faces (base color with shading) -> face_info + paint_pixels (pixel-art details) -> \
screenshot to check. Faces can be chosen by side (top, bottom, left, right, \
front, back, all) or by index. Objects are referenced by name or by index. \
Everything can be undone with undo, and the user sees the changes live.";

fn faces_schema() -> Value {
    json!({
        "description": "Faces: \"all\", a side (\"top\", \"bottom\", \"left\", \"right\", \"front\", \"back\"), an index, or a list mixing sides and indices.",
        "anyOf": [{"type": "string"}, {"type": "integer"}, {"type": "array", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}}]
    })
}

fn object_schema() -> Value {
    json!({"description": "Object name or index.", "anyOf": [{"type": "string"}, {"type": "integer"}]})
}

fn vec3_schema(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": desc})
}

pub fn tool_list() -> Value {
    let color = json!({"type": "string", "description": "Hex color, e.g. \"#c0392b\"."});
    let tools = vec![
        json!({"name": "get_scene", "description": "Lists the scene objects (index, name, faces, vertices, bounding box), the texture size and the pixel density.", "inputSchema": {"type": "object", "properties": {}}}),
        json!({"name": "new_scene", "description": "Starts an empty scene (can be undone with undo).", "inputSchema": {"type": "object", "properties": {}}}),
        json!({"name": "add_shape", "description": "Adds a basic shape. Without position, it rests on the ground at the origin.", "inputSchema": {"type": "object", "properties": {
            "shape": {"type": "string", "enum": ["cube", "plane", "wedge", "pyramid", "cylinder", "cone", "sphere", "torus", "stairs"]},
            "size": vec3_schema("Size in X, Y and Z (default 1,1,1)."),
            "position": vec3_schema("Center of the bounding box."),
            "rotation": vec3_schema("Rotation in degrees around X, Y and Z."),
            "sides": {"type": "integer", "description": "Sides (cylinder, cone, sphere, torus) or steps (stairs). Default 8."},
            "name": {"type": "string"},
            "color": color
        }, "required": ["shape"]}}),
        json!({"name": "create_mesh", "description": "Creates an object from vertices and faces (convex polygons, corners counter-clockwise as seen from outside).", "inputSchema": {"type": "object", "properties": {
            "name": {"type": "string"},
            "vertices": {"type": "array", "items": vec3_schema("x, y, z")},
            "faces": {"type": "array", "items": {"type": "array", "items": {"type": "integer"}, "minItems": 3}},
            "color": color
        }, "required": ["vertices", "faces"]}}),
        json!({"name": "transform", "description": "Moves, rotates and/or scales an object around its center. When scaling, the texture pixel size is kept.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(),
            "move": vec3_schema("Offset."),
            "rotate": vec3_schema("Degrees around X, Y and Z."),
            "scale": vec3_schema("Factor in X, Y and Z."),
            "position": vec3_schema("Moves the center of the bounding box to this point.")
        }, "required": ["object"]}}),
        json!({"name": "extrude", "description": "Extrudes faces outward along the average normal; scale narrows (<1) or widens (>1) the tip. Returns the indices of the new tip faces.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(),
            "distance": {"type": "number", "description": "Default 0.5."},
            "scale": {"type": "number", "description": "Tip scale. Default 1."}
        }, "required": ["object", "faces"]}}),
        json!({"name": "mesh_op", "description": "Mesh operations on faces: inset, subdivide, triangulate, flip (invert normals), delete, auto_uv (redo the UV), optimize (reduce faces keeping the shape and the painting).", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(),
            "op": {"type": "string", "enum": ["inset", "subdivide", "triangulate", "flip", "delete", "auto_uv", "optimize"]},
            "amount": {"type": "number", "description": "For inset: fraction 0.05 to 0.95 (default 0.25)."}
        }, "required": ["object", "op"]}}),
        json!({"name": "boolean", "description": "Boolean between two solid objects; the result goes into object a and b is removed.", "inputSchema": {"type": "object", "properties": {
            "a": object_schema(), "b": object_schema(),
            "op": {"type": "string", "enum": ["union", "subtract", "intersect"]}
        }, "required": ["a", "b", "op"]}}),
        json!({"name": "join", "description": "Joins objects into one (the first in the list stays): merges solids, welds seams and reduces faces without losing the painting.", "inputSchema": {"type": "object", "properties": {
            "objects": {"type": "array", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}, "minItems": 2}
        }, "required": ["objects"]}}),
        json!({"name": "mirror_copy", "description": "Creates the other half of the object mirrored across the plane through the origin on the given axis and welds the two.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "axis": {"type": "string", "enum": ["x", "y", "z"]}
        }, "required": ["object", "axis"]}}),
        json!({"name": "object_op", "description": "duplicate (with optional move), delete, rename (with name), show, hide.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(),
            "op": {"type": "string", "enum": ["duplicate", "delete", "rename", "show", "hide"]},
            "name": {"type": "string"},
            "move": vec3_schema("Offset of the copy.")
        }, "required": ["object", "op"]}}),
        json!({"name": "face_info", "description": "Lists the faces of an object: index, side, normal, center and pixel size of the texture area (for use with paint_pixels).", "inputSchema": {"type": "object", "properties": {"object": object_schema()}, "required": ["object"]}}),
        json!({"name": "paint_faces", "description": "Paints whole faces with a color. With shading (default true), each face gets slight shading according to its direction.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(), "color": color,
            "shading": {"type": "boolean"}
        }, "required": ["object", "color"]}}),
        json!({"name": "paint_pixels", "description": "Draws pixel art on the texture of faces. rows is a text grid (row 0 = top of the face seen from outside); each character is looked up in palette, and characters not in it (e.g. '.') are left as they are. Without fit, 1 character = 1 pixel starting at x,y; with fit, the grid is stretched to cover the whole face.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(),
            "rows": {"type": "array", "items": {"type": "string"}},
            "palette": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Character -> hex color, e.g. {\"#\": \"#5a3a22\", \"o\": \"#f5d76e\"}."},
            "x": {"type": "integer"}, "y": {"type": "integer"},
            "fit": {"type": "boolean"}
        }, "required": ["object", "faces", "rows", "palette"]}}),
        json!({"name": "screenshot", "description": "Returns a PNG image of the 3D viewport. view picks the angle; frame fits everything in view (default true).", "inputSchema": {"type": "object", "properties": {
            "view": {"type": "string", "enum": ["current", "iso", "front", "back", "left", "right", "top", "bottom"]},
            "yaw": {"type": "number", "description": "Degrees (overrides view)."},
            "pitch": {"type": "number", "description": "Degrees."},
            "distance": {"type": "number"},
            "frame": {"type": "boolean"},
            "object": object_schema(),
            "wireframe": {"type": "boolean"}
        }}}),
        json!({"name": "settings", "description": "Sets the pixels-per-unit density (ppu) used for new faces and/or the pixel-size lock when scaling.", "inputSchema": {"type": "object", "properties": {
            "ppu": {"type": "integer", "minimum": 1, "maximum": 128},
            "lock_texel": {"type": "boolean"}
        }}}),
        json!({"name": "history", "description": "Undoes or redoes the last change.", "inputSchema": {"type": "object", "properties": {"op": {"type": "string", "enum": ["undo", "redo"]}}, "required": ["op"]}}),
        json!({"name": "file", "description": "save (.a3d), open (.a3d), export (.obj also writes .mtl and .png; .glb). Absolute paths.", "inputSchema": {"type": "object", "properties": {
            "op": {"type": "string", "enum": ["save", "open", "export"]},
            "path": {"type": "string"}
        }, "required": ["op", "path"]}}),
    ];
    json!({ "tools": tools })
}

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: &Value, code: i64, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})
}

/// Handles a JSON-RPC message. `call` runs a tool. Notifications return None.
pub fn handle(msg: &Value, call: &dyn Fn(&str, &Value) -> ToolOut) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let id = match id {
        Some(id) if !id.is_null() => id,
        _ => return None, // notification (e.g. notifications/initialized) or response
    };
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    Some(match method {
        "initialize" => {
            let version = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or(PROTOCOL).to_string();
            rpc_result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "arcana3d", "title": "Arcana 3D", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS
                }),
            )
        }
        "ping" => rpc_result(&id, json!({})),
        "tools/list" => rpc_result(&id, tool_list()),
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let out = call(name, &args);
            let mut content = vec![json!({"type": "text", "text": out.text})];
            if let Some(png) = out.image_png {
                use base64::Engine;
                content.push(json!({"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(png), "mimeType": "image/png"}));
            }
            rpc_result(&id, json!({"content": content, "isError": out.error}))
        }
        "resources/list" => rpc_result(&id, json!({"resources": []})),
        "prompts/list" => rpc_result(&id, json!({"prompts": []})),
        _ => rpc_error(&id, -32601, "unknown method"),
    })
}

// ------------------------------------------------------------------ HTTP

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(30))).ok();
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).ok()?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    let len: usize = headers.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    if len > 32 * 1024 * 1024 {
        return None;
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).ok()?;
    Some(Request { method, path, headers, body })
}

fn respond(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", body.len());
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

/// Only accepts requests without Origin or from the local machine (stops
/// malicious websites in the browser from sending commands to the app).
fn origin_ok(req: &Request) -> bool {
    match req.headers.iter().find(|(k, _)| k == "origin") {
        None => true,
        Some((_, o)) => {
            let o = o.to_ascii_lowercase();
            ["http://localhost", "http://127.0.0.1", "https://localhost", "https://127.0.0.1"].iter().any(|p| o == *p || o.starts_with(&format!("{p}:")))
        }
    }
}

fn serve_conn(mut stream: TcpStream, jobs: Sender<Job>, wake: eframe::egui::Context) {
    let Some(req) = read_request(&mut stream) else { return };
    if !origin_ok(&req) {
        return respond(&mut stream, "403 Forbidden", "text/plain", b"origin refused");
    }
    let path = req.path.split('?').next().unwrap_or("");
    match (req.method.as_str(), path) {
        ("POST", "/mcp") | ("POST", "/") => {}
        ("GET", "/mcp") => return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"use POST"),
        ("DELETE", "/mcp") => return respond(&mut stream, "200 OK", "text/plain", b""),
        ("GET", "/") => return respond(&mut stream, "200 OK", "text/plain; charset=utf-8", format!("Arcana 3D — MCP server at {}\n", url()).as_bytes()),
        _ => return respond(&mut stream, "404 Not Found", "text/plain", b"nothing here"),
    }
    let msg: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(_) => {
            let e = rpc_error(&Value::Null, -32700, "invalid JSON");
            return respond(&mut stream, "400 Bad Request", "application/json", e.to_string().as_bytes());
        }
    };
    let call = |tool: &str, args: &Value| -> ToolOut {
        let (tx, rx) = mpsc::channel();
        if jobs.send(Job { tool: tool.to_string(), args: args.clone(), reply: tx }).is_err() {
            return ToolOut::err("Arcana 3D is closing");
        }
        wake.request_repaint();
        rx.recv_timeout(Duration::from_secs(120)).unwrap_or_else(|_| ToolOut::err("Arcana 3D did not respond in time (is the window minimized?)"))
    };
    let replies: Vec<Value> = match &msg {
        Value::Array(list) => list.iter().filter_map(|m| handle(m, &call)).collect(),
        m => handle(m, &call).into_iter().collect(),
    };
    if replies.is_empty() {
        return respond(&mut stream, "202 Accepted", "application/json", b"");
    }
    let body = if msg.is_array() { Value::Array(replies) } else { replies.into_iter().next().unwrap() };
    respond(&mut stream, "200 OK", "application/json", body.to_string().as_bytes());
}

impl Server {
    pub fn start(wake: eframe::egui::Context) -> Server {
        let (tx, rx) = mpsc::channel();
        let error = match TcpListener::bind(("127.0.0.1", port())) {
            Ok(listener) => {
                std::thread::spawn(move || {
                    for stream in listener.incoming().flatten() {
                        let (tx, wake) = (tx.clone(), wake.clone());
                        std::thread::spawn(move || serve_conn(stream, tx, wake));
                    }
                });
                None
            }
            Err(e) => Some(trf!("port {} is busy ({e}) — is another Arcana 3D already serving the AI?", "porta {} ocupada ({e}) — outro Arcana 3D já está servindo a IA?", port())),
        };
        Server { jobs: rx, error }
    }
}

// ------------------------------------------------------------------ stdio bridge

fn post(body: &str) -> std::io::Result<(u16, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port()))?;
    s.set_read_timeout(Some(Duration::from_secs(150)))?;
    let req = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(req.as_bytes())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    Ok((status, body.to_string()))
}

fn launch_app() {
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        // Detach the app so it keeps running when the AI client stops the bridge.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        }
        let _ = cmd.spawn();
    }
}

/// `arcana3d mcp`: reads JSON-RPC (one message per line) from stdin and forwards it to the app.
pub fn run_stdio() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut launched = false;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        // No app needed: the handshake and the tool list are answered right here.
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let reply = if method != "tools/call" {
            handle(&msg, &|_, _| ToolOut::err("unavailable"))
        } else {
            let mut result = post(&line);
            if result.is_err() {
                if !launched {
                    launch_app();
                    launched = true;
                }
                for _ in 0..60 {
                    std::thread::sleep(Duration::from_millis(500));
                    result = post(&line);
                    if result.is_ok() {
                        break;
                    }
                }
            }
            match result {
                Ok((_, body)) if !body.trim().is_empty() => serde_json::from_str(&body).ok(),
                Ok(_) => None,
                Err(e) => msg.get("id").map(|id| {
                    rpc_result(id, json!({"content": [{"type": "text", "text": format!("Could not reach Arcana 3D at {}: {e}", url())}], "isError": true}))
                }),
            }
        };
        if let Some(r) = reply {
            let _ = writeln!(stdout, "{r}");
            let _ = stdout.flush();
        }
    }
}
