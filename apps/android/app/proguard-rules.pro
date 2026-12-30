# JNA and the generated bindings find classes and fields by name.
-keep class com.sun.jna.** { *; }
-keep class * extends com.sun.jna.** { *; }
-keep class uniffi.bos_core.** { *; }
-dontwarn java.awt.**
