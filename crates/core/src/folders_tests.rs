// SPDX-License-Identifier: GPL-3.0-only
//! Folders between real engines on loopback: structure kept, one decision
//! per folder, nothing written outside the receive folder.
use super::*;

fn engine(root: &Path, name: &str, folders: bool) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        extra_features: if folders {
            vec!["files.folders".into()]
        } else {
            vec![]
        },
        ..Default::default()
    })
    .unwrap()
}
fn until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !predicate() {
        assert!(Instant::now() < deadline, "State did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) -> (String, String) {
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    for e in [a, b] {
        let request = e.snapshot().pairing_requests[0].id.clone();
        e.approve_pairing(&request).unwrap();
    }
    let (aid, bid) = (a.snapshot().local_device.id, b.snapshot().local_device.id);
    until(|| {
        a.snapshot()
            .peers
            .iter()
            .any(|p| p.id == bid && p.paired && p.capabilities.is_some())
            && b.snapshot()
                .peers
                .iter()
                .any(|p| p.id == aid && p.paired && p.online)
    });
    (aid, bid)
}
fn row(engine: &Engine, id: &str) -> Option<Transfer> {
    engine.snapshot().transfers.into_iter().find(|t| t.id == id)
}
/// Holiday/{beach.jpg, notes.txt, day 2/{map.png, deep/clip.bin}} and an empty folder.
fn holiday(root: &Path) -> PathBuf {
    let dir = root.join("Holiday");
    std::fs::create_dir_all(dir.join("day 2/deep")).unwrap();
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    std::fs::write(dir.join("beach.jpg"), vec![7u8; 200_000]).unwrap();
    std::fs::write(dir.join("notes.txt"), b"sunny").unwrap();
    std::fs::write(dir.join("day 2/map.png"), vec![3u8; 70_000]).unwrap();
    std::fs::write(dir.join("day 2/deep/clip.bin"), vec![9u8; 1]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hostname", dir.join("link")).unwrap();
    dir
}
fn files_under(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    let mut pending = vec![dir.to_path_buf()];
    while let Some(d) = pending.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((relative, std::fs::read(&path).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_folder_arrives_with_its_structure_and_a_clash_gets_a_new_name() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A", true);
    let b = engine(root.path(), "B", true);
    let (aid, bid) = pair(&a, &b);
    b.set_permission(&aid, "files", "allow").unwrap();
    let source = holiday(root.path());
    let received = root.path().join("B/received");
    std::fs::create_dir_all(received.join("Holiday")).unwrap();
    let id = a.send_folder(&bid, &source).unwrap();
    until(|| row(&a, &id).is_some_and(|t| t.status == "complete"));
    let folder = row(&b, &id).unwrap();
    assert_eq!(folder.status, "complete");
    assert_eq!(folder.file_name, "Holiday (1)");
    assert_eq!(folder.folder.as_deref(), Some(id.as_str()));
    assert_eq!(folder.transferred_bytes, folder.total_bytes);
    // Links and empty folders are not sent; everything else is identical.
    let expected: Vec<_> = files_under(&source)
        .into_iter()
        .filter(|(path, _)| path != "link")
        .collect();
    assert_eq!(files_under(&received.join("Holiday (1)")), expected);
    let children: Vec<Transfer> = b
        .snapshot()
        .transfers
        .into_iter()
        .filter(|t| t.folder.as_deref() == Some(id.as_str()) && t.id != id)
        .collect();
    assert_eq!(children.len(), 4);
    assert!(children
        .iter()
        .any(|t| t.file_name == "Holiday (1)/day 2/deep/clip.bin" && t.status == "complete"));
    assert!(a
        .snapshot()
        .transfers
        .iter()
        .any(|t| t.file_name == "Holiday/day 2/map.png" && t.status == "complete"));
    a.stop();
    b.stop();
}

#[test]
fn ask_each_time_asks_once_for_the_whole_folder() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A", true);
    let b = engine(root.path(), "B", true);
    let (aid, bid) = pair(&a, &b);
    b.set_permission(&aid, "files", "ask").unwrap();
    let id = a.send_folder(&bid, &holiday(root.path())).unwrap();
    until(|| b.snapshot().file_offers.len() == 1);
    let offer = b.snapshot().file_offers[0].clone();
    assert_eq!(
        (offer.id.as_str(), offer.file_name.as_str(), offer.files),
        (id.as_str(), "Holiday", Some(4))
    );
    // The sender learns the device is asking just after the question appears.
    until(|| row(&a, &id).is_some_and(|t| t.status == "waiting"));
    b.answer_file_offer(&id, true).unwrap();
    until(|| row(&a, &id).is_some_and(|t| t.status == "complete"));
    assert!(b.snapshot().file_offers.is_empty());
    assert_eq!(
        files_under(&root.path().join("B/received/Holiday")).len(),
        4
    );
    a.stop();
    b.stop();
}

#[test]
fn folders_go_only_to_devices_that_take_them_and_allow_files() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A", true);
    let old = engine(root.path(), "Old", false);
    let (aid, old_id) = pair(&a, &old);
    old.set_permission(&aid, "files", "allow").unwrap();
    let source = holiday(root.path());
    let error = a.send_folder(&old_id, &source).unwrap_err();
    assert!(
        error.to_string().contains("can’t receive folders"),
        "{error}"
    );
    let b = engine(root.path(), "B", true);
    let (aid, bid) = pair(&a, &b);
    b.set_permission(&aid, "files", "block").unwrap();
    let id = a.send_folder(&bid, &source).unwrap();
    until(|| row(&a, &id).is_some_and(|t| t.status == "failed"));
    assert_eq!(
        row(&a, &id).unwrap().error.as_deref(),
        Some(FILE_PERMISSION_DENIED)
    );
    assert!(!root.path().join("B/received/Holiday").exists());
    a.stop();
    old.stop();
    b.stop();
}

#[test]
fn folder_paths_cannot_leave_their_folder() {
    for bad in [
        "../x",
        "a/../../x",
        "/x",
        "a//b",
        "a/",
        "C:/x",
        "a\\b",
        "a/./b",
        "a/CON",
    ] {
        assert!(folders::segments(bad).is_err(), "{bad}");
    }
    assert_eq!(
        folders::segments("day 2/deep/clip.bin").unwrap(),
        ["day 2", "deep", "clip.bin"]
    );
    let deep = vec!["d"; 17].join("/");
    assert!(folders::segments(&deep).is_err());
}
