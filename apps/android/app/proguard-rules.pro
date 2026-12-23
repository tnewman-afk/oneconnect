-keep class app.oneconnect.android.NativeBridge { *; }
# Shizuku starts this class by name in its own process.
-keep class app.oneconnect.android.PhoneHelper { public <init>(...); }
# Android's own class is used on the device, so ours must keep its name.
-keep class android.content.IOnPrimaryClipChangedListener** { *; }
