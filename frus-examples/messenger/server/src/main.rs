//! `cargo run -p messenger-server [-- PORT]`: the messenger's server, on every address of this
//! machine.

use std::net::{SocketAddr, UdpSocket};

fn main() {
    let port = std::env::args()
        .nth(1)
        .and_then(|port| port.parse().ok())
        .unwrap_or(7878);
    let server = match messenger_server::Server::start(SocketAddr::from(([0, 0, 0, 0], port))) {
        Ok(server) => server,
        Err(why) => {
            eprintln!("cannot listen on port {port}: {why}");
            std::process::exit(1);
        }
    };
    println!("The messenger's server is ready.");
    println!("  on this machine:        http://127.0.0.1:{port}");
    if let Some(address) = local_address() {
        println!("  on the same network:    http://{address}:{port}");
    }
    println!("  an Android emulator:    http://10.0.2.2:{port}");
    println!("It keeps everything in memory and forgets it when it stops.");
    server.join();
}

/// The address of this machine on its network. Nothing is sent: choosing where a packet would
/// leave from is enough.
fn local_address() -> Option<std::net::IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}
