-keepattributes *Annotation*
-keep class com.mitiok2002.notesp2p.nativebridge.** { *; }
-keep class ai.onnxruntime.** { *; }
-keep class * implements com.google.firebase.components.ComponentRegistrar {
  public <init>();
}
-keep class com.google.mlkit.vision.codescanner.** { *; }
