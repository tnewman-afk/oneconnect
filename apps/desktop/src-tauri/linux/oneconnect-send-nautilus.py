# SPDX-License-Identifier: GPL-3.0-only
# Nautilus (GNOME Files) menu item: right-click files › Send to OneConnect.
# Loaded by nautilus-python (package python3-nautilus or nautilus-python);
# without it this file is ignored.
import subprocess

from gi.repository import GObject, Nautilus


class OneConnectSend(GObject.GObject, Nautilus.MenuProvider):
    def get_file_items(self, *args):
        # Nautilus 43+ passes (files); older versions pass (window, files).
        files = args[-1]
        paths = [f.get_location().get_path() for f in files if not f.is_directory()]
        paths = [path for path in paths if path]
        if not paths:
            return []
        item = Nautilus.MenuItem(name="OneConnect::SendTo", label="Send to OneConnect",
                                 tip="Send the selected files to one of your devices")
        item.connect("activate", lambda *_: subprocess.Popen(["oneconnect-desktop", "--send", *paths]))
        return [item]
