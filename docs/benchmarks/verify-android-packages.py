"""Verify real package bytes, both JNI copies and every native LOAD segment."""
# SPDX-License-Identifier: GPL-3.0-only
import datetime
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import zipfile

root = Path(__file__).resolve().parents[2]
sha256 = lambda data: hashlib.sha256(data).hexdigest()
artifacts = []
for relative in ["apps/android/app/build/outputs/apk/debug/app-debug.apk", "apps/android/app/build/outputs/bundle/release/app-release.aab"]:
    file = root / relative
    native = []
    rust_abis = set()
    with zipfile.ZipFile(file) as package:
        for name in package.namelist():
            if not name.endswith(".so"):
                continue
            data = package.read(name)
            assert len(data) >= 64 and data[:5] == b"\x7fELF\x02" and data[5] in (1, 2), name
            endian = "<" if data[5] == 1 else ">"
            phoff = struct.unpack_from(endian + "Q", data, 32)[0]
            entsize, count = struct.unpack_from(endian + "HH", data, 54)
            assert entsize >= 56 and phoff + entsize * count <= len(data), name
            alignments = []
            for index in range(count):
                header = phoff + index * entsize
                if struct.unpack_from(endian + "I", data, header)[0] != 1:
                    continue
                offset, address = struct.unpack_from(endian + "QQ", data, header + 8)
                alignment = struct.unpack_from(endian + "Q", data, header + 48)[0]
                assert alignment >= 16384 and alignment & (alignment - 1) == 0, name
                assert offset % 16384 == address % 16384, name
                alignments.append(alignment)
            assert alignments, name
            digest = sha256(data)
            if name.endswith("/liboneconnect_android.so"):
                abi = name.split("/")[-2]
                assert digest == sha256((root / "apps/android/app/src/main/jniLibs" / abi / "liboneconnect_android.so").read_bytes()), f"Stale packaged JNI: {abi}"
                rust_abis.add(abi)
            native.append({"entry": name, "bytes": len(data), "sha256": digest, "loadAlignments": alignments})
    assert rust_abis == {"arm64-v8a", "x86_64"}
    artifacts.append({"path": relative, "bytes": file.stat().st_size, "sha256": sha256(file.read_bytes()), "native": native})

sdk = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
if not sdk and os.name == "nt":
    sdk = str(Path(os.environ["LOCALAPPDATA"]) / "Android/Sdk")
assert sdk, "Set ANDROID_HOME to the pinned Android SDK."
zipalign = Path(sdk) / "build-tools/36.0.0" / ("zipalign.exe" if os.name == "nt" else "zipalign")
subprocess.run([str(zipalign), "-c", "-P", "16", "4", str(root / artifacts[0]["path"])], check=True)
revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
runtime_dirty = subprocess.run(["git", "diff", "--quiet", "HEAD", "--", "apps", "crates", "Cargo.lock"], cwd=root).returncode != 0
report = {"sourceRevision": revision, "runtimeSourceDirty": runtime_dirty,
          "recordedAtUtc": datetime.datetime.now(datetime.timezone.utc).isoformat(), "artifacts": artifacts,
          "allNativeLoadSegmentsAtLeast16KiB": True, "packagedJniMatchesSource": True, "apk16KiBZipAlignment": True}
output = root / ".artifacts/android-package-verification.json"
output.parent.mkdir(exist_ok=True)
output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
print(json.dumps({"passed": True, "sourceRevision": revision, "runtimeSourceDirty": runtime_dirty,
                  "output": str(output), "artifacts": [{key: value for key, value in item.items() if key != "native"} for item in artifacts]}, indent=2))
