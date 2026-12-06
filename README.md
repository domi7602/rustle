# Rustle — Dateimanager (Rust + Slint)

Rustle ist ein nativer Dateimanager für Android zum Durchsuchen, Organisieren und Öffnen lokaler Dateien. Die UI läuft komplett in
Rust/Slint über eine `NativeActivity`; Kotlin ist nur die JNI-Brücke für
Android-spezifische Aktionen (Berechtigung, Datei öffnen).

## Schnellüberblick

Rustle ist für die lokale Dateiverwaltung gedacht. Du kannst Ordner durchsuchen, Dateien suchen, verschieben und kopieren, ohne dafür einen Cloud-Dienst zu benötigen. Androids Speicherregeln bleiben dabei bestehen: App-private Verzeichnisse und bestimmte geschützte Pfade können nicht frei gelesen werden.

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
NDK 27.2.12479018. `local.properties` zeigt auf das SDK. Unter Arch/CachyOS:

```bash
sudo pacman -S --needed jdk17-openjdk android-tools
cargo install cargo-ndk
```

Das Android SDK installierst du über Android Studio oder das AUR-Paket
`android-sdk`; `android-tools` liefert `adb`.

**Installation:** Auf MIUI/HyperOS kann `adb install` mit
`INSTALL_FAILED_USER_RESTRICTED` blockiert werden. Die Release-APK dann nach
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


## Erste Schritte und Sicherheit

Nach der Installation die von Android angeforderte Speicherfreigabe prüfen. Ab Android 11 ist für die umfassende Dateiverwaltung die Sonderberechtigung „Zugriff auf alle Dateien“ vorgesehen. Erteile sie bewusst; sie ist kein Root-Zugang. Dateilöschungen und Verschiebeaktionen zuerst mit entbehrlichen Dateien ausprobieren.

## Entwicklung und Tests

Vor Änderungen an der JNI-Brücke oder der UI [AGENTS.md](AGENTS.md) lesen. Auf einem echten Gerät insbesondere verweigerte Speicherfreigaben, Dateinamen mit Sonderzeichen, rekursive Suche, Kopieren/Verschieben sowie die Übergabe an externe Apps testen. Die Release-Variante verwendet laut Build-Anleitung einen Debug-Schlüssel und ist nicht für einen Produktionsvertrieb signiert.

## Lizenz

Eine separate Lizenzdatei liegt derzeit nicht im Repository.
