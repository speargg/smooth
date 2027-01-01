<p align="center"><img src="docs/banner.webp" alt="Stash: passwords and two-factor codes, one click away"></p>

<p align="center"><a href="https://github.com/matisseduffield/stash/releases/latest/download/Stash.exe"><img src="docs/download.webp" width="260" alt="Download for Windows"></a> <a href="android/README.md"><img src="docs/android.webp" width="260" alt="Get it for Android"></a><br>
<sub>On Windows: one small program. No installer, no account. Online only to look for new versions, if you say yes to that.</sub></p>

- **Fast.** Press Ctrl+Alt+2 (Ctrl+Shift+Space where that key types @), type a few letters, press Enter: the password is copied. Enter again copies the code.
- **Fills in logins in your browser, without an extension.** Press the same keys where you sign in, then Enter. Works with Chrome, Edge, Brave and Firefox.
- **Makes a login where you sign up.** A strong password goes in with one press, and Stash keeps it with your email.
- **Encrypted.** Your passwords stay in one file on your PC, locked with your master password.
- **Easy to move to.** Brings in logins from Chrome, Bitwarden, 1Password, KeePass and many others.
- **6,900 logos, and your own.** Add a picture for anything that isn't there.
- **Backed up.** Keeps daily copies, and can put one on a USB stick or in a synced folder.
- **On your phone too.** Link [Stash for Android](android/README.md) and a change on one is on the other, through one encrypted file in your own Google Drive.

<p align="center"><img src="docs/moving.webp" width="100%" align="top" alt="Stash moving: type a few letters, copy a password, then its code"><img src="docs/fill.webp" width="100%" align="top" alt="Fills in logins: The same keys, where you sign in. No extension needed"><img src="docs/new.webp" width="100%" align="top" alt="A new login, ready made: A strong password where you sign up, saved in one press"><img src="docs/encrypted.webp" width="100%" align="top" alt="Encrypted: Your passwords stay locked"><img src="docs/logos.webp" width="100%" align="top" alt="Your own logos: A picture for anything that isn't there yet"><img src="docs/backup.webp" width="100%" align="top" alt="Backed up: Copies every day, and imports from the app you use now"><img src="docs/phone.webp" width="100%" align="top" alt="On your phone too: Through one locked file in your own Google Drive"></p>

> [!IMPORTANT]
> Only your master password opens your passwords, and nobody can reset it, so keep it safe. We tested it: wrong passwords and changed files are refused. [How it works](docs/notes.md#where-things-are-kept)

Windows may warn the first time, because the program isn't signed: choose **More info**, then **Run anyway**.

## Build it yourself

With Rust 1.95 or newer: `cargo build --release`. More in the [notes](docs/notes.md). The one for Android is in [`android`](android/README.md).

## Licence

[MIT](LICENSE). Company logos belong to their owners ([credits](assets/LOGO-CREDITS.txt)). Other people's code is listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).

<br>

<p align="center"><sub><a href="https://taskbar.cc">More small apps for the taskbar</a></sub><br>
<a href="https://github.com/matisseduffield/kit"><img src="https://raw.githubusercontent.com/matisseduffield/kit/main/assets/icon.png" width="48" title="Kit" alt="Kit: gets, updates and backs up all of them"></a>
<a href="https://github.com/matisseduffield/charge"><img src="https://raw.githubusercontent.com/matisseduffield/charge/main/assets/icon.png" width="48" title="Charge" alt="Charge: battery levels"></a>
<a href="https://github.com/matisseduffield/mixer"><img src="https://raw.githubusercontent.com/matisseduffield/mixer/main/assets/icon.png" width="48" title="Mixer" alt="Mixer: volume for each app"></a>
<a href="https://github.com/matisseduffield/swap"><img src="https://raw.githubusercontent.com/matisseduffield/swap/main/assets/icon.png" width="48" title="Swap" alt="Swap: Steam accounts"></a>
<a href="https://github.com/matisseduffield/clips"><img src="https://raw.githubusercontent.com/matisseduffield/clips/main/assets/icon.png" width="48" title="Clips" alt="Clips: clipboard history"></a>
<a href="https://github.com/matisseduffield/scenes"><img src="https://raw.githubusercontent.com/matisseduffield/scenes/main/assets/icon.png" width="48" title="Scenes" alt="Scenes: sound, screens and apps"></a>
<a href="https://github.com/matisseduffield/tidy"><img src="https://raw.githubusercontent.com/matisseduffield/tidy/main/assets/icon.png" width="48" title="Tidy" alt="Tidy: drives and startup"></a>
<a href="https://github.com/matisseduffield/snap"><img src="https://raw.githubusercontent.com/matisseduffield/snap/main/assets/icon.png" width="48" title="Snap" alt="Snap: screenshots"></a></p>
