# App-Regeln — `rustle/` (Rustle · `com.rustle.explorer`)

Rustle ist ein nativer Dateimanager. UI und Logik liegen in Rust/Slint,
Kotlin ist ausschließlich die Android-Brücke.

## Architektur-Invarianten

- **UI komplett Slint/Rust** (`rust/ui/app.slint` über `NativeActivity`).
  Kein Compose, keine Android-Widgets für den Bildschirminhalt.
- **Kotlin nur Brücke:** `MainActivity` (NativeActivity, lädt `librustle.so`)
  und `AndroidBridge` (Berechtigung, `openFile` via FileProvider, Insets,
  Back-Signal). Neue Android-APIs als `@JvmStatic`-Methode mit
  `Context`-Parameter ergänzen und in `rust/src/platform.rs` über den
  App-ClassLoader aufrufen.
- **JNI-Muster:** `with_env` nutzt `ndk_context`, `attach_current_thread`,
  `with_local_frame`; der Context ist eine globale Referenz und wird als
  `ManuallyDrop<JObject>` behandelt. Nicht ändern.
- **Skia-Hash-Shim:** `_ZNSt6__ndk113__hash_memoryEPKvm` in `rust/src/lib.rs`
  niemals entfernen. Das vorkompilierte Skia referenziert die Funktion, die
  libc++ auf dem Gerät nicht exportiert; ohne Shim crasht `dlopen` mit
  `UnsatisfiedLinkError`. FNV-1a genügt, da nur prozessinterne Hash-Tabellen.
- **Hintergrundarbeit über Channels:** Dateioperationen und Suche laufen in
  Threads und werden von Slint-Timern auf dem UI-Thread gepollt
  (`poll_jobs`, `poll_search`). Keine `Rc`/`Timer`-Referenzen in Worker-Threads.
- **Safe Areas:** `AndroidBridge` liefert `topInset`/`bottomInset` in dp;
  Rust pollt sie im Permission-Timer und setzt `safe-top`/`safe-bottom`.
  Das Hauptlayout hat entsprechendes Padding, der Statusleisten-Streifen
  nutzt `safe-top`. Nicht auf feste Pixel verlassen (Geräte mit/ohne Cutout).
- **Zurück-Taste:** Kotlin zählt Back-Ereignisse (`backRequestSeq`, mit
  300-ms-Debounce gegen Doppel-Events); Rust pollt im Job-Timer und schließt
  in dieser Reihenfolge: Dialog → Suche → eine Ebene hoch → Activity beenden.
- **Speicherzugriff:** `MANAGE_EXTERNAL_STORAGE`; Wurzel ist
  `/storage/emulated/0`. `is_storage_root` verhindert das Hochnavigieren in
  `/storage/emulated`. Auf Android < 30 wird `WRITE_EXTERNAL_STORAGE` genutzt.
- **Dateioperationen:** Kopieren/Verschieben rekursiv, Symlinks werden nicht
  verfolgt. Verschieben über Volume-Grenzen fällt auf Kopieren + Löschen zurück.
  Ziele werden nie überschrieben (`unique_destination`).
- **Löschen** läuft im Hintergrund und braucht eine Bestätigung im Dialog.
  Nach erfolgreichen Jobs wird eine aktive Suche neu gestartet, damit
  Trefferliste und Dateisystem konsistent bleiben.
- **Öffnen von Dateien** immer über `FileProvider` (`${applicationId}.fileprovider`),
  nie über `file://` (FileUriExposedException).
- **Schrift-Glyphen:** Nur Zeichen verwenden, die Roboto sicher enthält;
  `⋮` fehlt und wird als Tofu gerendert — für Menüs `…` nutzen.

## Build & Verifikation

- Build: `./build-android.sh` (Debug) bzw. `./build-android.sh release`.
  `ABIS=arm64-v8a` beschleunigt lokale Builds; Standard sind arm64 + x86_64.
- Toolchain: JDK 17, SDK `~/Android/Sdk`, NDK 27.2.12479018. Das Skript setzt
  `ANDROID_JAR`, `ANDROID_PLATFORM` und `ANDROID_BUILD_TOOLS_VERSION` explizit,
  weil `i-slint-backend-android-activity` die Plattform sonst nicht findet.
- Release wird mit dem Debug-Keystore signiert (`app-release.apk`) und nutzt
  Thin-LTO; volles LTO crasht rustc mit Skia gelegentlich (SIGSEGV/korrupter
  Bitcode). Bei Bitcode-Fehlern `rust/target/aarch64-linux-android/release`
  löschen.
- **Installation:** MIUI/HyperOS blockt `adb install` mit
  `INSTALL_FAILED_USER_RESTRICTED`, auch bei deaktivierter Prüfung. APK nach
  `/sdcard/Download/` pushen und über den MIUI-Dateimanager installieren
  (oder „Installation über USB“ in den Entwickleroptionen aktivieren).
  `appops set com.rustle.explorer MANAGE_EXTERNAL_STORAGE allow` setzt die
  Speicherberechtigung für Tests.
- Nach Änderungen: `cargo check --target aarch64-linux-android` im `rust/`-
  Ordner, dann Release-Build + Installation auf dem Gerät.
- Device-Check: `adb shell am start -n com.rustle.explorer/.MainActivity`,
  Logs mit `adb logcat -s Rustle`, Screenshots mit `adb exec-out screencap -p`.
- Slint-native UI hat keine Accessibility-Knoten; `uiautomator dump` zeigt
  keine App-Texte. Für Tap-Koordinaten Screenshots pixelweise auswerten
  (z. B. Farb-Bounding-Box) oder aus dp-Geometrie rechnen (Dichte 3.25).

## Sprache & Git

- Chat, Doku, Kommentare: Deutsch. Code-Bezeichner: Englisch.
- Erst nach grünem Build und kurzem On-Device-Test committen.
