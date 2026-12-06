//! Servidor MCP (Model Context Protocol): deixa uma IA criar, editar e pintar
//! modelos no Arcana 3D aberto.
//!
//! - O app escuta em HTTP local (`http://127.0.0.1:7340/mcp`, transporte
//!   "Streamable HTTP" respondendo em JSON).
//! - `arcana3d mcp` é uma ponte stdio para clientes que só falam stdio: repassa
//!   cada mensagem para o app e abre o app se ele ainda não estiver aberto.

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

/// Resultado de uma ferramenta.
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

/// Pedido de ferramenta enviado da thread do servidor para a interface.
pub struct Job {
    pub tool: String,
    pub args: Value,
    pub reply: Sender<ToolOut>,
}

/// Servidor rodando dentro do app.
pub struct Server {
    pub jobs: Receiver<Job>,
    pub error: Option<String>,
}

const INSTRUCTIONS: &str = "Arcana 3D é um editor 3D low poly com textura em pixel art. \
Coordenadas: Y para cima, 1 unidade = 1 bloco; a grade padrão é de 1/4. Cada face tem seu \
próprio retângulo na textura, com densidade fixa de pixels por unidade (padrão 16 px). \
Fluxo sugerido: get_scene -> add_shape/create_mesh -> transform/extrude/boolean/join -> \
paint_faces (cor base com sombreado) -> face_info + paint_pixels (detalhes em pixel art) -> \
screenshot para conferir. Faces podem ser escolhidas por lado (top, bottom, left, right, \
front, back, all) ou por índice. Objetos são referenciados pelo nome ou pelo índice. \
Tudo pode ser desfeito com undo, e o usuário vê as mudanças ao vivo.";

fn faces_schema() -> Value {
    json!({
        "description": "Faces: \"all\", um lado (\"top\", \"bottom\", \"left\", \"right\", \"front\", \"back\"), um índice, ou uma lista misturando lados e índices.",
        "anyOf": [{"type": "string"}, {"type": "integer"}, {"type": "array", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}}]
    })
}

fn object_schema() -> Value {
    json!({"description": "Nome ou índice do objeto.", "anyOf": [{"type": "string"}, {"type": "integer"}]})
}

fn vec3_schema(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": desc})
}

pub fn tool_list() -> Value {
    let color = json!({"type": "string", "description": "Cor em hexadecimal, ex.: \"#c0392b\"."});
    let tools = vec![
        json!({"name": "get_scene", "description": "Lista os objetos da cena (índice, nome, faces, vértices, caixa envolvente), o tamanho da textura e a densidade de pixels.", "inputSchema": {"type": "object", "properties": {}}}),
        json!({"name": "new_scene", "description": "Começa uma cena vazia (pode ser desfeito com undo).", "inputSchema": {"type": "object", "properties": {}}}),
        json!({"name": "add_shape", "description": "Adiciona uma forma básica. Sem position, fica apoiada no chão na origem.", "inputSchema": {"type": "object", "properties": {
            "shape": {"type": "string", "enum": ["cube", "plane", "wedge", "pyramid", "cylinder", "cone", "sphere", "torus", "stairs"]},
            "size": vec3_schema("Tamanho em X, Y e Z (padrão 1,1,1)."),
            "position": vec3_schema("Centro da caixa envolvente."),
            "rotation": vec3_schema("Rotação em graus em X, Y e Z."),
            "sides": {"type": "integer", "description": "Lados (cilindro, cone, esfera, toro) ou degraus (escada). Padrão 8."},
            "name": {"type": "string"},
            "color": color
        }, "required": ["shape"]}}),
        json!({"name": "create_mesh", "description": "Cria um objeto a partir de vértices e faces (polígonos convexos, cantos em sentido anti-horário vistos de fora).", "inputSchema": {"type": "object", "properties": {
            "name": {"type": "string"},
            "vertices": {"type": "array", "items": vec3_schema("x, y, z")},
            "faces": {"type": "array", "items": {"type": "array", "items": {"type": "integer"}, "minItems": 3}},
            "color": color
        }, "required": ["vertices", "faces"]}}),
        json!({"name": "transform", "description": "Move, gira e/ou escala um objeto em torno do centro dele. Ao escalar, o tamanho do pixel da textura é mantido.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(),
            "move": vec3_schema("Deslocamento."),
            "rotate": vec3_schema("Graus em X, Y e Z."),
            "scale": vec3_schema("Fator em X, Y e Z."),
            "position": vec3_schema("Leva o centro da caixa envolvente para este ponto.")
        }, "required": ["object"]}}),
        json!({"name": "extrude", "description": "Extruda faces para fora pela normal média; scale afina (<1) ou alarga (>1) a ponta. Devolve os índices das faces novas da ponta.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(),
            "distance": {"type": "number", "description": "Padrão 0.5."},
            "scale": {"type": "number", "description": "Escala da ponta. Padrão 1."}
        }, "required": ["object", "faces"]}}),
        json!({"name": "mesh_op", "description": "Operações de malha em faces: inset, subdivide, triangulate, flip (inverter normais), delete, auto_uv (refaz a UV), optimize (reduz faces mantendo a forma e a pintura).", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(),
            "op": {"type": "string", "enum": ["inset", "subdivide", "triangulate", "flip", "delete", "auto_uv", "optimize"]},
            "amount": {"type": "number", "description": "Para inset: fração 0.05 a 0.95 (padrão 0.25)."}
        }, "required": ["object", "op"]}}),
        json!({"name": "boolean", "description": "Booleana entre dois objetos sólidos; o resultado fica no objeto a e o b é removido.", "inputSchema": {"type": "object", "properties": {
            "a": object_schema(), "b": object_schema(),
            "op": {"type": "string", "enum": ["union", "subtract", "intersect"]}
        }, "required": ["a", "b", "op"]}}),
        json!({"name": "join", "description": "Une objetos em um só (o primeiro da lista fica): funde sólidos, solda emendas e reduz faces sem perder a pintura.", "inputSchema": {"type": "object", "properties": {
            "objects": {"type": "array", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}, "minItems": 2}
        }, "required": ["objects"]}}),
        json!({"name": "mirror_copy", "description": "Cria a outra metade do objeto espelhada pelo plano que passa pela origem no eixo dado e solda as duas.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "axis": {"type": "string", "enum": ["x", "y", "z"]}
        }, "required": ["object", "axis"]}}),
        json!({"name": "object_op", "description": "duplicate (com move opcional), delete, rename (com name), show, hide.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(),
            "op": {"type": "string", "enum": ["duplicate", "delete", "rename", "show", "hide"]},
            "name": {"type": "string"},
            "move": vec3_schema("Deslocamento da cópia.")
        }, "required": ["object", "op"]}}),
        json!({"name": "face_info", "description": "Lista as faces de um objeto: índice, lado, normal, centro e tamanho em pixels da área de textura (para usar com paint_pixels).", "inputSchema": {"type": "object", "properties": {"object": object_schema()}, "required": ["object"]}}),
        json!({"name": "paint_faces", "description": "Pinta faces inteiras com uma cor. Com shading (padrão true), cada face recebe um leve sombreado conforme a direção.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(), "color": color,
            "shading": {"type": "boolean"}
        }, "required": ["object", "color"]}}),
        json!({"name": "paint_pixels", "description": "Desenha pixel art na textura de faces. rows é uma grade de texto (linha 0 = topo da face vista de fora); cada caractere é procurado em palette e caracteres fora dela (ex.: '.') ficam como estão. Sem fit, 1 caractere = 1 pixel a partir de x,y; com fit, a grade é esticada para cobrir a face toda.", "inputSchema": {"type": "object", "properties": {
            "object": object_schema(), "faces": faces_schema(),
            "rows": {"type": "array", "items": {"type": "string"}},
            "palette": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Caractere -> cor hex, ex.: {\"#\": \"#5a3a22\", \"o\": \"#f5d76e\"}."},
            "x": {"type": "integer"}, "y": {"type": "integer"},
            "fit": {"type": "boolean"}
        }, "required": ["object", "faces", "rows", "palette"]}}),
        json!({"name": "screenshot", "description": "Devolve uma imagem PNG do viewport 3D. view escolhe o ângulo; frame enquadra tudo (padrão true).", "inputSchema": {"type": "object", "properties": {
            "view": {"type": "string", "enum": ["current", "iso", "front", "back", "left", "right", "top", "bottom"]},
            "yaw": {"type": "number", "description": "Graus (sobrepõe view)."},
            "pitch": {"type": "number", "description": "Graus."},
            "distance": {"type": "number"},
            "frame": {"type": "boolean"},
            "object": object_schema(),
            "wireframe": {"type": "boolean"}
        }}}),
        json!({"name": "settings", "description": "Ajusta a densidade de pixels por unidade (ppu) usada nas faces novas e/ou a trava do tamanho do pixel ao escalar.", "inputSchema": {"type": "object", "properties": {
            "ppu": {"type": "integer", "minimum": 1, "maximum": 128},
            "lock_texel": {"type": "boolean"}
        }}}),
        json!({"name": "history", "description": "Desfaz ou refaz a última alteração.", "inputSchema": {"type": "object", "properties": {"op": {"type": "string", "enum": ["undo", "redo"]}}, "required": ["op"]}}),
        json!({"name": "file", "description": "save (.a3d), open (.a3d), export (.obj gera também .mtl e .png; .glb). Caminhos absolutos.", "inputSchema": {"type": "object", "properties": {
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

/// Trata uma mensagem JSON-RPC. `call` executa uma ferramenta. Notificações devolvem None.
pub fn handle(msg: &Value, call: &dyn Fn(&str, &Value) -> ToolOut) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let id = match id {
        Some(id) if !id.is_null() => id,
        _ => return None, // notificação (ex.: notifications/initialized) ou resposta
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
        _ => rpc_error(&id, -32601, "método desconhecido"),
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

/// Só aceita pedidos sem Origin ou vindos da própria máquina (evita sites
/// maliciosos no navegador mandando comandos para o app).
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
        return respond(&mut stream, "403 Forbidden", "text/plain", b"origem recusada");
    }
    let path = req.path.split('?').next().unwrap_or("");
    match (req.method.as_str(), path) {
        ("POST", "/mcp") | ("POST", "/") => {}
        ("GET", "/mcp") => return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"use POST"),
        ("DELETE", "/mcp") => return respond(&mut stream, "200 OK", "text/plain", b""),
        ("GET", "/") => return respond(&mut stream, "200 OK", "text/plain; charset=utf-8", format!("Arcana 3D — servidor MCP em {}\n", url()).as_bytes()),
        _ => return respond(&mut stream, "404 Not Found", "text/plain", b"nada aqui"),
    }
    let msg: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(_) => {
            let e = rpc_error(&Value::Null, -32700, "JSON inválido");
            return respond(&mut stream, "400 Bad Request", "application/json", e.to_string().as_bytes());
        }
    };
    let call = |tool: &str, args: &Value| -> ToolOut {
        let (tx, rx) = mpsc::channel();
        if jobs.send(Job { tool: tool.to_string(), args: args.clone(), reply: tx }).is_err() {
            return ToolOut::err("o Arcana 3D está fechando");
        }
        wake.request_repaint();
        rx.recv_timeout(Duration::from_secs(120)).unwrap_or_else(|_| ToolOut::err("o Arcana 3D não respondeu a tempo (a janela está minimizada?)"))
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
            Err(e) => Some(format!("porta {} ocupada ({e}) — outro Arcana 3D já está servindo a IA?", port())),
        };
        Server { jobs: rx, error }
    }
}

// ------------------------------------------------------------------ ponte stdio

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
        use std::os::unix::process::CommandExt;
        let _ = std::process::Command::new(exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn();
    }
}

/// `arcana3d mcp`: lê JSON-RPC (uma mensagem por linha) no stdin e repassa ao app.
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
        // Sem precisar do app: handshake e lista de ferramentas respondidos aqui mesmo.
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let reply = if method != "tools/call" {
            handle(&msg, &|_, _| ToolOut::err("indisponível"))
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
                    rpc_result(id, json!({"content": [{"type": "text", "text": format!("Não consegui falar com o Arcana 3D em {}: {e}", url())}], "isError": true}))
                }),
            }
        };
        if let Some(r) = reply {
            let _ = writeln!(stdout, "{r}");
            let _ = stdout.flush();
        }
    }
}
