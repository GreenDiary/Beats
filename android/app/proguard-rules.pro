# Preserve JNA and UniFFI generated native bindings for libbeats_android_ffi.so
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.beats_android_ffi.** { *; }
-keep class * implements uniffi.beats_android_ffi.** { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**
