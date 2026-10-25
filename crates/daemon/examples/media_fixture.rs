// SPDX-License-Identifier: GPL-3.0-only
//! Generated silent WAV + state-output paths, for physical remote-control checks.
#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use windows::{
        core::HSTRING,
        Media::{
            Core::MediaSource,
            MediaPlaybackType,
            Playback::{MediaPlaybackItem, MediaPlayer},
        },
        Storage::StorageFile,
    };
    unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )?;
    }
    let mut args = std::env::args().skip(1);
    let source = std::fs::canonicalize(args.next().expect("WAV path"))?;
    let output = std::path::PathBuf::from(args.next().expect("State output path"));
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(
        source.to_string_lossy().trim_start_matches(r"\\?\"),
    ))?
    .join()?;
    let player = MediaPlayer::new()?;
    let item = MediaPlaybackItem::Create(&MediaSource::CreateFromStorageFile(&file)?)?;
    let metadata = item.GetDisplayProperties()?;
    metadata.SetType(MediaPlaybackType::Music)?;
    metadata
        .MusicProperties()?
        .SetTitle(&HSTRING::from("OneConnect test audio"))?;
    metadata
        .MusicProperties()?
        .SetArtist(&HSTRING::from("Generated silent fixture"))?;
    item.ApplyDisplayProperties(&metadata)?;
    player.SetSource(&item)?;
    player.SetIsLoopingEnabled(true)?;
    player.CommandManager()?.SetIsEnabled(true)?;
    let controls = player.SystemMediaTransportControls()?;
    controls.SetIsEnabled(true)?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    let display = controls.DisplayUpdater()?;
    display.SetType(MediaPlaybackType::Music)?;
    display
        .MusicProperties()?
        .SetTitle(&HSTRING::from("OneConnect test audio"))?;
    display
        .MusicProperties()?
        .SetArtist(&HSTRING::from("Generated silent fixture"))?;
    display.Update()?;
    player.Play()?;
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(600) {
        let playback = player.PlaybackSession()?;
        std::fs::write(
            &output,
            serde_json::to_vec(&serde_json::json!({
                "state": playback.PlaybackState()?.0,
                "positionMs": playback.Position()?.Duration / 10000,
            }))?,
        )?;
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    player.Pause()?;
    player.Close()?;
    unsafe {
        windows::Win32::System::WinRT::RoUninitialize();
    }
    Ok(())
}
#[cfg(not(windows))]
fn main() {
    eprintln!("This physical-test media fixture uses Windows media sessions.");
}
