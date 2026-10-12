// SPDX-License-Identifier: GPL-3.0-only
//! Publish atomically without replacing a destination supplied by another job.
//! Android app SELinux policy prohibits hard links, even in private storage.
use std::{io, path::Path};

#[cfg(any(target_os = "android", target_os = "linux"))]
pub(crate) fn publish_no_clobber(source: &Path, destination: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(source.as_os_str().as_bytes()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Source path contains a null byte",
        )
    })?;
    let destination = CString::new(destination.as_os_str().as_bytes()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Destination path contains a null byte",
        )
    })?;
    // Direct syscall supports Android API 29, before the Bionic renameat2
    // symbol was exported. The kernel checks collision and renames atomically.
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "android", target_os = "linux")))]
pub(crate) fn publish_no_clobber(source: &Path, destination: &Path) -> io::Result<()> {
    std::fs::hard_link(source, destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_destination_is_preserved_and_success_publishes_exact_bytes() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("pending.part");
        let existing = root.path().join("existing.txt");
        let destination = root.path().join("new.txt");
        std::fs::write(&source, b"verified incoming bytes").unwrap();
        std::fs::write(&existing, b"existing user file").unwrap();
        assert_eq!(
            publish_no_clobber(&source, &existing).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read(&existing).unwrap(), b"existing user file");
        assert_eq!(std::fs::read(&source).unwrap(), b"verified incoming bytes");
        publish_no_clobber(&source, &destination).unwrap();
        assert_eq!(
            std::fs::read(&destination).unwrap(),
            b"verified incoming bytes"
        );
        #[cfg(any(target_os = "android", target_os = "linux"))]
        assert!(!source.exists());
    }
}
