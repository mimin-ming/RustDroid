//! Fake QEMU process used only by RustDroid tests.
//!
//! It implements `--version` and a small QMP server. The test selects special
//! behavior through the VM name that the backend passes as `-name`.

use std::{
    io::{BufRead, BufReader, Read, Write},
    process::exit,
    thread,
    time::Duration,
};

use serde_json::{Map, Value, json};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--hold-child") {
        loop {
            thread::sleep(Duration::from_secs(60));
        }
    }
    if args.iter().any(|arg| arg == "--version") {
        let line = std::env::var("RUSTDROID_FAKE_QEMU_VERSION_LINE")
            .unwrap_or_else(|_| "QEMU emulator version 9.2.0 (rustdroid fake)".to_owned());
        println!("{line}");
        return;
    }

    let qmp_argument = value_after(&args, "-qmp");
    let accelerator = value_after(&args, "-accel").unwrap_or_else(|| "unknown".to_owned());
    let name = value_after(&args, "-name").unwrap_or_else(|| "fake".to_owned());
    eprintln!("fake qemu starting: accel={accelerator} name={name}");

    if name.contains("exitnow") {
        eprintln!("fake qemu exiting early");
        exit(3);
    }
    let Some(qmp_argument) = qmp_argument else {
        eprintln!("fake qemu: missing -qmp argument");
        exit(2);
    };
    let endpoint = qmp_argument
        .split(',')
        .next()
        .unwrap_or(&qmp_argument)
        .to_owned();

    let stream = match bind_and_accept(&endpoint) {
        Ok(stream) => stream,
        Err(error) => {
            eprintln!("fake qemu: failed to open QMP endpoint {endpoint}: {error}");
            exit(2);
        }
    };
    if name.contains("hanggreet") {
        loop {
            thread::sleep(Duration::from_secs(60));
        }
    }
    serve_qmp(stream, &name, &accelerator);
}

fn spawn_fake_child_helper(name: &str) {
    match std::env::current_exe() {
        Ok(exe) => match std::process::Command::new(&exe).arg("--hold-child").spawn() {
            Ok(child) => {
                let path = std::env::temp_dir().join(format!("{name}.pid"));
                let _ = std::fs::write(&path, child.id().to_string());
                eprintln!("fake qemu spawned helper child pid {}", child.id());
            }
            Err(error) => eprintln!("fake qemu could not spawn helper child: {error}"),
        },
        Err(error) => eprintln!("fake qemu could not find itself: {error}"),
    }
}

fn value_after(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

#[cfg(unix)]
enum FakeStream {
    Unix(std::os::unix::net::UnixStream),
}

#[cfg(windows)]
enum FakeStream {
    Tcp(std::net::TcpStream),
}

impl FakeStream {
    fn try_clone(&self) -> std::io::Result<Self> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.try_clone().map(Self::Unix),
            #[cfg(windows)]
            Self::Tcp(stream) => stream.try_clone().map(Self::Tcp),
        }
    }
}

impl Read for FakeStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(buffer),
            #[cfg(windows)]
            Self::Tcp(stream) => stream.read(buffer),
        }
    }
}

impl Write for FakeStream {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(buffer),
            #[cfg(windows)]
            Self::Tcp(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
            #[cfg(windows)]
            Self::Tcp(stream) => stream.flush(),
        }
    }
}

#[cfg(unix)]
fn bind_and_accept(endpoint: &str) -> std::io::Result<FakeStream> {
    use std::os::unix::net::UnixListener;
    let path = endpoint.strip_prefix("unix:").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a unix endpoint")
    })?;
    let listener = UnixListener::bind(path)?;
    let (stream, _) = listener.accept()?;
    Ok(FakeStream::Unix(stream))
}

#[cfg(windows)]
fn bind_and_accept(endpoint: &str) -> std::io::Result<FakeStream> {
    use std::net::TcpListener;
    let address = endpoint.strip_prefix("tcp:").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a tcp endpoint")
    })?;
    let listener = TcpListener::bind(address)?;
    let (stream, _) = listener.accept()?;
    Ok(FakeStream::Tcp(stream))
}

fn send(writer: &mut FakeStream, value: &Value) {
    if let Ok(mut line) = serde_json::to_vec(value) {
        line.push(b'\n');
        let _ = writer.write_all(&line);
        let _ = writer.flush();
    }
}

fn response(id: Option<&Value>, result: Value) -> Value {
    let mut map = Map::new();
    map.insert("return".to_owned(), result);
    if let Some(id) = id {
        map.insert("id".to_owned(), id.clone());
    }
    Value::Object(map)
}

fn error_response(id: Option<&Value>, class: &str, description: &str) -> Value {
    let mut map = Map::new();
    map.insert(
        "error".to_owned(),
        json!({ "class": class, "desc": description }),
    );
    if let Some(id) = id {
        map.insert("id".to_owned(), id.clone());
    }
    Value::Object(map)
}

fn serve_qmp(stream: FakeStream, name: &str, accelerator: &str) {
    let Ok(clone) = stream.try_clone() else {
        exit(2);
    };
    let mut writer = stream;
    let mut reader = BufReader::new(clone);
    send(
        &mut writer,
        &json!({
            "QMP": {
                "version": { "qemu": { "major": 9, "minor": 2, "micro": 0 }, "package": "rustdroid-fake" },
                "capabilities": []
            }
        }),
    );

    let mut status = "prelaunch".to_owned();
    let mut line = String::new();
    loop {
        line.clear();
        let read = match reader.read_line(&mut line) {
            Ok(read) => read,
            Err(_) => return,
        };
        if read == 0 {
            return;
        }
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            return;
        };
        let command = request.get("execute").and_then(Value::as_str).unwrap_or("");
        let id = request.get("id");
        match command {
            "qmp_capabilities" => send(&mut writer, &response(id, json!({}))),
            "query-status" => send(
                &mut writer,
                &response(
                    id,
                    json!({ "status": status, "running": status == "running" }),
                ),
            ),
            "stop" => {
                status = "paused".to_owned();
                send(&mut writer, &response(id, json!({})));
            }
            "cont" => {
                status = "running".to_owned();
                send(&mut writer, &response(id, json!({})));
                if name.contains("childtree") {
                    spawn_fake_child_helper(name);
                }
                if name.contains("crashafter") {
                    thread::spawn(|| {
                        thread::sleep(Duration::from_millis(300));
                        eprintln!("fake qemu crashing after start");
                        exit(9);
                    });
                }
            }
            "quit" => {
                if name.contains("ignorequit") {
                    continue;
                }
                send(&mut writer, &response(id, json!({})));
                exit(0);
            }
            "query-accelerators" => {
                if name.contains("tcg") {
                    send(
                        &mut writer,
                        &response(id, json!({ "enabled": "tcg", "present": ["tcg"] })),
                    );
                } else if name.contains("kvmquery") || name.contains("accelquery") {
                    send(
                        &mut writer,
                        &error_response(
                            id,
                            "CommandNotFound",
                            "The command query-accelerators has not been found",
                        ),
                    );
                } else {
                    send(
                        &mut writer,
                        &response(
                            id,
                            json!({ "enabled": accelerator, "present": [accelerator] }),
                        ),
                    );
                }
            }
            "query-accelerator" => {
                if name.contains("accelquery") {
                    send(
                        &mut writer,
                        &response(id, json!({ "name": accelerator, "props": {} })),
                    );
                } else {
                    send(
                        &mut writer,
                        &error_response(
                            id,
                            "CommandNotFound",
                            "The command query-accelerator has not been found",
                        ),
                    );
                }
            }
            "query-kvm" => {
                if name.contains("kvmquery") {
                    let is_kvm = accelerator == "kvm";
                    send(
                        &mut writer,
                        &response(id, json!({ "enabled": is_kvm, "present": is_kvm })),
                    );
                } else {
                    send(
                        &mut writer,
                        &error_response(
                            id,
                            "CommandNotFound",
                            "The command query-kvm has not been found",
                        ),
                    );
                }
            }
            _ => send(
                &mut writer,
                &error_response(
                    id,
                    "CommandNotFound",
                    &format!("The command {command} has not been found"),
                ),
            ),
        }
    }
}
