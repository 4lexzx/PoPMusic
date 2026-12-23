# Nombres intactos: los registros de errores se entienden y nada que se busque
# por nombre se rompe.
-dontobfuscate

# Puente con el motor en Rust.
-keep class com.popmusic.app.core.PopCore { *; }

# NewPipe y su motor de JavaScript usan reflexión.
-keep class org.schabi.newpipe.extractor.** { *; }
-keep class org.mozilla.javascript.** { *; }
-keep class org.mozilla.classfile.ClassFileWriter
-keepattributes *Annotation*, Signature, InnerClasses, EnclosingMethod
-dontwarn org.mozilla.javascript.**
-dontwarn java.beans.**
-dontwarn javax.script.**
-dontwarn jdk.dynalink.**
-dontwarn com.google.re2j.**
-dontwarn org.jspecify.**
