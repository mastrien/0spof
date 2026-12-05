//! Apoio compartilhado pelos testes do crate (só compila em `cfg(test)`).

/// Moodle falso em `127.0.0.1`: responde HTML fixo por caminho e registra cada caminho pedido.
/// `routes` mapeia caminho+query exatos → corpo HTML (status 200); o resto recebe 404 com uma
/// página de erro em HTML, como o Moodle real. `set_route_status` responde outro status.
pub(crate) struct FakeMoodle {
    pub base_url: String,
    pub hits: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    routes: std::sync::Arc<std::sync::Mutex<Vec<(String, u16, String)>>>,
}

impl FakeMoodle {
    pub fn start(routes: Vec<(String, String)>) -> Self {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let hits_srv = hits.clone();
        let routes: Vec<(String, u16, String)> =
            routes.into_iter().map(|(p, b)| (p, 200, b)).collect();
        let routes = std::sync::Arc::new(std::sync::Mutex::new(routes));
        let routes_srv = routes.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    continue;
                }
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let path = request_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_string();
                hits_srv.lock().unwrap().push(path.clone());
                let found = routes_srv
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(route, _, _)| path == *route)
                    .map(|(_, status, body)| (*status, body.clone()));
                let (status, body) = found.unwrap_or_else(|| {
                    (
                        404,
                        "<html><body><h1>Página não encontrada</h1></body></html>".to_string(),
                    )
                });
                // 3xx: o corpo da rota é o destino (`Location`)
                let (status_line, location, body) = match status {
                    200 => ("200 OK".to_string(), String::new(), body),
                    300..=399 => (
                        format!("{status} Redirect"),
                        format!("Location: {body}\r\n"),
                        String::new(),
                    ),
                    other => (format!("{other} Erro"), String::new(), body),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status_line}\r\n{location}Content-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self {
            base_url,
            hits,
            routes,
        }
    }

    /// Cria ou troca a resposta de um caminho (para simular o Moodle mudando entre syncs).
    pub fn set_route(&self, path: &str, body: String) {
        self.set_route_status(path, 200, body);
    }

    pub fn set_route_status(&self, path: &str, status: u16, body: String) {
        let mut routes = self.routes.lock().unwrap();
        routes.retain(|(p, _, _)| p != path);
        routes.push((path.to_string(), status, body));
    }

    pub fn clear_hits(&self) {
        self.hits.lock().unwrap().clear();
    }

    pub fn hit(&self, path: &str) -> bool {
        self.hits.lock().unwrap().iter().any(|h| h == path)
    }
}

/// Painel (`/my/courses.php`) com um cartão por disciplina.
pub(crate) fn dashboard_with(base: &str, ids: &[i64]) -> String {
    let cards: String = ids
        .iter()
        .map(|id| {
            format!(
                r#"<div class="dashboard-card"><a href="{base}/course/view.php?id={id}" class="coursename">Disciplina {id}</a></div>"#
            )
        })
        .collect();
    format!("<html>{cards}</html>")
}
