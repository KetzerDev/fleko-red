//! Lo único de Fleko que abre una conexión. Sin cookies, sin seguir redirecciones y sin decir quién
//! pregunta: la petición lleva «Fleko» como programa, sin versión ni sistema.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::time::Duration;

use ureq::{Agent, Error, Proxy, Timeout};

const TIMEOUT: Duration = Duration::from_secs(15);
/// Aquí solo llegan una versión o un código.
const ANSWER_MAX: u64 = 4096;
/// Un parche, con una conexión lenta.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(1800);
/// Entre trozo y trozo de 64 KB: como mucho 1,5 MB por segundo, para no molestar a quien juega.
const BREATH: Duration = Duration::from_millis(40);

#[derive(Debug)]
pub struct Failed {
    /// Se cortó después de empezar a enviar: puede que el servidor lo tenga.
    pub may_have_arrived: bool,
}

pub fn get(site: &str, path: &str) -> Result<String, Failed> {
    answer(agent(site).get(format!("{site}{path}")).call())
}

pub fn post(site: &str, path: &str, json: &str) -> Result<String, Failed> {
    answer(
        agent(site)
            .post(format!("{site}{path}"))
            .header("Content-Type", "application/json")
            .send(json),
    )
}

/// Baja a `file` un archivo de `size` bytes justos. Se corta en cuanto `stop` lo diga.
pub fn download(
    site: &str,
    path: &str,
    size: u64,
    file: &mut File,
    stop: &dyn Fn() -> bool,
) -> Result<(), Failed> {
    let cut = Failed {
        may_have_arrived: false,
    };
    let failed = |_| Failed {
        may_have_arrived: false,
    };
    let mut response = agent(site)
        .get(format!("{site}{path}"))
        .config()
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .timeout_connect(Some(TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        .build()
        .call()
        .and_then(only_success)
        .map_err(|error| Failed {
            may_have_arrived: may_have_arrived(&error),
        })?;
    // Un byte de más ya sobra: así se nota sin bajar el resto.
    let mut body = response.body_mut().as_reader().take(size + 1);
    let mut chunk = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let n = body.read(&mut chunk).map_err(failed)?;
        if n == 0 {
            break;
        }
        file.write_all(&chunk[..n]).map_err(failed)?;
        total += n as u64;
        if stop() {
            return Err(cut);
        }
        std::thread::sleep(BREATH);
    }
    if total != size {
        return Err(cut);
    }
    file.sync_all().map_err(failed)
}

/// Una redirección tampoco vale: solo se habla con quien se ha pedido.
fn only_success(
    response: ureq::http::Response<ureq::Body>,
) -> Result<ureq::http::Response<ureq::Body>, Error> {
    match response.status() {
        status if status.is_success() => Ok(response),
        status => Err(Error::StatusCode(status.as_u16())),
    }
}

fn agent(site: &str) -> Agent {
    let real = site.starts_with("https://");
    Agent::config_builder()
        // Sin cifrar, solo el servidor de pruebas de este equipo.
        .https_only(real)
        // Y sin el proxy del entorno (`HTTP_PROXY`…): lo que va a este equipo no sale de él. Con el
        // sitio de verdad el proxy solo ve «fleko.dev»: lo demás va cifrado hasta allí.
        .proxy(if real { Proxy::try_from_env() } else { None })
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .user_agent("Fleko")
        .build()
        .new_agent()
}

fn answer(response: Result<ureq::http::Response<ureq::Body>, Error>) -> Result<String, Failed> {
    response
        .and_then(only_success)
        .and_then(|mut r| {
            r.body_mut()
                .with_config()
                .limit(ANSWER_MAX)
                .read_to_string()
        })
        .map_err(|error| Failed {
            may_have_arrived: may_have_arrived(&error),
        })
}

fn may_have_arrived(error: &Error) -> bool {
    match error {
        Error::Timeout(when) => !matches!(when, Timeout::Resolve | Timeout::Connect),
        Error::Io(e) => matches!(
            e.kind(),
            ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::UnexpectedEof
                | ErrorKind::TimedOut
                | ErrorKind::WouldBlock
        ),
        Error::Protocol(_) | Error::BodyExceedsLimit(_) => true,
        _ => false,
    }
}

/// Un servidor de este equipo que apunta lo que recibe.
#[cfg(test)]
pub mod test_server {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    pub struct Server {
        pub site: String,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        /// Contesta siempre lo mismo. Con `status` 0 corta sin contestar.
        pub fn start(status: u16, body: &'static str) -> Self {
            Server::start_with(status, vec![("", body.to_owned())])
        }

        /// Contesta con el primero cuya ruta empiece así.
        pub fn start_with(status: u16, files: Vec<(&'static str, String)>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let site = format!("http://{}", listener.local_addr().unwrap());
            let seen = Arc::new(Mutex::new(Vec::new()));
            let log = seen.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut request = String::new();
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                            length = n.trim().parse().unwrap();
                        }
                        request.push_str(&line);
                    }
                    let mut content = vec![0; length];
                    reader.read_exact(&mut content).unwrap();
                    request.push_str(&format!("\r\n{}", String::from_utf8(content).unwrap()));
                    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                    log.lock().unwrap().push(request);
                    let body = files
                        .iter()
                        .find(|(start, _)| path.starts_with(start))
                        .map_or("", |(_, body)| body);
                    if status != 0 {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    }
                }
            });
            Server { site, seen }
        }

        pub fn requests(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_server::Server;
    use super::*;

    #[test]
    fn a_request_says_nothing_about_who_asks() {
        let server = Server::start(200, "vale");
        assert_eq!(get(&server.site, "/version.json").unwrap(), "vale");
        assert_eq!(post(&server.site, "/api/recuento", "{}").unwrap(), "vale");
        let requests = server.requests();
        for request in &requests {
            let headers: Vec<String> = request
                .lines()
                .skip(1)
                .take_while(|l| !l.is_empty())
                .map(|l| l.split(':').next().unwrap_or_default().to_lowercase())
                .collect();
            for name in &headers {
                assert!(
                    [
                        "host",
                        "user-agent",
                        "accept",
                        "content-type",
                        "content-length"
                    ]
                    .contains(&name.as_str()),
                    "cabecera de más: {request}"
                );
            }
            assert!(
                request.to_lowercase().contains("user-agent: fleko\r\n"),
                "{request}"
            );
        }
        assert!(requests[1].ends_with("\r\n{}"));
    }

    #[test]
    fn a_redirect_is_not_followed_and_a_long_answer_is_not_read() {
        let server = Server::start(302, "");
        assert!(get(&server.site, "/version.json").is_err());
        assert_eq!(server.requests().len(), 1);
        let long: &'static str = Box::leak("x".repeat(5000).into_boxed_str());
        assert!(get(&Server::start(200, long).site, "/").is_err());
    }

    #[test]
    fn a_closed_door_is_not_a_delivery() {
        // Un puerto que se acaba de soltar: nadie escucha.
        let free = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let failed = post(&format!("http://{free}"), "/", "{}").unwrap_err();
        assert!(!failed.may_have_arrived);
    }

    #[test]
    fn the_real_site_only_speaks_https() {
        assert!(agent("https://fleko.dev").config().https_only());
        assert!(!agent("http://127.0.0.1:1").config().https_only());
    }

    #[test]
    fn what_goes_to_this_pc_never_goes_through_a_proxy() {
        assert!(agent("http://127.0.0.1:1").config().proxy().is_none());
    }
}
