package app.oneconnect.android;

/** Hears of text copied in any app while the helper watches (PhoneHelper.kt). */
oneway interface IClipboardWatcher {
    void copied(String text) = 1;
}
