// SPDX-License-Identifier: GPL-3.0-only
//! Bluetooth (plan §14, Phase 4, 4.11), PC side. With Settings › Bluetooth on
//! (the default), this PC:
//!
//! * listens on RFCOMM under OneConnect's service UUID, registered with the
//!   system (Windows' SDP service, a BlueZ profile), so phones can dial it;
//! * lists the devices paired in the system's Bluetooth settings for Add
//!   device, and connects to one on request, so two devices that have never
//!   shared a network can pair over Bluetooth alone;
//! * while a paired device is unreachable, dials the system-paired devices
//!   every half minute.
//!
//! Every stream goes to the engine, which runs the usual TLS session with
//! the same pairing codes and grants, and keeps a Wi‑Fi session instead
//! whenever one exists.
use oneconnect_core::Engine;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

/// A device paired in the system's Bluetooth settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub address: u64,
    pub name: String,
}

/// How a connection asked for from Add device is going.
#[derive(Debug, Clone, PartialEq)]
enum State {
    Connecting,
    Connected,
    Failed(String),
}

/// Bluetooth devices with a live bridge, so they aren't dialed twice.
static BUSY: Mutex<Option<HashSet<u64>>> = Mutex::new(None);
static STATES: Mutex<Option<HashMap<u64, State>>> = Mutex::new(None);

fn busy(address: u64, add: bool) -> bool {
    let mut guard = BUSY.lock().unwrap_or_else(|p| p.into_inner());
    let set = guard.get_or_insert_with(HashSet::new);
    if add {
        set.insert(address)
    } else {
        set.remove(&address)
    }
}

fn set_state(address: u64, state: Option<State>) {
    let mut guard = STATES.lock().unwrap_or_else(|p| p.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    match state {
        Some(state) => map.insert(address, state),
        None => map.remove(&address),
    };
}

fn state_of(address: u64) -> Option<State> {
    STATES
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .and_then(|m| m.get(&address).cloned())
}

/// Settings › Bluetooth; on unless the person turned it off.
pub fn enabled() -> bool {
    crate::channels::settings().bluetooth != Some(false)
}

/// Settings › Keep Bluetooth connected alongside Wi‑Fi; on unless turned off,
/// and only while Bluetooth itself is on.
pub fn dual_links(settings: &crate::channels::Settings) -> bool {
    settings.bluetooth != Some(false) && settings.dual_links != Some(false)
}

/// Bluetooth devices that answered as OneConnect, kept connected beside Wi‑Fi.
/// Only these are dialed while every device is reachable, so earbuds and
/// speakers are never poked. Kept in `bluetooth-known.json`.
static KNOWN: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

fn known_path() -> Option<std::path::PathBuf> {
    crate::channels::storage().map(|dir| dir.join("bluetooth-known.json"))
}

fn known() -> HashSet<u64> {
    let mut guard = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    guard
        .get_or_insert_with(|| {
            known_path()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| serde_json::from_slice::<Vec<u64>>(&bytes).ok())
                .map(|list| list.into_iter().take(16).collect())
                .unwrap_or_default()
        })
        .clone()
}

fn remember(address: u64) {
    let mut set = known();
    if address == 0 || !set.insert(address) || set.len() > 16 {
        return;
    }
    if let Some(path) = known_path() {
        let list: Vec<u64> = set.iter().copied().collect();
        if let Ok(bytes) = serde_json::to_vec(&list) {
            let _ = std::fs::write(path, bytes);
        }
    }
    *KNOWN.lock().unwrap_or_else(|p| p.into_inner()) = Some(set);
}

/// `AA:BB:CC:DD:EE:FF`, as the system shows it.
pub fn address_text(address: u64) -> String {
    (0..6)
        .rev()
        .map(|i| format!("{:02X}", (address >> (i * 8)) & 0xff))
        .collect::<Vec<_>>()
        .join(":")
}

pub fn parse_address(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() != 6 || parts.iter().any(|p| p.len() != 2) {
        return None;
    }
    u64::from_str_radix(&parts.concat(), 16).ok()
}

/// Copy between a blocking Bluetooth socket and the engine's session.
/// `dialed`: this PC connected (it speaks first in TLS).
fn attach(
    engine: &Arc<Engine>,
    address: u64,
    mut reader: impl Read + Send + 'static,
    mut writer: impl Write + Send + 'static,
    handle: tokio::runtime::Handle,
    dialed: bool,
    attempt: Option<uuid::Uuid>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    busy(address, true);
    // Only OneConnect answers on its service UUID.
    remember(address);
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    engine.attach_bluetooth_attempt(ours, dialed, attempt);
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
        set_state(address, None);
    });
}

/// For Add device: the devices paired in the system's Bluetooth settings and
/// how a connection to each is going. Called from the service's blocking pool.
pub fn devices(handle: &tokio::runtime::Handle) -> Value {
    if !platform::AVAILABLE {
        return json!({ "available": false, "enabled": enabled(), "devices": [] });
    }
    let list = handle.block_on(platform::paired_devices());
    let devices: Vec<Value> = list
        .iter()
        .map(|d| {
            let (state, error) = match state_of(d.address) {
                Some(State::Connecting) => ("connecting", None),
                Some(State::Connected) => ("connected", None),
                Some(State::Failed(e)) => ("failed", Some(e)),
                None => ("idle", None),
            };
            json!({ "address": address_text(d.address), "name": d.name, "state": state, "error": error })
        })
        .collect();
    json!({ "available": true, "enabled": enabled(), "devices": devices })
}

/// Connect to one system-paired device now, to pair or reach it without Wi‑Fi.
/// Returns at once; [devices] reports how it went.
pub fn connect_now(
    engine: &Arc<Engine>,
    handle: &tokio::runtime::Handle,
    address: &str,
) -> anyhow::Result<String> {
    anyhow::ensure!(
        enabled(),
        "Bluetooth is off in OneConnect's settings on this PC"
    );
    let address = parse_address(address).ok_or_else(|| anyhow::anyhow!("Unknown device"))?;
    anyhow::ensure!(busy(address, true), "Already connected or connecting");
    let attempt = uuid::Uuid::new_v4();
    set_state(address, Some(State::Connecting));
    let engine = Arc::downgrade(engine);
    let inner = handle.clone();
    handle.spawn(async move {
        match platform::dial(address).await {
            Some((reader, writer)) => match engine.upgrade() {
                Some(engine) => {
                    attach(&engine, address, reader, writer, inner, true, Some(attempt));
                    set_state(address, Some(State::Connected));
                }
                None => {
                    busy(address, false);
                }
            },
            None => {
                busy(address, false);
                set_state(
                    address,
                    Some(State::Failed(
                        "It didn't answer. Check that OneConnect is open on it with Bluetooth on."
                            .into(),
                    )),
                );
            }
        }
    });
    Ok(attempt.to_string())
}

pub async fn monitor(engine: Weak<Engine>) {
    if !platform::AVAILABLE {
        return;
    }
    if let Some(strong) = engine.upgrade() {
        strong.set_dual_links(dual_links(&crate::channels::settings()));
    }
    platform::listen(engine.clone(), tokio::runtime::Handle::current());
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
        let standby = strong.dual_links();
        drop(strong);
        if !enabled() || (!missing && !standby) {
            continue;
        }
        let known = known();
        for device in platform::paired_devices().await {
            // With everyone reachable, only keep the known OneConnect devices linked.
            if !missing && !known.contains(&device.address) {
                continue;
            }
            if !busy(device.address, true) {
                continue;
            }
            let Some(engine) = engine.upgrade() else {
                return;
            };
            let handle = tokio::runtime::Handle::current();
            match platform::dial(device.address).await {
                Some((reader, writer)) => {
                    attach(&engine, device.address, reader, writer, handle, true, None)
                }
                None => {
                    busy(device.address, false);
                }
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::Device;
    use oneconnect_core::Engine;
    use std::{io, sync::Weak};
    use windows_sys::{
        core::GUID,
        Win32::{
            Devices::Bluetooth::{
                BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice,
                AF_BTH, BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BTHPROTO_RFCOMM,
                NS_BTH, SOCKADDR_BTH,
            },
            Networking::WinSock::{
                accept, bind, closesocket, connect, getsockname, listen as listen_on, recv, send,
                socket, WSASetServiceW, WSAStartup, CSADDR_INFO, INVALID_SOCKET,
                RNRSERVICE_REGISTER, SOCKADDR, SOCKET, SOCKET_ADDRESS, SOCK_STREAM, WSADATA,
                WSAQUERYSETW,
            },
        },
    };

    pub const AVAILABLE: bool = true;
    /// Any free RFCOMM channel (`BT_PORT_ANY`).
    const ANY_PORT: u32 = u32::MAX;

    pub(super) fn service() -> GUID {
        GUID::from_u128(0x4f6e6543_6f6e_6e65_6374_000000000b7e)
    }

    fn startup() {
        // SAFETY: Winsock startup with a valid structure; repeated calls are counted.
        unsafe {
            let mut data: WSADATA = std::mem::zeroed();
            WSAStartup(0x0202, &mut data);
        }
    }

    /// Devices paired in Windows' Bluetooth settings.
    pub async fn paired_devices() -> Vec<Device> {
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
                        let end = info
                            .szName
                            .iter()
                            .position(|c| *c == 0)
                            .unwrap_or(info.szName.len());
                        found.push(Device {
                            address: info.Address.Anonymous.ullLong,
                            name: String::from_utf16_lossy(&info.szName[..end]),
                        });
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
            // SAFETY: the socket came from socket() or accept() and is closed once.
            unsafe { closesocket(self.0 .0) };
        }
    }

    /// RFCOMM to OneConnect's service on one device; Windows looks the channel up.
    pub async fn dial(address: u64) -> Option<(Socket, Owner)> {
        tokio::task::spawn_blocking(move || {
            startup();
            // SAFETY: plain Winsock calls with valid structures.
            unsafe {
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

    /// Accepts phones that dial this PC, advertised in Windows' SDP database
    /// under OneConnect's UUID for as long as the service runs.
    pub fn listen(engine: Weak<Engine>, handle: tokio::runtime::Handle) {
        let _ = std::thread::Builder::new()
            .name("oneconnect-bluetooth".into())
            .spawn(move || {
                startup();
                // SAFETY: plain Winsock calls; every pointer outlives the call it is passed to.
                unsafe {
                    let s = socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM as i32);
                    if s == INVALID_SOCKET {
                        return;
                    }
                    let mut addr = SOCKADDR_BTH {
                        addressFamily: AF_BTH,
                        btAddr: 0,
                        serviceClassId: std::mem::zeroed(),
                        port: ANY_PORT,
                    };
                    let mut len = std::mem::size_of::<SOCKADDR_BTH>() as i32;
                    let sockaddr = &mut addr as *mut SOCKADDR_BTH as *mut SOCKADDR;
                    if bind(s, sockaddr, len) != 0
                        || listen_on(s, 4) != 0
                        || getsockname(s, sockaddr, &mut len) != 0
                    {
                        closesocket(s);
                        return;
                    }
                    let mut name: Vec<u16> = "OneConnect\0".encode_utf16().collect();
                    let mut class = service();
                    let mut csa = CSADDR_INFO {
                        LocalAddr: SOCKET_ADDRESS {
                            lpSockaddr: sockaddr,
                            iSockaddrLength: len,
                        },
                        RemoteAddr: SOCKET_ADDRESS {
                            lpSockaddr: std::ptr::null_mut(),
                            iSockaddrLength: 0,
                        },
                        iSocketType: SOCK_STREAM,
                        iProtocol: BTHPROTO_RFCOMM as i32,
                    };
                    let mut query: WSAQUERYSETW = std::mem::zeroed();
                    query.dwSize = std::mem::size_of::<WSAQUERYSETW>() as u32;
                    query.lpszServiceInstanceName = name.as_mut_ptr();
                    query.lpServiceClassId = &mut class;
                    query.dwNameSpace = NS_BTH;
                    query.dwNumberOfCsAddrs = 1;
                    query.lpcsaBuffer = &mut csa;
                    if WSASetServiceW(&query, RNRSERVICE_REGISTER, 0) != 0 {
                        closesocket(s);
                        return;
                    }
                    loop {
                        let mut peer: SOCKADDR_BTH = std::mem::zeroed();
                        let mut peer_len = std::mem::size_of::<SOCKADDR_BTH>() as i32;
                        let c = accept(
                            s,
                            &mut peer as *mut SOCKADDR_BTH as *mut SOCKADDR,
                            &mut peer_len,
                        );
                        if c == INVALID_SOCKET {
                            break;
                        }
                        let Some(engine) = engine.upgrade() else {
                            closesocket(c);
                            break;
                        };
                        if !super::enabled() {
                            closesocket(c);
                            continue;
                        }
                        super::attach(
                            &engine,
                            peer.btAddr,
                            Socket(c),
                            Owner(Socket(c)),
                            handle.clone(),
                            false,
                            None,
                        );
                    }
                }
            });
    }
}

#[cfg(target_os = "linux")]
mod platform {
    //! BlueZ: OneConnect registers a profile for its UUID (BlueZ adds the SDP
    //! record and listens). Asking a paired device to connect the profile, or
    //! a phone dialing in, hands over a connected RFCOMM socket.
    use super::Device;
    use oneconnect_core::Engine;
    use std::{
        collections::{HashMap, HashSet},
        fs::File,
        os::fd::OwnedFd,
        sync::{Mutex, OnceLock, Weak},
        time::Duration,
    };
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    pub const AVAILABLE: bool = true;
    const UUID: &str = "4f6e6543-6f6e-6e65-6374-000000000b7e";
    const PATH: &str = "/app/oneconnect/bluetooth";

    /// Devices this PC is dialing; a connection from any other is incoming.
    static DIALING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    static INCOMING: OnceLock<(Weak<Engine>, tokio::runtime::Handle)> = OnceLock::new();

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
            let device = device.to_string();
            let fd: OwnedFd = fd.into();
            let ours = DIALING
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .is_some_and(|d| d.contains(&device));
            if ours {
                let _ = self.sockets.send((device, fd));
                return;
            }
            let Some((engine, handle)) = INCOMING.get() else {
                return;
            };
            let (Some(engine), true) = (engine.upgrade(), super::enabled()) else {
                return;
            };
            let address = address_of(&device).unwrap_or_default();
            let file = File::from(fd);
            if let Ok(reader) = file.try_clone() {
                super::attach(&engine, address, reader, file, handle.clone(), false, None);
            }
        }
        fn request_disconnection(&self, _device: ObjectPath<'_>) {}
        fn release(&self) {}
    }

    /// `/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF` → the address as a number.
    fn address_of(path: &str) -> Option<u64> {
        let tail = path.rsplit('/').next()?.strip_prefix("dev_")?;
        u64::from_str_radix(&tail.replace('_', ""), 16).ok()
    }

    struct Bluez {
        connection: zbus::Connection,
        sockets: tokio::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<(String, OwnedFd)>>,
    }
    static BLUEZ: tokio::sync::OnceCell<Option<Bluez>> = tokio::sync::OnceCell::const_new();

    async fn bluez() -> Option<&'static Bluez> {
        BLUEZ
            .get_or_init(|| async {
                let connection = zbus::Connection::system().await.ok()?;
                let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
                connection
                    .object_server()
                    .at(PATH, Profile { sockets: tx })
                    .await
                    .ok()?;
                // No Role: BlueZ both listens (with an SDP record) and dials for this profile.
                let options: HashMap<&str, Value<'_>> = HashMap::from([
                    ("Name", Value::from("OneConnect")),
                    ("AutoConnect", Value::from(false)),
                    ("RequireAuthentication", Value::from(true)),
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
            })
            .await
            .as_ref()
    }

    pub fn listen(engine: Weak<Engine>, handle: tokio::runtime::Handle) {
        let _ = INCOMING.set((engine, handle.clone()));
        handle.spawn(async {
            let _ = bluez().await;
        });
    }

    /// Paired devices: address, object path and the name the system shows.
    async fn devices() -> Vec<(Device, OwnedObjectPath)> {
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
                let text = |key: &str| {
                    device
                        .get(key)
                        .and_then(|v| String::try_from(v.clone()).ok())
                };
                let paired = device
                    .get("Paired")
                    .and_then(|v| bool::try_from(v.clone()).ok())
                    .unwrap_or(false);
                let address = text("Address")?;
                let number = u64::from_str_radix(&address.replace(':', ""), 16).ok()?;
                let name = text("Alias").or_else(|| text("Name")).unwrap_or(address);
                paired.then_some((
                    Device {
                        address: number,
                        name,
                    },
                    path,
                ))
            })
            .take(16)
            .collect()
    }

    pub async fn paired_devices() -> Vec<Device> {
        devices()
            .await
            .into_iter()
            .map(|(device, _)| device)
            .collect()
    }

    pub async fn dial(address: u64) -> Option<(File, File)> {
        let bluez = bluez().await?;
        let (_, path) = devices()
            .await
            .into_iter()
            .find(|(d, _)| d.address == address)?;
        let path = path.as_str().to_owned();
        DIALING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_or_insert_with(HashSet::new)
            .insert(path.clone());
        let result = async {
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
            if device != path {
                return None;
            }
            let file = File::from(fd);
            let reader = file.try_clone().ok()?;
            Some((reader, file))
        }
        .await;
        if let Some(dialing) = DIALING.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
            dialing.remove(&path);
        }
        result
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::Device;
    use oneconnect_core::Engine;
    use std::sync::Weak;
    pub const AVAILABLE: bool = false;
    pub async fn paired_devices() -> Vec<Device> {
        vec![]
    }
    pub async fn dial(_: u64) -> Option<(std::fs::File, std::fs::File)> {
        None
    }
    pub fn listen(_: Weak<Engine>, _: tokio::runtime::Handle) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_read_and_print_as_the_system_shows_them() {
        assert_eq!(address_text(0x00_1A_7D_DA_71_13), "00:1A:7D:DA:71:13");
        assert_eq!(parse_address("00:1A:7D:DA:71:13"), Some(0x001A7DDA7113));
        assert_eq!(parse_address("00:1A:7D:DA:71"), None);
        assert_eq!(parse_address("00:1A:7D:DA:71:1G"), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_service_guid_is_the_engines_uuid() {
        let guid = platform::service();
        let text = format!(
            "{:08x}{:04x}{:04x}{}",
            guid.data1,
            guid.data2,
            guid.data3,
            guid.data4
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        assert_eq!(text, oneconnect_core::BLUETOOTH_UUID.replace('-', ""));
    }
}
