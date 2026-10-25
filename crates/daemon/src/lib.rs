// SPDX-License-Identifier: GPL-3.0-only
//! Same-user IPC for the desktop background process. No TCP control endpoint.
pub mod battery;
pub mod clipboard;
pub mod media;
use anyhow::{ensure, Context, Result};
use oneconnect_core::Engine;
use serde_json::{json, Value};
#[cfg(windows)]
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
// JSON escaping can expand the bounded 256 KiB text history by up to 6x.
const MAX_IPC: usize = 2 * 1024 * 1024;

/// Acquire before opening the TLS listener so a second UI cannot create a
/// second background engine using the same identity and trust database.
pub struct DaemonLock {
    _file: std::fs::File,
}
impl DaemonLock {
    pub fn acquire(storage_dir: &Path) -> Result<Self> {
        use fs2::FileExt;
        Engine::prepare_storage(storage_dir)?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(storage_dir.join("daemon.lock"))?;
        file.try_lock_exclusive()
            .context("OneConnect background service is already running")?;
        Ok(Self { _file: file })
    }
}

pub fn endpoint(storage_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let hash = hex::encode(Sha256::digest(
            storage_dir.to_string_lossy().to_lowercase().as_bytes(),
        ));
        PathBuf::from(format!(r"\\.\pipe\oneconnect-{}", &hash[..24]))
    }
    #[cfg(not(windows))]
    {
        storage_dir.join("control.sock")
    }
}
pub struct Client;
impl Client {
    pub fn request(storage_dir: &Path, request: Value) -> Result<Value> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            #[cfg(windows)]
            let mut stream = {
                let path = endpoint(storage_dir);
                let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
                loop {
                    match tokio::net::windows::named_pipe::ClientOptions::new()
                        .security_qos_flags(
                            windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION,
                        )
                        .open(&path)
                    {
                        Ok(v) => break v,
                        Err(e)
                            if e.raw_os_error() == Some(231)
                                && tokio::time::Instant::now() < deadline =>
                        {
                            tokio::time::sleep(Duration::from_millis(30)).await
                        }
                        Err(e) => {
                            return Err(e).context("OneConnect background service is not running")
                        }
                    }
                }
            };
            #[cfg(unix)]
            let mut stream = tokio::net::UnixStream::connect(endpoint(storage_dir))
                .await
                .context("OneConnect background service is not running")?;
            #[cfg(windows)]
            {
                use std::os::windows::io::AsRawHandle;
                let mut process = 0;
                ensure!(
                    unsafe {
                        windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
                            stream.as_raw_handle().cast(),
                            &mut process,
                        )
                    } != 0,
                    "Verify background service process"
                );
                ensure!(
                    oneconnect_core::security::process_user_sid(process)?
                        == oneconnect_core::security::current_user_sid()?,
                    "Background service belongs to a different Windows user"
                );
            }
            #[cfg(unix)]
            {
                ensure!(
                    stream.peer_cred()?.uid() == unsafe { libc::geteuid() },
                    "Background service belongs to a different user"
                );
            }
            write_json(&mut stream, &request).await?;
            tokio::time::timeout(Duration::from_secs(30), read_json(&mut stream))
                .await
                .context("Background service did not respond")?
        })
    }
}
pub fn dispatch(engine: &Arc<Engine>, request: Value) -> Value {
    fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
        v.get(k)
            .and_then(Value::as_str)
            .with_context(|| format!("Missing {k}"))
    }
    let mut connection = None;
    let mut invitation = None;
    let result = (|| -> Result<Option<String>> {
        match field(&request, "action")? {
            "snapshot" => {}
            "connect" => {
                connection = Some(engine.connect_with_receipt(field(&request, "address")?)?);
            }
            "connect_invitation" => {
                connection = Some(engine.connect_pairing_invitation(field(&request, "payload")?)?);
            }
            "create_invitation" => {
                let endpoints: Vec<String> = serde_json::from_value(
                    request
                        .get("endpoints")
                        .context("Missing endpoints")?
                        .clone(),
                )?;
                invitation = Some(engine.create_pairing_invitation(endpoints)?);
            }
            "revoke_invitation" => {
                engine.revoke_pairing_invitation(field(&request, "invitationId")?)
            }
            "approve_pairing" => engine.approve_pairing(field(&request, "requestId")?)?,
            "reject_pairing" => engine.reject_pairing(field(&request, "requestId")?)?,
            "unpair" => engine.unpair(field(&request, "peerId")?)?,
            "set_permission" => engine.set_permission(
                field(&request, "peerId")?,
                field(&request, "permission")?,
                field(&request, "value")?,
            )?,
            "send_text" => {
                return Ok(Some(engine.send_text(
                    field(&request, "peerId")?,
                    field(&request, "text")?,
                    field(&request, "kind")?,
                )?))
            }
            "media_command" => engine.send_media_command(
                field(&request, "peerId")?,
                field(&request, "sessionId")?,
                field(&request, "command")?,
                request["positionMs"].as_u64().unwrap_or(0),
            )?,
            "publish_file" => {
                return Ok(Some(
                    engine.add_shared_file(Path::new(field(&request, "path")?))?,
                ))
            }
            "remove_shared_file" => engine.remove_shared_file(field(&request, "itemId")?)?,
            "browse_library" => engine.browse_library(
                field(&request, "peerId")?,
                request["offset"].as_u64().unwrap_or(0).try_into()?,
            )?,
            "download_shared_file" => engine
                .download_shared_file(field(&request, "peerId")?, field(&request, "itemId")?)?,
            "send_file" => {
                return Ok(Some(engine.send_file(
                    field(&request, "peerId")?,
                    Path::new(field(&request, "path")?),
                )?))
            }
            "cancel_transfer" => engine.cancel_transfer(field(&request, "transferId")?)?,
            "rename_local" => engine.rename_local(field(&request, "name")?)?,
            _ => anyhow::bail!("Unknown service action"),
        }
        Ok(None)
    })();
    match result {
        Ok(result) => {
            let mut response = json!({"ok":true,"snapshot":engine.snapshot(),"result":result});
            if let Some(connection) = connection {
                response["connection"] = json!(connection);
            }
            if let Some(invitation) = invitation {
                response["invitation"] = json!(invitation);
            }
            response
        }
        Err(e) => json!({"ok":false,"error":e.to_string()}),
    }
}
async fn read_json<R: AsyncRead + Unpin>(r: &mut R) -> Result<Value> {
    let size = r.read_u32().await? as usize;
    ensure!(size > 0 && size <= MAX_IPC, "Invalid IPC message length");
    let mut v = vec![0; size];
    r.read_exact(&mut v).await?;
    Ok(serde_json::from_slice(&v)?)
}
async fn write_json<W: AsyncWrite + Unpin>(w: &mut W, v: &Value) -> Result<()> {
    let data = serde_json::to_vec(v)?;
    ensure!(data.len() <= MAX_IPC, "IPC message too large");
    w.write_u32(data.len() as u32).await?;
    w.write_all(&data).await?;
    w.flush().await?;
    Ok(())
}
async fn serve_connection<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S, engine: Arc<Engine>) {
    let result = tokio::time::timeout(Duration::from_secs(10), read_json(&mut stream)).await;
    if let Ok(Ok(request)) = result {
        let response = tokio::task::spawn_blocking(move || dispatch(&engine, request)).await;
        if let Ok(response) = response {
            let _ = write_json(&mut stream, &response).await;
        }
    }
}

#[cfg(unix)]
pub async fn serve(engine: Arc<Engine>, storage_dir: &Path) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    oneconnect_core::security::secure_directory(storage_dir)?;
    let meta = std::fs::metadata(storage_dir)?;
    ensure!(
        meta.uid() == unsafe { libc::geteuid() },
        "IPC directory must belong to the current user"
    );
    let path = endpoint(storage_dir);
    if path.exists() {
        if tokio::net::UnixStream::connect(&path).await.is_ok() {
            anyhow::bail!("OneConnect background service already running");
        }
        std::fs::remove_file(&path)?;
    }
    let listener = tokio::net::UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let limit = Arc::new(tokio::sync::Semaphore::new(16));
    loop {
        let (stream, _) = listener.accept().await?;
        let credentials = stream.peer_cred()?;
        if credentials.uid() != unsafe { libc::geteuid() } {
            continue;
        }
        let Ok(permit) = limit.clone().try_acquire_owned() else {
            continue;
        };
        let engine = engine.clone();
        tokio::spawn(async move {
            let _permit = permit;
            serve_connection(stream, engine).await;
        });
    }
}

#[cfg(windows)]
pub async fn serve(engine: Arc<Engine>, storage_dir: &Path) -> Result<()> {
    use tokio::net::windows::named_pipe::ServerOptions;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SECURITY_ATTRIBUTES,
        },
    };
    let sid = oneconnect_core::security::current_user_sid()?;
    let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut descriptor = std::ptr::null_mut();
    ensure!(
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        } != 0,
        "Create IPC security descriptor"
    );
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let path = endpoint(storage_dir);
    let limit = Arc::new(tokio::sync::Semaphore::new(16));
    let mut server = unsafe {
        ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                &path,
                (&attributes as *const SECURITY_ATTRIBUTES)
                    .cast_mut()
                    .cast(),
            )
    }?;
    // The security descriptor is used only while a pipe instance is created.
    loop {
        server.connect().await?;
        let next = unsafe {
            ServerOptions::new()
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    &path,
                    (&attributes as *const SECURITY_ATTRIBUTES)
                        .cast_mut()
                        .cast(),
                )
        };
        match next {
            Ok(next) => {
                let connected = std::mem::replace(&mut server, next);
                if let Ok(permit) = limit.clone().try_acquire_owned() {
                    let engine = engine.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        serve_connection(connected, engine).await;
                    });
                }
            }
            Err(e) => {
                unsafe { LocalFree(descriptor) };
                return Err(e.into());
            }
        }
    }
}

#[cfg(test)]
mod dispatch_tests {
    use super::*;
    use oneconnect_core::EngineConfig;

    #[test]
    fn invitation_payload_is_returned_only_by_explicit_creation_and_revoke_is_exact() {
        let root = tempfile::tempdir().unwrap();
        let local = Engine::start(EngineConfig {
            storage_dir: root.path().join("state"),
            receive_dir: root.path().join("inbox"),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        })
        .unwrap();
        let response = dispatch(
            &local,
            json!({"action":"create_invitation","endpoints":[format!("10.0.2.2:{}",local.snapshot().local_device.port)]}),
        );
        assert_eq!(response["ok"], true);
        let payload = response["invitation"]["payload"].as_str().unwrap();
        assert!(payload.starts_with("oneconnect://pair/v1#"));
        let snapshot = dispatch(&local, json!({"action":"snapshot"}));
        assert!(snapshot.get("invitation").is_none());
        assert!(!snapshot.to_string().contains(payload));
        let revoked = dispatch(
            &local,
            json!({"action":"revoke_invitation","invitationId":response["invitation"]["id"]}),
        );
        assert_eq!(revoked["ok"], true);
        let malformed = dispatch(
            &local,
            json!({"action":"connect_invitation","payload":"oneconnect://pair/v1#PRIVATE"}),
        );
        assert_eq!(malformed["ok"], false);
        assert!(!malformed.to_string().contains("PRIVATE"));
        assert!(malformed.get("connection").is_none());
        local.stop();
    }

    #[test]
    fn connect_response_adds_its_exact_receipt_and_preserves_nullable_string_result() {
        let root = tempfile::tempdir().unwrap();
        let local = Engine::start(EngineConfig {
            storage_dir: root.path().join("local-state"),
            receive_dir: root.path().join("local-received"),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        })
        .unwrap();
        let peer = Engine::start(EngineConfig {
            storage_dir: root.path().join("peer-state"),
            receive_dir: root.path().join("peer-received"),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        })
        .unwrap();
        let response = dispatch(
            &local,
            json!({"action":"connect","address":format!("127.0.0.1:{}", peer.snapshot().local_device.port)}),
        );
        assert_eq!(response["ok"], true);
        assert!(response["result"].is_null());
        let receipt: oneconnect_core::ConnectReceipt =
            serde_json::from_value(response["connection"].clone()).unwrap();
        assert_eq!(receipt.peer_id, peer.snapshot().local_device.id);
        assert!(!receipt.paired);
        assert!(response["snapshot"]["pairingRequests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|request| request["id"] == receipt.session_id
                && request["peerId"] == receipt.peer_id));
        let snapshot = dispatch(&local, json!({"action":"snapshot"}));
        assert!(snapshot.get("connection").is_none());
        let failure = dispatch(&local, json!({"action":"connect","address":"invalid"}));
        assert_eq!(failure["ok"], false);
        assert!(failure.get("connection").is_none());
        local.stop();
        peer.stop();
    }
}
