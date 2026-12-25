# Mona for Windows

Mona is a little desktop cat. She chases your cursor, leans into a gentle scratch and walks away when she’s had enough. Give her a little space and she may come back on her own.

This fork is a native **Windows** port written in **Rust**, with Direct3D 11 in place of Metal. The code is in [`windows/`](windows). The original macOS app by [himself65](https://github.com/himself65/Mona) is kept unchanged beside it, with [its own README](README.macOS.md).

[![Mona enjoys a scratch, flicks her tail, runs off, comes back and takes a treat.](Docs/Mona.gif)](Docs/Mona-5.0.mp4?raw=true)

*The film shows the macOS version. Treats and the handoff between two computers are not in the Windows port.*

**64-bit Windows** · English and Thai · [คู่มือภาษาไทย](windows/README.md)

## Build and run

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with the C++ workload and a Windows SDK. From the repository root, run

```powershell
cd windows
cargo run --release
```

The result is one file, `windows\target\release\mona.exe`, which needs no installer or extra runtime. There is no prebuilt download yet.

Click the cat in the system tray for her menu. The menu is in Thai when the Windows display language is Thai, and in English otherwise. Preferences are saved in `mona.ini` beside the program.

## Play

- **Pet her.** Move the pointer slowly over her and stroke back and forth without clicking.
- **Give her room.** A tail flick and a raised paw mean she has had enough. Keep petting and she will walk away.
- **Chase.** Draw two tight circles and she gets dizzy. A distant click makes her crouch and pounce. Slip behind her and she looks for you.
- **Scroll.** She watches the page move, and a quick flick can make her reach for it.
- **Rest.** Leave the pointer still and she washes, then naps. When she is tired she walks to her bed. Click the bed to wake her.
- **Volume.** Change the system volume and she meows.

The floating cat lets clicks through to the app underneath.

| Try this | Mona’s response |
| --- | --- |
| Three left clicks | Knead |
| Three right clicks | Peekaboo |
| Left, left, right or right, right, left | Catch the air |
| Alternate left and right four times | Dance |
| Briefly hold both buttons and release | Hug |
| Hold left for about 0.75 seconds and release | Bounce |
| Six quick left clicks | Flop |

## Differences from the macOS app

- The tray menu replaces the Studio window, so there is no practice area, treat, custom meow or skeleton inspector.
- **Mona Across Macs** is not included. Jumping between displays on one PC is.
- **React to Window Buttons** recognizes window buttons, menus and the taskbar, but not controls inside apps. It is off by default.

## Privacy

Mona runs locally and makes no network connections. She observes pointer movement, clicks, scrolling, the pointer’s shape, window switches and the system volume. She does not capture the screen, record keystrokes or use the microphone.

## Tests

```powershell
cd windows
cargo test --release
```

The behavior tests are ported from the original suite. The render tests need Direct3D 11 and also cover the software fallback.

## Credits

Mona, her character, renderer, behavior and sound are the work of [himself65](https://github.com/himself65/Mona). She was inspired by [Cat cursor](https://cat-cursor-xi.vercel.app/#sheet) by **Bitan Paul ([@bitan_builds](https://x.com/bitan_builds/status/2136065279038029899))**.

The original repository does not include a license. Ask its author before redistributing Mona.
