<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/banner-dark.svg">
    <img alt="Hushy. Microphone setup made simple. Built for Windows and macOS." src="docs/media/banner-light.svg" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/hushy-app/hushy/releases"><img src="https://img.shields.io/badge/download-Windows%20%7C%20macOS-F2F2F2?style=for-the-badge&labelColor=111111" alt="Download Hushy for Windows or macOS" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-MIT-F2F2F2?style=for-the-badge&labelColor=111111" alt="MIT license" /></a>
  <a href="https://github.com/hushy-app/hushy/actions/workflows/checks.yml"><img src="https://img.shields.io/github/actions/workflow/status/hushy-app/hushy/checks.yml?branch=main&style=for-the-badge&label=checks&labelColor=111111" alt="Status of the checks on the main branch" /></a>
  <a href="#privacy"><img src="https://img.shields.io/badge/privacy-no%20telemetry-F2F2F2?style=for-the-badge&labelColor=111111" alt="Hushy sends no audio and no data to a server" /></a>
</p>

<table>
  <tr>
    <td width="50%"><img src="docs/media/app-simple.png" alt="The Simple view of Hushy: input and output meters, a gain fader, the microphone mesh with the text Noise cancelling on, and the Mute and Bypass buttons." /></td>
    <td width="50%"><img src="docs/media/app-advanced.png" alt="The Advanced view of Hushy: the voice pad, and strips for input gain, noise, gate, compressor, limiter and output." /></td>
  </tr>
</table>

Hushy cleans up your microphone and sends the result to every app that listens. You set it up one time. Your calls, streams and recordings then all use the same clean voice.

[Download Hushy](https://github.com/hushy-app/hushy/releases) for Windows 11 or for macOS on Apple silicon. Hushy is early software (version 0.1). Use [Issues](https://github.com/hushy-app/hushy/issues) to report a problem.

## Why I built Hushy

I initially built Hushy because I, myself, needed a visual interface to tune my microphone audio and toggle noise suppression.

In our class, most of our coursework required creating video presentations. Most of my classmates recorded videos with background sounds.

The tools that fix this need many steps. You must install a driver, add a virtual cable and tune an equalizer, in the correct order. A mistake in one step can leave you with no sound.

So I thought of making the whole setup much simpler and with an enjoyable user experience.

You pick your microphone one time. Hushy cleans your voice and sends it to every app. You do not open the settings of each app again.

Hushy follows three rules:

- **One place.** You set your microphone in Hushy. You do not set it in each app.
- **Good defaults.** Noise cancelling is on from the first start. The first preset, Calls, is ready for calls.
- **Plain words.** When something is wrong, Hushy tells you what it is and what to do.

## How Hushy removes friction

- **A guided first start.** Setup has up to three steps: pick your microphone, add the virtual cable, and start. It skips the cable step if the cable is already there. To pick a microphone, you speak. The meter that moves shows the microphone that you use.
- **No settings to find in other apps.** While Hushy runs, it makes the virtual cable the default microphone. Apps that use the default microphone hear Hushy at once. For other apps, you choose the cable one time.
- **Your own settings for each microphone.** Hushy remembers the preset of each microphone. You do not set it again when you change microphones.
- **Your old microphone comes back.** When you quit Hushy or uninstall it, Hushy puts your previous default microphone back.
- **It stays out of your way.** Hushy runs in the tray. You can start it with the computer. You can close the window and the audio continues.
- **Hotkeys.** The default keys are `Ctrl+Alt+N` for noise cancelling, `Ctrl+Alt+M` for mute, `Ctrl+Alt+P` for the next preset and `Ctrl+Alt+B` for bypass. On macOS, the keys use Control and Option. You can change them.

## Features

### Noise cancelling

Hushy uses [RNNoise](https://github.com/xiph/rnnoise) to remove background noise, such as a fan or a keyboard. It is on by default. A strength control sets how much of the cleaned signal Hushy uses. A meter shows how much noise Hushy removes.

### Voice shaping

The voice pad has two controls. Drag across for tone, from warm to bright. Drag up for room sound. Four spots give a quick start: Natural, Warm, Clear and Studio. Hold the compare button to hear your voice without the shaping.

Advanced view has more tools. It has input gain, a five-band equalizer, a gate, a compressor and a limiter. Each tool has an on switch, so you use only what you need. Meters show the level in and out. They also show clipping and the delay that Hushy adds.

### Presets

A preset is a named set of all your voice settings. One preset is always in use, and each change goes into it. You can duplicate, rename, delete, export and import presets. A preset file is a small JSON file, so you can move it to another computer.

### Test clip

Record up to 30 seconds. Then play it back as your microphone sent it, or as other apps hear it. The clip stays in memory and Hushy deletes it when you quit.

### Tray and look

The tray icon shows the state of Hushy: on, muted, bypassed or in error. On Windows, right-click the icon to open a small popup with the main controls. On macOS, click the menu bar icon to open the same controls in a native panel. The panel uses Liquid Glass on macOS 26 and later. The window has a dark theme, a light theme and a system theme. High contrast and reduced motion are available. You can use every control with the keyboard.

## Install

Download the installer for your system from [Releases](https://github.com/hushy-app/hushy/releases).

The builds do not have a paid signing certificate yet. Your system shows a warning the first time. [Check the download](#check-a-download) first. Then follow the steps for your system.

### Windows

The file is `Hushy_<version>_x64-setup.exe`.

1. Run the installer.
2. If SmartScreen shows "Windows protected your PC", select **More info**. Then select **Run anyway**.
3. The installer offers VB-CABLE, the virtual cable. Select **Yes** to install it. Windows asks for administrator rights.
4. If you installed VB-CABLE, restart the computer.
5. Open Hushy and follow Setup.

### macOS

The file is `Hushy_<version>_aarch64.dmg`.

1. Open the disk image. Drag Hushy to Applications.
2. Open Hushy. If macOS says it cannot verify the app, open **System Settings**, then **Privacy & Security**.
3. Find the message about Hushy. Select **Open Anyway**.
4. Allow the microphone when macOS asks.
5. In Setup, select **Open download page**. Install **BlackHole 2ch** from that page.
6. Return to Hushy and finish Setup.

In each app that must hear Hushy, choose **CABLE Output** (Windows) or **BlackHole 2ch** (macOS) as the microphone. The last Setup step shows the name. Apps that use the default microphone do this by themselves.

### Check a download

Each release has a `SHA256SUMS.txt` file. Compare it with the hash of your file.

```powershell
Get-FileHash .\Hushy_0.1.0_x64-setup.exe -Algorithm SHA256
```

```sh
shasum -a 256 Hushy_0.1.0_aarch64.dmg
```

Releases that GitHub Actions builds also have a build attestation. Use the [GitHub CLI](https://cli.github.com/) to check it:

```sh
gh attestation verify <file> --repo hushy-app/hushy
```

## Privacy

- Hushy processes your voice on your computer. It sends no audio and no other data to a server.
- Hushy has no accounts and collects no statistics.
- The test clip stays in memory. Hushy deletes it when you quit.
- Hushy saves your settings and presets as small JSON files. They contain the names of your audio devices. The folder is `%APPDATA%\io.github.hubertsangil.hushy` on Windows and `~/Library/Application Support/io.github.hubertsangil.hushy` on macOS.
- Hushy goes online only when you select a link in it. The links open the download page of the virtual cable and this project page.
- If you turn on "Start when the computer starts", Hushy adds itself to your sign-in items. If you turn it off or uninstall Hushy, Hushy removes the item.

## The virtual cable

Other apps cannot listen to Hushy directly. Hushy sends its sound to a virtual audio cable, and other apps use the cable as a microphone.

- **Windows:** [VB-CABLE](https://vb-audio.com/Cable/) by VB-Audio. The installer includes the unchanged package and installs it if you agree. VB-CABLE is donationware. All participations are welcome at [www.vb-cable.com](https://www.vb-cable.com). A company or other organization can need a paid license. Read the [VB-Audio license page](https://vb-audio.com/Services/licensing.htm).
- **macOS:** [BlackHole](https://github.com/ExistentialAudio/BlackHole) by Existential Audio, GPL-3.0. Hushy does not include or install BlackHole. You install it yourself.

VB-Audio and Existential Audio do not make, support or endorse Hushy.

## Is Hushy free?

Yes. Hushy is free software under the [MIT license](LICENSE). It has no warranty. Read the license text for the full terms.

## Acknowledgements

- [RNNoise](https://github.com/xiph/rnnoise) by Jean-Marc Valin and Xiph.Org, through [nnnoiseless](https://github.com/jneem/nnnoiseless), gives the noise cancelling.
- [Tauri](https://tauri.app/) gives the app shell.
- [Geist](https://github.com/vercel/geist-font) is the typeface.
- [VB-CABLE](https://vb-audio.com/Cable/) and [BlackHole](https://github.com/ExistentialAudio/BlackHole) carry the sound to other apps.

[THIRD_PARTY.md](THIRD_PARTY.md) and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) list all the software that Hushy uses and its licenses. To report a security problem, read [SECURITY.md](SECURITY.md).
