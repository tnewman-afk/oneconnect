package app.oneconnect.android;

import app.oneconnect.android.IClipboardWatcher;

/**
 * What OneConnect asks of the process Shizuku runs for it as Android's shell
 * user. A fixed list of jobs about OneConnect itself, never a command line.
 */
interface IPhoneHelper {
    /** Called by Shizuku when the app goes away. */
    void destroy() = 16777114;
    /** Does one setup job by name. Empty when it is done, else why it isn't. */
    String setUp(String job) = 1;
    /** Reports copied text until called with null. False where Android won't allow it. */
    boolean watchClipboard(IClipboardWatcher watcher) = 2;
    /** Locks the screen. */
    boolean lockScreen() = 3;
    /** Opens a web address in the person's browser. */
    boolean openLink(String url) = 4;
    /** Switches to the OneConnect keyboard; returns the one in use before, or null. */
    String borrowKeyboard() = 5;
    /** Puts the person's own keyboard back. */
    boolean returnKeyboard(String previous) = 6;
    /**
     * Tells the helper which app process it serves. With keep, it starts the
     * connection service again when that process dies; without, it ends too.
     */
    void serve(IBinder app, boolean keep) = 7;
    /** OneConnect was turned off: ends its process once nothing uses it, then this one. */
    void end() = 8;
    /** Adds the on/off tile to Quick Settings. */
    boolean addTile() = 9;
}
