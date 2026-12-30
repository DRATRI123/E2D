# ADR 0001: Kotlin and Jetpack Compose for the phone screens

Status: **provisional**, because no real phone was available. Date: 2026-12-30.

## Decision

Option C: Kotlin and Jetpack Compose for screens, on top of the Rust core through UniFFI. All business rules stay in Rust.

## Hard tests

"Emulator" is Android 11, x86_64, without hardware speed-up. "Docs" means read in documentation or source, not tried.

| Hard test | A: Dioxus 0.7.10 (WebView) | B: Slint 1.19.1 | C: Compose |
|---|---|---|---|
| 1. Hindi shown and typed | Shown: yes (emulator). Typed: not tried | Not tried | Shown: yes (emulator). Typed with a phone keyboard: **owner test** |
| 2. TalkBack | Not tried | **Fails** (docs): its Android backend gives nothing to screen readers | Controls have names in the accessibility tree (emulator). TalkBack itself: **owner test** |
| 3. Keyboard never hides the field | Not tried | Not tried | The emulator image has no keyboard: **owner test** |
| 4. Scan, biometric, Bluetooth print | Needs our own Kotlin for all three (docs) | Needs our own Kotlin (docs) | Standard libraries. Scan reads drawn codes (emulator). All three: **owner test** |
| 5. Builds from the terminal | Yes | Not tried | Yes |
| 6. Licence allows a closed app | Yes, MIT or Apache 2.0 | Yes, with visible attribution | Yes, Apache 2.0 |
| 7. 16 KB pages, API 36 | Its build template targets API 34, so it must be changed. 16 KB not checked | Not tried | Yes, checked at every build |

## Measurements

Five cold starts of each app, one after the other, on the same emulator. A real phone is many times faster. Only the comparison is of use.

| | A: Dioxus trial screen | C: BusinessOS R1, the full app |
|---|---|---|
| Cold start, middle of 5 (range) | 8.6 s (7.0 to 10.4) | 5.8 s (3.8 to 7.4) |
| Memory of the app process (PSS) | 84 MB, without the separate WebView process | 38 MB |
| APK for x86_64 | 3.7 MB | 13.0 MB |
| Crashes seen | 0 | 0 |

The comparison is not equal: A is one screen without database, PDF or fonts, and C is the whole app. A is smaller, but it started later and used more memory although it does much less.

On the emulator's old WebView (version 83), the trial showed list rows joined together and no chart. The cause was not studied. It does show that the result depends on the WebView of each phone.

## Not measured

Frame time while scrolling (the emulator draws in software, so the number means nothing), a scan or print in option A, and anything in option B after it failed hard test 2.

## Reasons

- B fails a hard test, so the rule rejects it.
- A passes nothing that C does not, and it needs Kotlin for camera, fingerprint and printer anyway. The rule says to take C when results are close.
- C costs about 9 MB more download.

## When to look again

If the owner's phone test finds a failed hard test for C, or before the desktop app in R4. The core does not depend on this choice.
