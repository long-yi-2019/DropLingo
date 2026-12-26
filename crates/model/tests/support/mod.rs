use serde_json::Value;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

pub struct Request {
    pub headers: String,
    pub body: Value,
}

fn read_request(socket: &TcpStream) -> Request {
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut input = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(input.read_line(&mut headers).unwrap(), 0);
    }
    let size = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .unwrap()
        .1
        .trim()
        .parse::<usize>()
        .unwrap();
    let mut body = vec![0; size];
    input.read_exact(&mut body).unwrap();
    Request {
        headers,
        body: serde_json::from_slice(&body).unwrap(),
    }
}

pub fn http(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Return captured requests when the client finishes, even when no connection was expected.
/// A partial response stays open until the client finishes so it can exercise timeouts.
pub fn serve<T>(responses: &[String], run: impl FnOnce(String) -> T) -> (T, Vec<Request>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/v1/", listener.local_addr().unwrap());
    thread::scope(|scope| {
        let (stop, stopped) = mpsc::channel::<()>();
        let worker = scope.spawn(move || {
            let mut requests = Vec::new();
            let mut waiting = Vec::new();
            while let Err(mpsc::TryRecvError::Empty) = stopped.try_recv() {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let reply = &responses[requests.len()];
                        requests.push(read_request(&socket));
                        socket.write_all(reply.as_bytes()).unwrap();
                        waiting.push(socket);
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(e) => panic!("accept: {e}"),
                }
            }
            requests
        });
        let result = run(url);
        drop(stop);
        (result, worker.join().unwrap())
    })
}
