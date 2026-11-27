//! Minimal loopback upstream used by `scripts/test-all.sh`.
//!
//! It is deliberately tiny and dependency-free: it accepts a fixed number of
//! HTTP/1.1 requests, writes the received headers and body to disk, and answers
//! with a small JSON response. The e2e script uses those captures to prove that
//! `tokpress serve` compressed a tool result, forwarded credentials untouched,
//! and passed an invalid body through byte for byte.
//!
//! Run it only from tests and scripts; it is not part of the release binary.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Args {
    port_file: PathBuf,
    capture_dir: PathBuf,
    requests: usize,
}

fn main() {
    let args = parse_args();
    fs::create_dir_all(&args.capture_dir).expect("create capture directory");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock upstream");
    let address = listener.local_addr().expect("mock address");
    fs::write(&args.port_file, format!("{}\n", address.port())).expect("write port file");

    for index in 1..=args.requests {
        let (stream, _) = listener.accept().expect("accept proxy request");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("mock read timeout");
        handle(stream, &args.capture_dir, index);
    }
}

fn parse_args() -> Args {
    let mut port_file = None;
    let mut capture_dir = None;
    let mut requests = 1;
    let mut values = env::args().skip(1);
    while let Some(argument) = values.next() {
        match argument.as_str() {
            "--port-file" => {
                port_file = Some(PathBuf::from(
                    values.next().expect("--port-file needs a path"),
                ));
            }
            "--capture-dir" => {
                capture_dir = Some(PathBuf::from(
                    values.next().expect("--capture-dir needs a path"),
                ));
            }
            "--requests" => {
                requests = values
                    .next()
                    .expect("--requests needs a count")
                    .parse()
                    .expect("--requests must be a number");
            }
            "--help" | "-h" => {
                println!(
                    "usage: mock_upstream --port-file <path> --capture-dir <dir> [--requests <n>]"
                );
                std::process::exit(0);
            }
            other => panic!("unknown argument `{other}`"),
        }
    }
    Args {
        port_file: port_file.expect("--port-file is required"),
        capture_dir: capture_dir.expect("--capture-dir is required"),
        requests,
    }
}

fn handle(stream: TcpStream, capture_dir: &Path, index: usize) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone mock stream"));
    let mut head = String::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).expect("read mock header");
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        head.push_str(&line);
    }

    let mut length = 0;
    for line in head.lines() {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().expect("numeric content-length");
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).expect("read mock body");

    fs::write(
        capture_dir.join(format!("request-{index}.head")),
        head.as_bytes(),
    )
    .expect("write captured headers");
    fs::write(capture_dir.join(format!("request-{index}.body")), &body)
        .expect("write captured body");

    let response_body = format!("{{\"id\":\"mock-{index}\",\"choices\":[]}}");
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response_body.len()
    )
    .expect("write mock response head");
    stream
        .write_all(response_body.as_bytes())
        .expect("write mock response body");
    stream.flush().expect("flush mock response");
}
