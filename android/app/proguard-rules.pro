# Preserve JNA and UniFFI generated native bindings for libbeats_android_ffi.so
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure {
    public <fields>;
}
-keep class uniffi.beats_android_ffi.** { *; }
-keep class * implements uniffi.beats_android_ffi.** { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**
