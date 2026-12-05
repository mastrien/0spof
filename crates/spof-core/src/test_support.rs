//! Apoio compartilhado pelos testes do crate (só compila em `cfg(test)`).

/// Moodle falso em `127.0.0.1`: responde HTML fixo por caminho e registra cada caminho pedido.
/// `routes` mapeia caminho+query exatos → corpo HTML; o resto recebe 404.
pub(crate) struct FakeMoodle {
    pub base_url: String,
    pub hits: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    routes: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
}

impl FakeMoodle {
    pub fn start(routes: Vec<(String, String)>) -> Self {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let hits_srv = hits.clone();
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
                let body = routes_srv
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(route, _)| path == *route)
                    .map(|(_, body)| body.clone());
                let (status, body) = match body {
                    Some(b) => ("200 OK", b),
                    None => ("404 Not Found", String::new()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
        let mut routes = self.routes.lock().unwrap();
        routes.retain(|(p, _)| p != path);
        routes.push((path.to_string(), body));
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
