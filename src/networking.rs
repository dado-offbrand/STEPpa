use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

pub struct HandheldLink {
    socket: Option<UdpSocket>,
    handheld_addr: Option<SocketAddr>,
    last_rx: Option<Instant>,
    timeout: Duration,
    buf: [u8; 1024],
}

impl HandheldLink {
    pub fn new(host: &str, timeout: Duration) -> Self {
        let handheld_addr = (host, 9001)
            .to_socket_addrs()
            .ok()
            .and_then(|mut addrs| addrs.find(|a| a.is_ipv4()));

        let socket = UdpSocket::bind("0.0.0.0:9000").ok();
        if let Some(ref s) = socket {
            let _ = s.set_nonblocking(true);
        }

        Self {
            socket,
            handheld_addr,
            last_rx: None,
            timeout,
            buf: [0u8; 1024],
        }
    }

    pub fn send_message(&self, msg: &str) {
        if let (Some(sock), Some(addr)) = (&self.socket, self.handheld_addr) {
            let _ = sock.send_to(msg.as_bytes(), addr);
        }
    }

    pub fn get_new_message(&mut self) -> Option<String> {
        let sock = self.socket.as_ref()?;
        let mut latest: Option<String> = None;

        while let Ok((len, src)) = sock.recv_from(&mut self.buf) {
            self.handheld_addr = Some(SocketAddr::new(src.ip(), 9001));
            self.last_rx = Some(Instant::now());
            latest = Some(String::from_utf8_lossy(&self.buf[..len]).into_owned());
        }

        latest
    }

    pub fn is_connected(&self) -> bool {
        match self.last_rx {
            Some(t) => t.elapsed() < self.timeout,
            None => false,
        }
    }
}