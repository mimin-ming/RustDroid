//! QEMU Machine Protocol (QMP) client.

use std::{collections::VecDeque, fmt, io, time::Duration};

use serde_json::{Map, Value, json};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, timeout, timeout_at};

/// The largest accepted QMP message, in bytes.
pub const MAX_QMP_MESSAGE_BYTES: usize = 1024 * 1024;

/// The maximum number of QMP events kept in history.
pub const MAX_QMP_EVENTS: usize = 64;

/// A QMP protocol or transport error.
#[derive(Debug, Error)]
pub enum QmpError {
    /// An operating-system I/O error.
    #[error("QMP I/O error: {0}")]
    Io(#[from] io::Error),
    /// The message was not valid JSON.
    #[error("malformed QMP message: {message}")]
    Malformed {
        /// The parser error text.
        message: String,
    },
    /// The message exceeded the size limit.
    #[error("QMP message exceeded the {limit}-byte limit")]
    MessageTooLarge {
        /// The size limit.
        limit: usize,
    },
    /// A QMP operation timed out.
    #[error("QMP {operation} timed out after {timeout:?}")]
    Timeout {
        /// The operation name.
        operation: &'static str,
        /// The timeout that expired.
        timeout: Duration,
    },
    /// The connection closed unexpectedly.
    #[error("QMP connection closed unexpectedly")]
    Closed,
    /// The message did not follow the QMP protocol.
    #[error("QMP protocol error: {message}")]
    Protocol {
        /// What was wrong.
        message: String,
    },
    /// QEMU returned a QMP error object.
    #[error("QMP command failed ({class}): {description}")]
    Command {
        /// The QMP error class.
        class: String,
        /// The QMP error description.
        description: String,
    },
}

/// A QMP asynchronous event.
#[derive(Debug, Clone, PartialEq)]
pub struct QmpEvent {
    /// The event name, such as `SHUTDOWN` or `STOP`.
    pub name: String,
    /// The optional event data.
    pub data: Option<Value>,
}

/// A QMP client over an injectable async stream.
pub struct QmpClient<S> {
    stream: S,
    pending: Vec<u8>,
    next_id: u64,
    events: VecDeque<QmpEvent>,
}

impl<S> fmt::Debug for QmpClient<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("QmpClient")
            .field("pending_bytes", &self.pending.len())
            .field("next_id", &self.next_id)
            .field("events", &self.events.len())
            .finish()
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> QmpClient<S> {
    /// Creates a client over an open stream.
    #[must_use]
    pub fn new(stream: S) -> Self {
        Self {
            stream,
            pending: Vec::new(),
            next_id: 1,
            events: VecDeque::new(),
        }
    }

    /// Reads and validates the QMP greeting.
    ///
    /// # Errors
    ///
    /// Returns a [`QmpError`] for a timeout, closed connection, malformed
    /// message, or a message without the `QMP` greeting member.
    pub async fn read_greeting(&mut self, timeout_duration: Duration) -> Result<(), QmpError> {
        let value = self.read_message(timeout_duration).await?;
        if value.get("QMP").is_some() {
            Ok(())
        } else {
            Err(QmpError::Protocol {
                message: "first message was not a QMP greeting".to_owned(),
            })
        }
    }

    /// Sends `qmp_capabilities` and waits for the response.
    ///
    /// # Errors
    ///
    /// Returns a [`QmpError`] when the handshake fails or times out.
    pub async fn handshake(&mut self, timeout_duration: Duration) -> Result<(), QmpError> {
        self.execute("qmp_capabilities", None, timeout_duration)
            .await
            .map(|_| ())
    }

    /// Sends a QMP command and returns its `return` value.
    ///
    /// Asynchronous events received while waiting are stored in the bounded
    /// event history.
    ///
    /// # Errors
    ///
    /// Returns a [`QmpError`] for protocol failures, QMP error objects,
    /// timeouts, malformed or oversized messages, and wrong response IDs.
    pub async fn execute(
        &mut self,
        command: &str,
        arguments: Option<Value>,
        timeout_duration: Duration,
    ) -> Result<Value, QmpError> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let id_value = Value::String(id.to_string());
        let mut request = Map::new();
        request.insert("execute".to_owned(), Value::String(command.to_owned()));
        if let Some(arguments) = arguments {
            request.insert("arguments".to_owned(), arguments);
        }
        request.insert("id".to_owned(), id_value.clone());
        self.write_json(&Value::Object(request), timeout_duration)
            .await?;

        let deadline = Instant::now() + timeout_duration;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(QmpError::Timeout {
                    operation: "response",
                    timeout: timeout_duration,
                });
            }
            let message = self.read_message(remaining).await?;
            if message.get("event").is_some() {
                self.record_event(&message);
                continue;
            }
            if let Some(response_id) = message.get("id") {
                if response_id != &id_value {
                    return Err(QmpError::Protocol {
                        message: format!(
                            "response id {response_id} did not match request id {id_value}"
                        ),
                    });
                }
            } else {
                return Err(QmpError::Protocol {
                    message: "response did not include a request id".to_owned(),
                });
            }
            if let Some(return_value) = message.get("return") {
                return Ok(return_value.clone());
            }
            if let Some(error) = message.get("error") {
                let class = error
                    .get("class")
                    .and_then(Value::as_str)
                    .unwrap_or("GenericError")
                    .to_owned();
                let description = error
                    .get("desc")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                return Err(QmpError::Command { class, description });
            }
            return Err(QmpError::Protocol {
                message: "response had neither return nor error".to_owned(),
            });
        }
    }

    /// Sends the `quit` command without waiting for a response.
    ///
    /// QEMU may close the connection instead of replying to `quit`.
    ///
    /// # Errors
    ///
    /// Returns a [`QmpError`] when the message cannot be written.
    pub async fn send_quit(&mut self, timeout_duration: Duration) -> Result<(), QmpError> {
        let request = json!({ "execute": "quit" });
        self.write_json(&request, timeout_duration).await
    }

    /// Returns the bounded event history.
    #[must_use]
    pub fn events(&self) -> &VecDeque<QmpEvent> {
        &self.events
    }

    /// Returns a short comma-separated list of recent event names.
    #[must_use]
    pub fn event_names(&self) -> String {
        let names = self
            .events
            .iter()
            .map(|event| event.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        if names.is_empty() {
            "none".to_owned()
        } else {
            names
        }
    }

    fn record_event(&mut self, value: &Value) {
        let name = value
            .get("event")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN")
            .to_owned();
        let data = value.get("data").cloned();
        if self.events.len() == MAX_QMP_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(QmpEvent { name, data });
    }

    async fn write_json(
        &mut self,
        value: &Value,
        timeout_duration: Duration,
    ) -> Result<(), QmpError> {
        let mut line = serde_json::to_vec(value).map_err(|error| QmpError::Malformed {
            message: error.to_string(),
        })?;
        line.push(b'\n');
        timeout(timeout_duration, async {
            self.stream.write_all(&line).await?;
            self.stream.flush().await?;
            Ok::<(), io::Error>(())
        })
        .await
        .map_err(|_| QmpError::Timeout {
            operation: "write",
            timeout: timeout_duration,
        })?
        .map_err(QmpError::Io)
    }

    async fn read_message(&mut self, timeout_duration: Duration) -> Result<Value, QmpError> {
        let deadline = Instant::now() + timeout_duration;
        loop {
            if let Some(position) = self.pending.iter().position(|byte| *byte == b'\n') {
                if position > MAX_QMP_MESSAGE_BYTES {
                    return Err(QmpError::MessageTooLarge {
                        limit: MAX_QMP_MESSAGE_BYTES,
                    });
                }
                let mut line: Vec<u8> = self.pending.drain(..=position).collect();
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                let value = serde_json::from_slice(&line).map_err(|error| QmpError::Malformed {
                    message: error.to_string(),
                })?;
                return Ok(value);
            }
            if self.pending.len() > MAX_QMP_MESSAGE_BYTES {
                return Err(QmpError::MessageTooLarge {
                    limit: MAX_QMP_MESSAGE_BYTES,
                });
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(QmpError::Timeout {
                    operation: "read",
                    timeout: timeout_duration,
                });
            }
            let mut buffer = [0u8; 4096];
            let read = timeout_at(deadline, self.stream.read(&mut buffer))
                .await
                .map_err(|_| QmpError::Timeout {
                    operation: "read",
                    timeout: timeout_duration,
                })?
                .map_err(QmpError::Io)?;
            if read == 0 {
                return Err(QmpError::Closed);
            }
            self.pending.extend_from_slice(&buffer[..read]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};

    type TestWriter = WriteHalf<DuplexStream>;
    type TestReader = BufReader<ReadHalf<DuplexStream>>;

    async fn send_line(writer: &mut TestWriter, value: &Value) {
        let mut line = serde_json::to_vec(value).expect("json");
        line.push(b'\n');
        writer.write_all(&line).await.expect("write");
        writer.flush().await.expect("flush");
    }

    async fn read_request(reader: &mut TestReader) -> Value {
        let mut line = String::new();
        reader.read_line(&mut line).await.expect("read line");
        serde_json::from_str(&line).expect("request json")
    }

    fn split(server: DuplexStream) -> (TestReader, TestWriter) {
        let (read, write) = tokio::io::split(server);
        (BufReader::new(read), write)
    }

    async fn greeting(writer: &mut TestWriter) {
        send_line(
            writer,
            &json!({ "QMP": { "version": {}, "capabilities": [] } }),
        )
        .await;
    }

    fn timeout_ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[tokio::test]
    async fn greeting_handshake_and_interleaved_event_are_handled() {
        let (client_stream, server_stream) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let (mut reader, mut writer) = split(server_stream);
            greeting(&mut writer).await;
            let capabilities = read_request(&mut reader).await;
            assert_eq!(capabilities["execute"], "qmp_capabilities");
            let id = capabilities["id"].clone();
            send_line(&mut writer, &json!({ "return": {}, "id": id })).await;
            let status = read_request(&mut reader).await;
            assert_eq!(status["execute"], "query-status");
            send_line(
                &mut writer,
                &json!({ "event": "STOP", "data": { "reason": "test" } }),
            )
            .await;
            send_line(
                &mut writer,
                &json!({ "return": { "status": "running" }, "id": status["id"] }),
            )
            .await;
        });

        let mut client = QmpClient::new(client_stream);
        client
            .read_greeting(timeout_ms(500))
            .await
            .expect("greeting");
        client.handshake(timeout_ms(500)).await.expect("handshake");
        let value = client
            .execute("query-status", None, timeout_ms(500))
            .await
            .expect("query-status");
        assert_eq!(value["status"], "running");
        assert_eq!(client.events().len(), 1);
        assert_eq!(client.events()[0].name, "STOP");
        assert_eq!(client.event_names(), "STOP");
    }

    #[tokio::test]
    async fn qmp_error_object_preserves_class_and_description() {
        let (client_stream, server_stream) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let (mut reader, mut writer) = split(server_stream);
            greeting(&mut writer).await;
            let capabilities = read_request(&mut reader).await;
            let id = capabilities["id"].clone();
            send_line(&mut writer, &json!({ "return": {}, "id": id })).await;
            let request = read_request(&mut reader).await;
            send_line(
                &mut writer,
                &json!({
                    "error": { "class": "CommandNotFound", "desc": "no such command" },
                    "id": request["id"]
                }),
            )
            .await;
        });
        let mut client = QmpClient::new(client_stream);
        client
            .read_greeting(timeout_ms(500))
            .await
            .expect("greeting");
        client.handshake(timeout_ms(500)).await.expect("handshake");
        let error = client
            .execute("unknown", None, timeout_ms(500))
            .await
            .expect_err("command error");
        match error {
            QmpError::Command { class, description } => {
                assert_eq!(class, "CommandNotFound");
                assert_eq!(description, "no such command");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[tokio::test]
    async fn wrong_or_missing_response_id_is_a_protocol_error() {
        for include_id in [false, true] {
            let (client_stream, server_stream) = tokio::io::duplex(64 * 1024);
            tokio::spawn(async move {
                let (mut reader, mut writer) = split(server_stream);
                greeting(&mut writer).await;
                let _ = read_request(&mut reader).await;
                let response = if include_id {
                    json!({ "return": {}, "id": "wrong-id" })
                } else {
                    json!({ "return": {} })
                };
                send_line(&mut writer, &response).await;
            });
            let mut client = QmpClient::new(client_stream);
            client
                .read_greeting(timeout_ms(500))
                .await
                .expect("greeting");
            let error = client
                .handshake(timeout_ms(500))
                .await
                .expect_err("must reject response id");
            assert!(matches!(error, QmpError::Protocol { .. }), "error: {error}");
        }
    }

    #[tokio::test]
    async fn malformed_json_is_rejected() {
        let (client_stream, server_stream) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let (mut reader, mut writer) = split(server_stream);
            greeting(&mut writer).await;
            let _ = read_request(&mut reader).await;
            writer.write_all(b"not-json\n").await.expect("write");
            writer.flush().await.expect("flush");
        });
        let mut client = QmpClient::new(client_stream);
        client
            .read_greeting(timeout_ms(500))
            .await
            .expect("greeting");
        let error = client
            .handshake(timeout_ms(500))
            .await
            .expect_err("must reject malformed json");
        assert!(
            matches!(error, QmpError::Malformed { .. }),
            "error: {error}"
        );
    }

    #[tokio::test]
    async fn oversized_message_is_rejected() {
        let (client_stream, server_stream) = tokio::io::duplex(2 * 1024 * 1024);
        tokio::spawn(async move {
            let (mut reader, mut writer) = split(server_stream);
            greeting(&mut writer).await;
            let _ = read_request(&mut reader).await;
            let mut huge = vec![b'a'; MAX_QMP_MESSAGE_BYTES + 10];
            huge.push(b'\n');
            let _ = writer.write_all(&huge).await;
            let _ = writer.flush().await;
        });
        let mut client = QmpClient::new(client_stream);
        client
            .read_greeting(timeout_ms(500))
            .await
            .expect("greeting");
        let error = client
            .handshake(timeout_ms(10_000))
            .await
            .expect_err("must reject oversized message");
        assert!(
            matches!(error, QmpError::MessageTooLarge { .. }),
            "error: {error}"
        );
    }

    #[tokio::test]
    async fn timeout_and_closed_connection_are_distinct() {
        let (client_stream, server_stream) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            drop(server_stream);
        });
        let mut client = QmpClient::new(client_stream);
        let error = client
            .read_greeting(timeout_ms(50))
            .await
            .expect_err("must time out");
        assert!(matches!(error, QmpError::Timeout { .. }), "error: {error}");

        let (client_stream, server_stream) = tokio::io::duplex(64 * 1024);
        drop(server_stream);
        let mut client = QmpClient::new(client_stream);
        let error = client
            .read_greeting(timeout_ms(500))
            .await
            .expect_err("closed connection");
        assert!(matches!(error, QmpError::Closed), "error: {error}");
    }
}
