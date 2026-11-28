# Rustle — Dateimanager (Rust + Slint)

Neustart des nativen Dateiexplorers für Android. Die UI läuft komplett in
Rust/Slint über eine `NativeActivity`; Kotlin ist nur die JNI-Brücke für
Android-spezifische Aktionen (Berechtigung, Datei öffnen).

## Stack

- Android Gradle Plugin 8.7.3, Kotlin 2.0.21, compileSdk/targetSdk 35, minSdk 26
- Slint 1.10+ (`android-activity`-Backend, FemtovG-Renderer)
- Rust `cdylib` (`librustle.so`), Paket `com.rustle.explorer`

## Bauen

```bash
./build-android.sh          # Debug-APK
./build-android.sh release  # signierte Release-APK (Debug-Key, Thin-LTO)
ABIS=arm64-v8a ./build-android.sh release  # nur arm64, schneller
```

Toolchain: Rust + Android-Targets, JDK 17, SDK unter `~/Android/Sdk`,
NDK 27.2.12479018. `local.properties` zeigt auf das SDK.

**Installation:** `adb install` wird von MIUI/HyperOS mit
`INSTALL_FAILED_USER_RESTRICTED` blockiert. Die Release-APK daher nach
`/sdcard/Download/` pushen und auf dem Gerät über den Dateimanager
installieren — oder in den Entwickleroptionen „Installation über USB“
aktivieren. Die Speicherberechtigung lässt sich für Tests per
`adb shell appops set com.rustle.explorer MANAGE_EXTERNAL_STORAGE allow`
setzen.

## Funktionen (v0.1)

- Browsen im internen Speicher und auf SD-Karten
- Öffnen von Dateien über `content://` (FileProvider)
- Umbenennen, Löschen (mit Bestätigung), Kopieren/Ausschneiden + Einfügen
- Neuer Ordner, Details, Sortierung nach Name/Größe/Datum
- Rekursive Suche im aktuellen Ordner mit Live-Treffern
- Berechtigungs-Flow für `MANAGE_EXTERNAL_STORAGE` (Android 11+)

## Struktur

- `rust/ui/app.slint` — komplette Oberfläche
- `rust/src/lib.rs` — Slint-Verdrahtung, Zustand, Hintergrund-Jobs
- `rust/src/files.rs` — Dateisystem-Operationen, Suche, Formatierung
- `rust/src/platform.rs` — JNI-Brücke zu `AndroidBridge.kt`
- `app/src/main/java/com/rustle/explorer/` — NativeActivity + AndroidBridge
