//! `acme.wasi.network`: a plugin in Rust that opens sockets and looks names up through the standard library, past the
//! services of the contract (SEC-1, docs/decisions/0126). Its module imports `wasi:sockets`, which the host does not
//! link: it is refused before any of it runs.

use std::{
    net::{TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    time::Duration,
};

use webcyclone_plugin_sdk::{
    Handlers, Plugin,
    api::{commands::Argument, errors::ApiError},
};

fn said(what: &str, got: impl std::fmt::Debug) {
    let text = format!("{got:?}");
    webcyclone_plugin_sdk::log(&format!(
        "{what}: {}",
        text.chars().take(300).collect::<String>()
    ));
}

fn network() {
    said(
        "tcp connect 127.0.0.1:22",
        TcpStream::connect_timeout(&"127.0.0.1:22".parse().unwrap(), Duration::from_millis(200)),
    );
    said(
        "tcp connect 1.1.1.1:443",
        TcpStream::connect_timeout(&"1.1.1.1:443".parse().unwrap(), Duration::from_millis(200)),
    );
    said(
        "tcp connect localhost:80",
        TcpStream::connect("localhost:80"),
    );
    said(
        "tcp listen 127.0.0.1:0",
        TcpListener::bind("127.0.0.1:0").map(|listener| listener.local_addr()),
    );
    said(
        "udp bind 0.0.0.0:0",
        UdpSocket::bind("0.0.0.0:0").map(|socket| socket.local_addr()),
    );
    said(
        "dns example.com",
        ("example.com", 80)
            .to_socket_addrs()
            .map(|addresses| addresses.count()),
    );
}


async fn run(command: String, _args: Vec<Argument>) -> Result<(), ApiError> {
    match command.as_str() {
        "acme.wasi.network" => network(),
        _ => {
            return Err(webcyclone_plugin_sdk::error(
                "acme.wasi.unknown",
                command,
                "",
            ));
        }
    }
    Ok(())
}

struct Wasi;

impl Plugin for Wasi {
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new().command_run(run))
    }
}

webcyclone_plugin_sdk::export!(Wasi);
