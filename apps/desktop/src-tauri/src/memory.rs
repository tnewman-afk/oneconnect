// SPDX-License-Identifier: GPL-3.0-only
//! Best-effort browser residency hints. Native connections/queues remain independent.
use tauri::Manager;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings3, ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows_core::Interface;

/// An installed app, not a browser: no browser context menu (OneConnect shows
/// its own native menus), no developer tools, and no browser keys such as
/// reload, print or find. Editing keys (copy, paste, undo) keep working.
pub fn lock_down(view: &tauri::WebviewWindow) {
    let _ = view.with_webview(move |platform| unsafe {
        let Ok(settings) = platform
            .controller()
            .CoreWebView2()
            .and_then(|core| core.Settings())
        else {
            return;
        };
        let _ = settings.SetAreDefaultContextMenusEnabled(false);
        let _ = settings.SetAreDevToolsEnabled(false);
        if let Ok(keys) = settings.cast::<ICoreWebView2Settings3>() {
            let _ = keys.SetAreBrowserAcceleratorKeysEnabled(false);
        }
    });
}

pub fn set_active(window: &tauri::Window, active: bool) {
    let Some(view) = window.get_webview_window(window.label()) else {
        return;
    };
    // Tauri dispatches this callback on the webview thread. No COM references
    // leave that thread, and older runtimes without this interface keep working.
    let _ = view.with_webview(move |platform| unsafe {
        let Ok(core) = platform.controller().CoreWebView2() else {
            return;
        };
        let Ok(memory) = core.cast::<ICoreWebView2_19>() else {
            return;
        };
        let level = if active {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        };
        let _ = memory.SetMemoryUsageTargetLevel(level);
    });
}
