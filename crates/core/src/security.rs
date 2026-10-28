// SPDX-License-Identifier: GPL-3.0-only
//! TLS proves possession of a device key. An unknown key has no application
//! authority until users compare the TLS-bound code and approve on BOTH devices.
use anyhow::{ensure, Context, Result};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
    DigitallySignedStruct, DistinguishedName, SignatureScheme,
};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::Arc};

pub(crate) struct Identity {
    pub cert: CertificateDer<'static>,
    pub key: Vec<u8>,
    pub id: String,
}
/// Identity bytes for a platform keystore adapter. Never serialize or log the key.
pub struct IdentityMaterial {
    pub certificate_der: Vec<u8>,
    pub private_key_pkcs8: Vec<u8>,
}
pub fn create_identity() -> Result<IdentityMaterial> {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519)?;
    let cert = rcgen::CertificateParams::new(vec!["oneconnect.local".into()])?.self_signed(&key)?;
    Ok(IdentityMaterial {
        certificate_der: cert.der().to_vec(),
        private_key_pkcs8: key.serialize_der(),
    })
}
impl Identity {
    pub fn from_material(certificate: Vec<u8>, key: Vec<u8>) -> Result<Self> {
        check_cert(&CertificateDer::from(certificate.clone())).map_err(anyhow::Error::msg)?;
        let identity = Self {
            id: fingerprint(&certificate),
            cert: certificate.into(),
            key,
        };
        identity.server()?;
        Ok(identity)
    }
    pub fn load(dir: &Path) -> Result<Self> {
        secure_directory(dir)?;
        let cert_path = dir.join("identity.der");
        let key_path = dir.join("identity.key");
        let (cert, key) = if cert_path.exists() || key_path.exists() {
            // Fail closed on a partial identity; never silently change a device key.
            (
                std::fs::read(&cert_path).context("Read device certificate")?,
                unprotect_key(
                    dir,
                    &key_path,
                    &std::fs::read(&key_path).context("Read device key")?,
                )?,
            )
        } else {
            let material = create_identity()?;
            let der = material.certificate_der;
            let secret = material.private_key_pkcs8;
            private_write(&key_path, &protect_key(dir, &secret)?)?;
            private_write(&cert_path, &der)?;
            (der, secret)
        };
        check_cert(&CertificateDer::from(cert.clone())).map_err(anyhow::Error::msg)?;
        let id = fingerprint(&cert);
        Ok(Self {
            cert: cert.into(),
            key,
            id,
        })
    }
    pub fn server(&self) -> Result<Arc<rustls::ServerConfig>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_client_cert_verifier(Arc::new(DeviceVerifier))
            .with_single_cert(
                vec![self.cert.clone()],
                PrivatePkcs8KeyDer::from(self.key.clone()).into(),
            )?;
        cfg.alpn_protocols = vec![crate::protocol::ALPN.to_vec()];
        cfg.max_early_data_size = 0;
        Ok(Arc::new(cfg))
    }
    pub fn client(&self) -> Result<Arc<rustls::ClientConfig>> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(DeviceVerifier))
            .with_client_auth_cert(
                vec![self.cert.clone()],
                PrivatePkcs8KeyDer::from(self.key.clone()).into(),
            )?;
        cfg.alpn_protocols = vec![crate::protocol::ALPN.to_vec()];
        cfg.enable_early_data = false;
        Ok(Arc::new(cfg))
    }
}
pub(crate) fn fingerprint(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn check_cert(cert: &CertificateDer<'_>) -> std::result::Result<(), rustls::Error> {
    if cert.len() > 4096 {
        return Err(rustls::Error::General(
            "Device certificate too large".into(),
        ));
    }
    let (remaining, x509) = x509_parser::parse_x509_certificate(cert.as_ref())
        .map_err(|_| rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
    if !remaining.is_empty() || !x509.validity().is_valid() {
        return Err(rustls::Error::InvalidCertificate(
            rustls::CertificateError::Expired,
        ));
    }
    Ok(())
}
#[derive(Debug)]
struct DeviceVerifier;
impl ServerCertVerifier for DeviceVerifier {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        if !intermediates.is_empty() {
            return Err(rustls::Error::General(
                "Unexpected certificate chain".into(),
            ));
        }
        check_cert(cert)?;
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
impl ClientCertVerifier for DeviceVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        cert: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> std::result::Result<ClientCertVerified, rustls::Error> {
        if !intermediates.is_empty() {
            return Err(rustls::Error::General(
                "Unexpected certificate chain".into(),
            ));
        }
        check_cert(cert)?;
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        ServerCertVerifier::verify_tls12_signature(self, m, c, d)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        ServerCertVerifier::verify_tls13_signature(self, m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        ServerCertVerifier::supported_verify_schemes(self)
    }
}

pub fn secure_directory(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    ensure!(
        !std::fs::symlink_metadata(path)?.file_type().is_symlink(),
        "Storage directory cannot be a symlink"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        ensure!(
            std::fs::metadata(path)?.uid() == unsafe { libc::geteuid() },
            "Storage directory must belong to the current user"
        );
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(windows)]
    {
        // Keep a no-delete-sharing handle open until all children are protected.
        // Updating only the directory leaves old explicit child-file ACLs intact.
        let directory = windows_storage_handle(path, true)?;
        let mut files = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let metadata = std::fs::symlink_metadata(entry.path())?;
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes()
                    & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                    == 0,
                "Private storage cannot contain reparse points"
            );
            ensure!(
                metadata.is_file(),
                "Private storage must contain only regular files"
            );
            files.push(windows_storage_handle(&entry.path(), false)?);
        }
        // Validate every child before applying an inheritable directory ACL:
        // Windows otherwise propagates it to an unchecked hard-link target.
        protect_windows_storage_handle(&directory, true)?;
        for file in files {
            protect_windows_storage_handle(&file, false)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
struct LocalAllocation(*mut std::ffi::c_void);
#[cfg(windows)]
impl Drop for LocalAllocation {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::LocalFree(self.0) };
    }
}

/// Open the object itself rather than following a symlink or junction. Retaining
/// the handle also prevents another process from replacing it during hardening.
#[cfg(windows)]
fn windows_storage_handle(path: &Path, directory: bool) -> Result<std::fs::File> {
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{
            CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            READ_CONTROL, WRITE_DAC,
        },
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            READ_CONTROL | WRITE_DAC,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    ensure!(
        handle != INVALID_HANDLE_VALUE,
        "Open private storage object"
    );
    let file = unsafe { std::fs::File::from_raw_handle(handle) };
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    ensure!(
        unsafe { GetFileInformationByHandle(handle, &mut info) } != 0,
        "Inspect private storage object"
    );
    ensure!(
        info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "Private storage cannot contain reparse points"
    );
    ensure!(
        (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) == directory,
        "Invalid private storage object type"
    );
    ensure!(
        directory || info.nNumberOfLinks == 1,
        "Private storage files cannot have multiple hard links"
    );
    verify_windows_storage_owner(&file)?;
    Ok(file)
}

#[cfg(windows)]
fn verify_windows_storage_owner(file: &std::fs::File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
        TokenOwner, OWNER_SECURITY_INFORMATION,
    };
    let handle = file.as_raw_handle();
    let mut owner = std::ptr::null_mut();
    let mut descriptor = std::ptr::null_mut();
    let status = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    let _owner_descriptor = LocalAllocation(descriptor);
    ensure!(status == 0, "Read private storage owner");
    ensure!(!owner.is_null(), "Private storage has no owner");
    let owner = sid_string(owner)?;
    let user = current_user_sid()?;
    // Elevated Windows processes can create objects owned by their token's
    // default owner (usually Administrators), rather than TokenUser.
    let default_owner = process_token_sid(
        unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() },
        TokenOwner,
    )?;
    ensure!(
        owner == user || owner == default_owner,
        "Private storage must belong to the current Windows user"
    );
    Ok(())
}

#[cfg(windows)]
fn protect_windows_storage_handle(file: &std::fs::File, directory: bool) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::{
        Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SetSecurityInfo, SE_FILE_OBJECT,
        },
        GetSecurityDescriptorDacl, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    };
    let handle = file.as_raw_handle();
    let user = current_user_sid()?;
    let flags = if directory { "OICI" } else { "" };
    let sddl: Vec<u16> = format!("D:P(A;{flags};FA;;;{user})")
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
        "Create private storage security descriptor"
    );
    let descriptor = LocalAllocation(descriptor);
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl = std::ptr::null_mut();
    ensure!(
        unsafe { GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted) }
            != 0
            && present != 0
            && !dacl.is_null(),
        "Read private storage access list"
    );
    ensure!(
        unsafe {
            SetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        } == 0,
        "Protect private storage permissions"
    );
    Ok(())
}
pub(crate) fn private_write(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}
pub(crate) fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().context("Storage path has no parent")?;
    let temporary = parent.join(format!("state-{}.tmp", uuid::Uuid::new_v4()));
    private_write(&temporary, data)?;
    let result = (|| -> Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::{
                MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            };
            let source: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
            let destination: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            ensure!(
                unsafe {
                    MoveFileExW(
                        source.as_ptr(),
                        destination.as_ptr(),
                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                    )
                } != 0,
                "Persist paired devices"
            );
        }
        #[cfg(not(windows))]
        {
            std::fs::rename(&temporary, path)?;
            std::fs::File::open(parent)?.sync_all()?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    result
}
#[cfg(windows)]
fn protect_key(_dir: &Path, secret: &[u8]) -> Result<Vec<u8>> {
    protect(secret)
}
#[cfg(windows)]
fn unprotect_key(_dir: &Path, _path: &Path, stored: &[u8]) -> Result<Vec<u8>> {
    unprotect(stored)
}
/// Sealed by the Secret Service where there is one; a private file otherwise.
#[cfg(target_os = "linux")]
fn protect_key(dir: &Path, secret: &[u8]) -> Result<Vec<u8>> {
    match crate::keyring::wrapping_key(dir, true) {
        Ok(Some(wrapping)) => crate::keyring::seal(&wrapping, secret),
        _ => Ok(secret.to_vec()),
    }
}
#[cfg(target_os = "linux")]
fn unprotect_key(dir: &Path, path: &Path, stored: &[u8]) -> Result<Vec<u8>> {
    if crate::keyring::is_sealed(stored) {
        let wrapping = crate::keyring::wrapping_key(dir, false)?
            .context("OneConnect's device key is protected by your keyring, which isn't available. Sign in to your desktop and try again.")?;
        return crate::keyring::open(&wrapping, stored);
    }
    // A key from before keyring protection: seal it now, keeping the same key.
    if let Ok(Some(wrapping)) = crate::keyring::wrapping_key(dir, true) {
        if let Ok(sealed) = crate::keyring::seal(&wrapping, stored) {
            let _ = atomic_write(path, &sealed);
        }
    }
    Ok(stored.to_vec())
}
#[cfg(not(any(windows, target_os = "linux")))]
fn protect_key(_dir: &Path, secret: &[u8]) -> Result<Vec<u8>> {
    Ok(secret.to_vec())
}
#[cfg(not(any(windows, target_os = "linux")))]
fn unprotect_key(_dir: &Path, _path: &Path, stored: &[u8]) -> Result<Vec<u8>> {
    Ok(stored.to_vec())
}
#[cfg(windows)]
fn protect(v: &[u8]) -> Result<Vec<u8>> {
    crypt(v, true)
}
#[cfg(windows)]
fn unprotect(v: &[u8]) -> Result<Vec<u8>> {
    crypt(v, false)
}
#[cfg(windows)]
fn crypt(v: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: v.len() as u32,
            pbData: v.as_ptr() as *mut u8,
        };
        let mut output: CRYPT_INTEGER_BLOB = std::mem::zeroed();
        let ok = if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        ensure!(ok != 0, "Protect/unprotect device key failed");
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as *mut _);
        Ok(result)
    }
}
#[cfg(windows)]
pub fn current_user_sid() -> Result<String> {
    process_handle_sid(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() })
}
#[cfg(windows)]
pub fn process_user_sid(process_id: u32) -> Result<String> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    ensure!(!process.is_null(), "Read background service owner");
    let result = process_handle_sid(process);
    unsafe { CloseHandle(process) };
    result
}
#[cfg(windows)]
fn process_handle_sid(process: windows_sys::Win32::Foundation::HANDLE) -> Result<String> {
    process_token_sid(process, windows_sys::Win32::Security::TokenUser)
}
#[cfg(windows)]
fn process_token_sid(
    process: windows_sys::Win32::Foundation::HANDLE,
    information: windows_sys::Win32::Security::TOKEN_INFORMATION_CLASS,
) -> Result<String> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TokenOwner, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER},
        System::Threading::OpenProcessToken,
    };
    unsafe {
        let mut token = std::ptr::null_mut();
        ensure!(
            OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0,
            "Open user token failed"
        );
        let mut len = 0;
        GetTokenInformation(token, information, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        let ok = GetTokenInformation(token, information, buf.as_mut_ptr().cast(), len, &mut len);
        CloseHandle(token);
        ensure!(ok != 0, "Read user token failed");
        let sid = if information == TokenOwner {
            (*(buf.as_ptr().cast::<TOKEN_OWNER>())).Owner
        } else {
            (*(buf.as_ptr().cast::<TOKEN_USER>())).User.Sid
        };
        sid_string(sid)
    }
}
#[cfg(windows)]
fn sid_string(sid: windows_sys::Win32::Security::PSID) -> Result<String> {
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    let mut text = std::ptr::null_mut();
    ensure!(
        unsafe { ConvertSidToStringSidW(sid, &mut text) } != 0,
        "Read user SID failed"
    );
    let _allocation = LocalAllocation(text.cast());
    let mut length = 0;
    unsafe {
        while *text.add(length) != 0 {
            length += 1;
        }
        Ok(String::from_utf16(std::slice::from_raw_parts(
            text, length,
        ))?)
    }
}

#[cfg(all(test, windows))]
mod windows_storage_tests {
    use super::*;
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Win32::Security::{
        Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW,
            ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SE_FILE_OBJECT,
        },
        GetAce, GetSecurityDescriptorControl, GetSecurityDescriptorDacl, SetFileSecurityW,
        ACCESS_ALLOWED_ACE, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        SE_DACL_PROTECTED,
    };

    fn broad_fixture_acl(path: &Path, directory: bool) {
        let sid = current_user_sid().unwrap();
        let flags = if directory { "OICI" } else { "" };
        let sddl: Vec<u16> = format!("D:P(A;{flags};FA;;;WD)(A;{flags};FA;;;{sid})")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut descriptor = std::ptr::null_mut();
        assert_ne!(
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl.as_ptr(),
                    1,
                    &mut descriptor,
                    std::ptr::null_mut(),
                )
            },
            0
        );
        let descriptor = LocalAllocation(descriptor);
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        assert_ne!(
            unsafe {
                SetFileSecurityW(
                    wide.as_ptr(),
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    descriptor.0,
                )
            },
            0
        );
    }

    fn fixture_descriptor(path: &Path) -> LocalAllocation {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .unwrap();
        let mut descriptor = std::ptr::null_mut();
        assert_eq!(
            unsafe {
                GetSecurityInfo(
                    file.as_raw_handle(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut descriptor,
                )
            },
            0
        );
        LocalAllocation(descriptor)
    }

    fn fixture_acl_string(path: &Path) -> String {
        let descriptor = fixture_descriptor(path);
        let mut text = std::ptr::null_mut();
        assert_ne!(
            unsafe {
                ConvertSecurityDescriptorToStringSecurityDescriptorW(
                    descriptor.0,
                    1,
                    DACL_SECURITY_INFORMATION,
                    &mut text,
                    std::ptr::null_mut(),
                )
            },
            0
        );
        let _allocation = LocalAllocation(text.cast());
        let mut length = 0;
        unsafe {
            while *text.add(length) != 0 {
                length += 1;
            }
            String::from_utf16(std::slice::from_raw_parts(text, length)).unwrap()
        }
    }

    fn assert_only_current_user(path: &Path) {
        let descriptor = fixture_descriptor(path);
        let mut present = 0;
        let mut defaulted = 0;
        let mut dacl = std::ptr::null_mut();
        assert_ne!(
            unsafe {
                GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted)
            },
            0
        );
        assert_ne!(present, 0);
        assert!(!dacl.is_null());
        unsafe {
            assert_eq!((*dacl).AceCount, 1, "Old grants must be removed");
            let mut ace = std::ptr::null_mut();
            assert_ne!(GetAce(dacl, 0, &mut ace), 0);
            let ace = &*ace.cast::<ACCESS_ALLOWED_ACE>();
            assert_eq!(ace.Header.AceType, 0); // ACCESS_ALLOWED_ACE_TYPE
            assert_eq!(
                ace.Mask,
                windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS
            );
            let sid = (&ace.SidStart as *const u32).cast_mut().cast();
            assert_eq!(sid_string(sid).unwrap(), current_user_sid().unwrap());
        }
        let mut control = 0;
        let mut revision = 0;
        assert_ne!(
            unsafe { GetSecurityDescriptorControl(descriptor.0, &mut control, &mut revision) },
            0
        );
        assert_ne!(control & SE_DACL_PROTECTED, 0);
    }

    #[test]
    fn restart_removes_old_explicit_grants_from_existing_private_state() {
        let directory = tempfile::tempdir().unwrap();
        let storage = directory.path().join("state");
        let _identity = Identity::load(&storage).unwrap();
        std::fs::write(storage.join("trusted.json"), "{}").unwrap();
        std::fs::write(storage.join("name.txt"), "Test computer").unwrap();
        let parent_acl = fixture_acl_string(directory.path());
        broad_fixture_acl(&storage, true);
        for entry in std::fs::read_dir(&storage).unwrap() {
            broad_fixture_acl(&entry.unwrap().path(), false);
        }
        assert!(fixture_acl_string(&storage.join("trusted.json")).contains("WD"));
        let engine = crate::Engine::start(crate::EngineConfig {
            storage_dir: storage.clone(),
            receive_dir: directory.path().join("received"),
            bind_address: "127.0.0.1".into(),
            port: 0,
            ..Default::default()
        })
        .unwrap();
        engine.stop();
        assert_only_current_user(&storage);
        for entry in std::fs::read_dir(&storage).unwrap() {
            assert_only_current_user(&entry.unwrap().path());
        }
        assert_eq!(
            fixture_acl_string(directory.path()),
            parent_acl,
            "Parent ACL must stay unchanged"
        );
    }

    #[test]
    fn hard_linked_state_is_rejected_before_external_permissions_change() {
        let directory = tempfile::tempdir().unwrap();
        let storage = directory.path().join("state");
        std::fs::create_dir(&storage).unwrap();
        let target = directory.path().join("outside.txt");
        std::fs::write(&target, "external content").unwrap();
        broad_fixture_acl(&target, false);
        let original_acl = fixture_acl_string(&target);
        std::fs::hard_link(&target, storage.join("trusted.json")).unwrap();
        assert!(secure_directory(&storage)
            .unwrap_err()
            .to_string()
            .contains("hard links"));
        assert_eq!(fixture_acl_string(&target), original_acl);
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "external content"
        );
    }

    #[test]
    fn symlinked_state_is_rejected_without_following_the_target() {
        let directory = tempfile::tempdir().unwrap();
        let storage = directory.path().join("state");
        std::fs::create_dir(&storage).unwrap();
        let target = directory.path().join("outside.txt");
        std::fs::write(&target, "external content").unwrap();
        broad_fixture_acl(&target, false);
        let original_acl = fixture_acl_string(&target);
        if let Err(error) =
            std::os::windows::fs::symlink_file(&target, storage.join("trusted.json"))
        {
            if error.raw_os_error() == Some(1314) {
                eprintln!("Windows fixture symlink creation requires Developer Mode or a symlink privilege");
                return;
            }
            panic!("Create fixture symlink: {error}");
        }
        assert!(secure_directory(&storage).is_err());
        assert_eq!(fixture_acl_string(&target), original_acl);
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "external content"
        );
    }
}
