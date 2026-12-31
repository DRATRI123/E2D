//! Takes connections, with or without TLS. A slow or silent caller cannot hold up the others.
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

const HANDSHAKE: Duration = Duration::from_secs(10);
/// Open connections at one time.
const CONNECTIONS: usize = 1024;

enum Inner {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

/// One connection. It gives its place back when it ends.
pub struct Stream {
    inner: Inner,
    _place: OwnedSemaphorePermit,
}

macro_rules! inner {
    ($self:ident, $s:ident => $run:expr) => {
        match &mut $self.get_mut().inner {
            Inner::Plain($s) => $run,
            Inner::Tls($s) => $run,
        }
    };
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        inner!(self, s => Pin::new(s).poll_read(cx, buf))
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        inner!(self, s => Pin::new(s).poll_write(cx, buf))
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        inner!(self, s => Pin::new(s).poll_flush(cx))
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        inner!(self, s => Pin::new(s).poll_shutdown(cx))
    }
}

pub struct Listener {
    ready: mpsc::Receiver<(Stream, SocketAddr)>,
    address: SocketAddr,
}

impl Listener {
    pub async fn bind(address: &str, tls: Option<TlsAcceptor>) -> io::Result<Self> {
        let tcp = TcpListener::bind(address).await?;
        let address = tcp.local_addr()?;
        let (send, ready) = mpsc::channel(64);
        let places = Arc::new(Semaphore::new(CONNECTIONS));
        tokio::spawn(async move {
            while !send.is_closed() {
                let Ok(place) = places.clone().acquire_owned().await else {
                    return;
                };
                let (stream, from) = match tcp.accept().await {
                    Ok(c) => c,
                    Err(_) => {
                        // Too many open files, for example. Wait instead of spinning.
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                };
                let _ = stream.set_nodelay(true);
                let (send, tls) = (send.clone(), tls.clone());
                tokio::spawn(async move {
                    let inner = match tls {
                        None => Inner::Plain(stream),
                        Some(tls) => {
                            match tokio::time::timeout(HANDSHAKE, tls.accept(stream)).await {
                                Ok(Ok(s)) => Inner::Tls(Box::new(s)),
                                _ => return,
                            }
                        }
                    };
                    let _ = send
                        .send((
                            Stream {
                                inner,
                                _place: place,
                            },
                            from,
                        ))
                        .await;
                });
            }
        });
        Ok(Self { ready, address })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl axum::serve::Listener for Listener {
    type Io = Stream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Stream, SocketAddr) {
        match self.ready.recv().await {
            Some(c) => c,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.address)
    }
}

impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, Listener>> for Caller {
    fn connect_info(stream: axum::serve::IncomingStream<'_, Listener>) -> Self {
        Self(*stream.remote_addr())
    }
}

/// Where a request comes from.
#[derive(Debug, Clone, Copy)]
pub struct Caller(pub SocketAddr);
