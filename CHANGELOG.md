# Changelog

All important changes to Hushy are in this file. The newest version is first. Versions follow [Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-24

### Added

- macOS: the menu bar popup is now a native panel. It uses Liquid Glass on macOS 26 and later. Earlier versions of macOS show the standard blurred material.
- Settings has an **About** section. It shows the version and opens the license notices.
- Each release has a `SHA256SUMS.txt` file and a build attestation. Use them to check a download.

### Changed

- The opening animation plays one time after you start the computer. It does not play when you open the window again, or when you quit Hushy and start it again.
- macOS: Setup opens the BlackHole download page. Hushy does not install BlackHole.
- Hushy has the MIT license.

### Fixed

- macOS: the app has an ad hoc signature. Apple silicon does not call it damaged.
- An internal error in one command does not stop the commands after it.

### Security

- A window cannot give Hushy the path of a file to read or write. The path comes only from the file dialog.
- Windows: SmartScreen protection is on in the web view.
- The build checks the VB-CABLE package against a known hash and its signer.

## 0.1.0 - 2026-12-18

First installers for Windows 11 and macOS (Apple silicon).
