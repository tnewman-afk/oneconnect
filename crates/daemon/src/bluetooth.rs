// SPDX-License-Identifier: GPL-3.0-only
//! Bluetooth when there's no IP path (plan §14, Phase 4, 4.11), PC side.
//! While a paired device is unreachable, every half minute this PC dials the
//! devices paired with it in the system's Bluetooth settings, by OneConnect's
//! service UUID; only phones running OneConnect with Bluetooth turned on
//! answer. The stream goes to the engine, which runs the usual TLS session
//! and keeps a Wi‑Fi session instead whenever one exists.
use oneconnect_core::Engine;
use std::{
    collections::HashSet,
    io::{Read, Write},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

/// Bluetooth devices with a live bridge, so they aren't dialed twice.
static BUSY: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

fn busy(address: u64, add: bool) -> bool {
    let mut guard = BUSY.lock().unwrap_or_else(|p| p.into_inner());
    let set = guard.get_or_insert_with(HashSet::new);
    if add {
        set.insert(address)
    } else {
        set.remove(&address)
    }
}

/// Copy between a blocking Bluetooth socket and the engine's session.
fn attach(
    engine: &Arc<Engine>,
    address: u64,
    mut reader: impl Read + Send + 'static,
    mut writer: impl Write + Send + 'static,
    handle: tokio::runtime::Handle,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    engine.attach_bluetooth(ours, true);
    let (mut from_engine, mut to_engine) = tokio::io::split(theirs);
    let inbound = handle.clone();
    std::thread::spawn(move || {
        let mut buffer = vec![0u8; 16 * 1024];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0
                || inbound
                    .block_on(to_engine.write_all(&buffer[..read]))
                    .is_err()
            {
                break;
            }
        }
        let _ = inbound.block_on(to_engine.shutdown());
    });
    std::thread::spawn(move || {
        let mut buffer = vec![0u8; 16 * 1024];
        while let Ok(read) = handle.block_on(from_engine.read(&mut buffer)) {
            if read == 0 || writer.write_all(&buffer[..read]).is_err() {
                break;
            }
        }
        // Closing our side ends the reader thread too.
        drop(writer);
        busy(address, false);
    });
}

pub async fn monitor(engine: Weak<Engine>) {
    if !platform::AVAILABLE {
        return;
    }
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let Some(strong) = engine.upgrade() else {
            return;
        };
        let missing = strong
            .snapshot()
            .peers
            .iter()
            .any(|p| p.paired && !p.online);
        drop(strong);
        if !missing {
            continue;
        }
        for address in platform::paired_devices().await {
            if !busy(address, true) {
                continue;
            }
            let Some(engine) = engine.upgrade() else {
                return;
            };
            let handle = tokio::runtime::Handle::current();
            match platform::dial(address).await {
                Some((reader, writer)) => attach(&engine, address, reader, writer, handle),
                None => {
                    busy(address, false);
                }
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::io;
    use windows_sys::{
        core::GUID,
        Win32::{
            Devices::Bluetooth::{
                BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice,
                AF_BTH, BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BTHPROTO_RFCOMM,
                SOCKADDR_BTH,
            },
            Networking::WinSock::{
                closesocket, connect, recv, send, socket, WSAStartup, INVALID_SOCKET, SOCKADDR,
                SOCKET, SOCK_STREAM, WSADATA,
            },
        },
    };

    pub const AVAILABLE: bool = true;

    pub(super) fn service() -> GUID {
        GUID::from_u128(0x4f6e6543_6f6e_6e65_6374_000000000b7e)
    }

    /// Devices paired in Windows' Bluetooth settings.
    pub async fn paired_devices() -> Vec<u64> {
        tokio::task::spawn_blocking(|| {
            let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
                fReturnAuthenticated: 1,
                fReturnRemembered: 1,
                fReturnUnknown: 0,
                fReturnConnected: 1,
                fIssueInquiry: 0,
                cTimeoutMultiplier: 0,
                hRadio: std::ptr::null_mut(),
            };
            // SAFETY: zeroed is valid; dwSize is set before each call.
            let mut info: BLUETOOTH_DEVICE_INFO = unsafe { std::mem::zeroed() };
            info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
            let mut found = vec![];
            // SAFETY: valid parameter structures; the handle is closed below.
            unsafe {
                let find = BluetoothFindFirstDevice(&params, &mut info);
                if find.is_null() {
                    return found;
                }
                loop {
                    if info.fAuthenticated != 0 {
                        found.push(info.Address.Anonymous.ullLong);
                    }
                    if found.len() >= 16 || BluetoothFindNextDevice(find, &mut info) == 0 {
                        break;
                    }
                }
                BluetoothFindDeviceClose(find);
            }
            found
        })
        .await
        .unwrap_or_default()
    }

    pub struct Socket(SOCKET);
    impl io::Read for Socket {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            // SAFETY: a live socket and a buffer of the length passed.
            let n = unsafe {
                recv(
                    self.0,
                    buf.as_mut_ptr(),
                    buf.len().min(i32::MAX as usize) as i32,
                    0,
                )
            };
            if n < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(n as usize)
            }
        }
    }
    impl io::Write for Socket {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            // SAFETY: a live socket and a buffer of the length passed.
            let n = unsafe {
                send(
                    self.0,
                    buf.as_ptr(),
                    buf.len().min(i32::MAX as usize) as i32,
                    0,
                )
            };
            if n < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(n as usize)
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    /// The write half owns the socket; dropping it closes the connection.
    pub struct Owner(Socket);
    impl io::Write for Owner {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            // SAFETY: the socket came from socket() and is closed once.
            unsafe { closesocket(self.0 .0) };
        }
    }

    /// RFCOMM to OneConnect's service on one device; Windows looks the channel up.
    pub async fn dial(address: u64) -> Option<(Socket, Owner)> {
        tokio::task::spawn_blocking(move || {
            // SAFETY: plain Winsock calls with valid structures.
            unsafe {
                let mut data: WSADATA = std::mem::zeroed();
                WSAStartup(0x0202, &mut data);
                let s = socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM as i32);
                if s == INVALID_SOCKET {
                    return None;
                }
                let addr = SOCKADDR_BTH {
                    addressFamily: AF_BTH,
                    btAddr: address,
                    serviceClassId: service(),
                    port: 0,
                };
                if connect(
                    s,
                    &addr as *const SOCKADDR_BTH as *const SOCKADDR,
                    std::mem::size_of::<SOCKADDR_BTH>() as i32,
                ) != 0
                {
                    closesocket(s);
                    return None;
                }
                Some((Socket(s), Owner(Socket(s))))
            }
        })
        .await
        .ok()
        .flatten()
    }
}

#[cfg(target_os = "linux")]
mod platform {
    //! BlueZ: OneConnect registers as a client profile for its UUID; asking a
    //! paired device to connect that profile hands back a connected RFCOMM socket.
    use std::{collections::HashMap, fs::File, os::fd::OwnedFd, sync::OnceLock, time::Duration};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    pub const AVAILABLE: bool = true;
    const UUID: &str = "4f6e6543-6f6e-6e65-6374-000000000b7e";
    const PATH: &str = "/app/oneconnect/bluetooth";

    struct Profile {
        sockets: tokio::sync::mpsc::UnboundedSender<(String, OwnedFd)>,
    }
    #[zbus::interface(name = "org.bluez.Profile1")]
    impl Profile {
        fn new_connection(
            &self,
            device: ObjectPath<'_>,
            fd: zbus::zvariant::OwnedFd,
            _properties: HashMap<String, OwnedValue>,
        ) {
            let _ = self.sockets.send((device.to_string(), fd.into()));
        }
        fn request_disconnection(&self, _device: ObjectPath<'_>) {}
        fn release(&self) {}
    }

    struct Bluez {
        connection: zbus::Connection,
        sockets: tokio::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<(String, OwnedFd)>>,
    }
    static BLUEZ: OnceLock<Option<Bluez>> = OnceLock::new();

    async fn bluez() -> Option<&'static Bluez> {
        if let Some(ready) = BLUEZ.get() {
            return ready.as_ref();
        }
        let made = async {
            let connection = zbus::Connection::system().await.ok()?;
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            connection
                .object_server()
                .at(PATH, Profile { sockets: tx })
                .await
                .ok()?;
            let options: HashMap<&str, Value<'_>> = HashMap::from([
                ("Name", Value::from("OneConnect")),
                ("Role", Value::from("client")),
                ("AutoConnect", Value::from(false)),
            ]);
            connection
                .call_method(
                    Some("org.bluez"),
                    "/org/bluez",
                    Some("org.bluez.ProfileManager1"),
                    "RegisterProfile",
                    &(ObjectPath::try_from(PATH).ok()?, UUID, options),
                )
                .await
                .ok()?;
            Some(Bluez {
                connection,
                sockets: tokio::sync::Mutex::new(rx),
            })
        }
        .await;
        let _ = BLUEZ.set(made);
        BLUEZ.get().and_then(Option::as_ref)
    }

    /// The device object paths of paired devices, keyed by their address as a number.
    async fn devices() -> Vec<(u64, OwnedObjectPath)> {
        let Some(bluez) = bluez().await else {
            return vec![];
        };
        type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;
        let Ok(reply) = bluez
            .connection
            .call_method(
                Some("org.bluez"),
                "/",
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .await
        else {
            return vec![];
        };
        let Ok(objects) = reply.body().deserialize::<Objects>() else {
            return vec![];
        };
        objects
            .into_iter()
            .filter_map(|(path, interfaces)| {
                let device = interfaces.get("org.bluez.Device1")?;
                let paired = device
                    .get("Paired")
                    .and_then(|v| bool::try_from(v.clone()).ok())
                    .unwrap_or(false);
                let address = device
                    .get("Address")
                    .and_then(|v| String::try_from(v.clone()).ok())?;
                let number = u64::from_str_radix(&address.replace(':', ""), 16).ok()?;
                paired.then_some((number, path))
            })
            .take(16)
            .collect()
    }

    pub async fn paired_devices() -> Vec<u64> {
        devices()
            .await
            .into_iter()
            .map(|(address, _)| address)
            .collect()
    }

    pub async fn dial(address: u64) -> Option<(File, File)> {
        let bluez = bluez().await?;
        let (_, path) = devices().await.into_iter().find(|(a, _)| *a == address)?;
        let mut sockets = bluez.sockets.lock().await;
        while sockets.try_recv().is_ok() {}
        bluez
            .connection
            .call_method(
                Some("org.bluez"),
                path.as_str(),
                Some("org.bluez.Device1"),
                "ConnectProfile",
                &(UUID,),
            )
            .await
            .ok()?;
        let (device, fd) = tokio::time::timeout(Duration::from_secs(20), sockets.recv())
            .await
            .ok()??;
        if device != path.as_str() {
            return None;
        }
        let file = File::from(fd);
        let reader = file.try_clone().ok()?;
        Some((reader, file))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    pub const AVAILABLE: bool = false;
    pub async fn paired_devices() -> Vec<u64> {
        vec![]
    }
    pub async fn dial(_: u64) -> Option<(std::fs::File, std::fs::File)> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_service_guid_is_the_engines_uuid() {
        let guid = super::platform::service();
        let text = format!(
            "{:08x}-{:04x}-{:04x}-{}",
            guid.data1,
            guid.data2,
            guid.data3,
            guid.data4
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        let expected = oneconnect_core::BLUETOOTH_UUID.replacen('-', "", 4);
        assert_eq!(text.replace('-', ""), expected);
    }
}
