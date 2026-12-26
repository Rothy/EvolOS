//! Whether our encryption reaches a real server, without a key: prints how it
//! answers. `cargo run -p evolos-fetcher --example reach --target <host> -- <server>…`

use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, version::TLS13};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Arc,
};

fn main() {
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let settings = ClientConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
        .with_protocol_versions(&[&TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let settings = Arc::new(settings);
    for server in std::env::args().skip(1) {
        let name = server.clone().try_into().unwrap();
        let connection = ClientConnection::new(settings.clone(), name).unwrap();
        let socket = TcpStream::connect((server.as_str(), 443)).unwrap();
        let mut stream = StreamOwned::new(connection, socket);
        let request = format!("GET / HTTP/1.1\r\nHost: {server}\r\nConnection: close\r\n\r\n");
        let answer = stream.write_all(request.as_bytes()).and_then(|()| {
            let mut start = [0; 64];
            let count = stream.read(&mut start)?;
            Ok(String::from_utf8_lossy(&start[..count]).into_owned())
        });
        let suite = stream.conn.negotiated_cipher_suite();
        println!(
            "{server}: {suite:?} {:?}",
            answer.map(|text| text.lines().next().map(String::from))
        );
    }
}
