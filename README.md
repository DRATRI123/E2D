# BusinessOS

Billing, stock and accounts for small Indian businesses. It works without internet. This repository is at release **R3: purchases, stock and accounts** of the plan in [docs/SPEC.md](docs/SPEC.md).

**What works and what does not: [docs/STATUS.md](docs/STATUS.md).** Test on a phone: [docs/PHONE_TEST.md](docs/PHONE_TEST.md).

## Build

You need Rust 1.100, Java 21, Python 3, and the Android command-line tools with NDK 29.0.14206865, build-tools 36.0.0 and platform 37.1. Android Studio and Docker are not needed.

```
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --locked
export ANDROID_HOME=/path/to/android-sdk

cargo xtask doctor                        # shows what is missing
cargo xtask test                          # format, lint, translations, licences, tests
cargo xtask build-apk                     # APKs go to dist/
cargo xtask build-apk --abi arm64-v8a     # only for modern phones, quicker
python3 tools/python/gst_crosscheck.py 20000 1   # the second calculator
```

## Signing

Without a signing key the build makes a **test** app with the id `app.businessos.test`. For the real app:

1. Make a key once: `keytool -genkeypair -v -keystore businessos.jks -alias businessos -keyalg RSA -keysize 4096 -validity 10000`
2. Keep the file **outside** this repository. Store two copies in two places, for example a USB drive and a password manager. If the key is lost, the installed app can never be updated.
3. Write `apps/android/keystore.properties` with `storeFile`, `storePassword`, `keyAlias` and `keyPassword`. Git ignores this file.

**Do this before real use.** The test app from one computer cannot be updated by a test app from another computer: Android asks to remove the old one first, and that deletes its data. Make a backup in the app first.

## Backup and restore

More → Backup. Choose a password, write down the recovery key, then choose a folder. The app saves one encrypted copy a day there when it is opened. Without the password and the recovery key nobody can open the file, also not the makers of the app.

On a new phone: install the app and choose "Restore from a backup file" on the first screen. Try it once with a second phone before you trust it.

## Where things are

| Folder | Content |
|---|---|
| `crates/domain` | Money, GST math, dates, ids, search keys. No database, no clock |
| `crates/compliance_in` | India: states, GSTIN check, tax data, which tax applies |
| `crates/ledger`, `inventory`, `documents`, `security` | Posting rules, stock value, bill numbers, PIN |
| `crates/storage_sqlite` | The encrypted database. One function per business action |
| `crates/render` | Bills, receipts and reports as PDF, for A4, A5, 80 mm and 58 mm |
| `crates/reports` | What each report shows |
| `crates/ffi` | The bridge to Kotlin |
| `apps/android` | Screens, camera, printer, fingerprint. No business rules |
| `migrations/sqlite`, `docs/db` | Tables now and planned tables |
| `tools/python` | Independent check of the GST math. Not part of the app |
| `xtask` | Build and check commands |
