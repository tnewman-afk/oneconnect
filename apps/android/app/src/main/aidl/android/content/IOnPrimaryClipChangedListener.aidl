package android.content;

/**
 * Android's own clipboard callback, which the SDK leaves out. Declared here to
 * compile against; on a device the system's class of this name is used.
 */
oneway interface IOnPrimaryClipChangedListener {
    void dispatchPrimaryClipChanged();
}
