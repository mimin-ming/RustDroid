//! Local QMP transport endpoints.

use std::{io, path::Path, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncWrite},
    net,
    time::{Instant, sleep},
};

use crate::error::QemuError;

/// A private local QMP endpoint.
#[derive(Debug, Clone)]
pub enum QmpEndpoint {
    /// A Unix domain socket in the per-launch runtime directory.
    #[cfg(unix)]
    Unix(std::path::PathBuf),
    /// A loopback TCP endpoint on an ephemeral port.
    #[cfg(windows)]
    Tcp(std::net::SocketAddr),
}

impl QmpEndpoint {
    /// Allocates a private endpoint for one launch.
    ///
    /// On Unix this is a socket path inside the runtime directory. On Windows
    /// this binds a temporary loopback listener on `127.0.0.1:0` to choose an
    /// ephemeral port, then releases it for QEMU.
    ///
    /// # Errors
    ///
    /// Returns [`QemuError::QmpEndpoint`] when the endpoint cannot be created.
    #[cfg(unix)]
    pub fn allocate(runtime_dir: &Path) -> Result<Self, QemuError> {
        Ok(Self::Unix(runtime_dir.join("qmp.sock")))
    }

    /// Allocates a private endpoint for one launch.
    ///
    /// # Errors
    ///
    /// Returns [`QemuError::QmpEndpoint`] when the loopback port cannot be
    /// allocated.
    #[cfg(windows)]
    pub fn allocate(_runtime_dir: &Path) -> Result<Self, QemuError> {
        let listener =
            std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|error| {
                QemuError::QmpEndpoint {
                    detail: format!("failed to bind 127.0.0.1:0: {error}"),
                }
            })?;
        let address = listener
            .local_addr()
            .map_err(|error| QemuError::QmpEndpoint {
                detail: format!("failed to read loopback port: {error}"),
            })?;
        drop(listener);
        Ok(Self::Tcp(address))
    }

    /// Returns the endpoint argument for QEMU `-qmp`.
    #[must_use]
    pub fn qemu_argument(&self) -> String {
        match self {
            #[cfg(unix)]
            Self::Unix(path) => format!("unix:{},server=on,wait=off", path.display()),
            #[cfg(windows)]
            Self::Tcp(address) => {
                let port = address.port();
                format!("tcp:127.0.0.1:{port},server=on,wait=off")
            }
        }
    }

    /// Returns a short description of the endpoint address.
    #[must_use]
    pub fn description(&self) -> String {
        match self {
            #[cfg(unix)]
            Self::Unix(path) => format!("unix:{}", path.display()),
            #[cfg(windows)]
            Self::Tcp(address) => format!("tcp:{}", address),
        }
    }

    /// Connects to the endpoint, retrying until the timeout while QEMU starts.
    ///
    /// # Errors
    ///
    /// Returns [`QemuError::QmpConnect`] when the endpoint cannot be reached
    /// before the timeout.
    pub async fn connect(&self, timeout_duration: Duration) -> Result<QmpStream, QemuError> {
        let deadline = Instant::now() + timeout_duration;
        loop {
            match self.connect_once().await {
                Ok(stream) => return Ok(QmpStream { inner: stream }),
                Err(error) => {
                    if Instant::now() >= deadline {
                        return Err(QemuError::QmpConnect {
                            detail: format!(
                                "could not connect to {} within {timeout_duration:?}: {error}",
                                self.description()
                            ),
                        });
                    }
                    sleep(Duration::from_millis(25)).await;
                }
            }
        }
    }

    #[cfg(unix)]
    async fn connect_once(&self) -> io::Result<net::UnixStream> {
        match self {
            Self::Unix(path) => net::UnixStream::connect(path).await,
        }
    }

    #[cfg(windows)]
    async fn connect_once(&self) -> io::Result<net::TcpStream> {
        match self {
            Self::Tcp(address) => net::TcpStream::connect(address).await,
        }
    }
}

/// A connected QMP stream for the current platform.
pub struct QmpStream {
    #[cfg(unix)]
    inner: net::UnixStream,
    #[cfg(windows)]
    inner: net::TcpStream,
}

impl AsyncRead for QmpStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_read(cx, buffer)
    }
}

impl AsyncWrite for QmpStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buffer: &[u8],
    ) -> std::task::Poll<io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, buffer)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
