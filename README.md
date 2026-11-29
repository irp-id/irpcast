<p align="center"><img src="assets/logo.svg" width="96" alt="IRPcast logo" /></p>

# IRPcast

Beam anything to your Chromecast: your **camera**, your **desktop**, a single **window**, or a **network stream** (for example from a Raspberry Pi). Video goes straight from your PC to the TV over your local network, with no cloud relay.

Built with [Tauri](https://tauri.app) (Rust backend + small HTML/JS UI), [ffmpeg](https://ffmpeg.org) and the Chromecast CASTV2 protocol.

## Contents

- [Features](#features)
- [Requirements](#requirements)
- [Install ffmpeg](#install-ffmpeg)
- [Build and run](#build-and-run)
- [Using the app](#using-the-app)
- [Settings reference](#settings-reference)
- [Raspberry Pi and other stream sources](#raspberry-pi-and-other-stream-sources)
- [Troubleshooting](#troubleshooting)
- [Platform status](#platform-status)
- [How it works](#how-it-works)
- [Project structure](#project-structure)
- [License](#license)

## Features

- Finds Chromecasts on your network automatically (mDNS)
- Sources: camera, desktop, window (Windows, ffmpeg 8+), network stream (RTSP, HTTP, RTMP, SRT, raw H.264)
- Live in-app preview, optional full-window camera background, and full screen mode
- Low-latency H.264/AAC encoding, with optional GPU encoders (NVENC, Quick Sync, AMF) and H.264 passthrough for streams
- TV volume and mute, and the cast stops automatically when you close the app
- "On the TV" panel: shows which app and media the Chromecast is playing, with a copy-link button
- Remembers your last device and settings
- Resizable, responsive window

## Requirements

| Need | Why |
| --- | --- |
| A Chromecast (any model that plays H.264) | The cast target |
| PC and Chromecast on the **same network** | Discovery and streaming are local. Guest Wi-Fi or "AP isolation" blocks it |
| Internet on the Chromecast | It downloads Google's Default Media Receiver app. Your video itself never leaves your network |
| [ffmpeg](#install-ffmpeg) on your `PATH` | Capture and encoding |

To **build** from source you also need [Rust](https://rustup.rs) (stable), [Node.js](https://nodejs.org) 18+, and the platform prerequisites below.

### Platform prerequisites for building

**Windows 10/11**
- Visual Studio 2022 Build Tools with the "Desktop development with C++" workload
- WebView2 runtime (already included in Windows 11)

**macOS**
- Xcode Command Line Tools: `xcode-select --install`

**Linux (Debian/Ubuntu)**
```bash
sudo apt update
sudo apt install build-essential curl wget file libssl-dev libxdo-dev \
  libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev
```
Other distributions: see the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

## Install ffmpeg

| OS | Command |
| --- | --- |
| Windows | `winget install Gyan.FFmpeg` |
| macOS | `brew install ffmpeg` |
| Debian/Ubuntu | `sudo apt install ffmpeg` |

Open a **new** terminal afterwards and check it works: `ffmpeg -version`.

## Build and run

```bash
git clone https://github.com/irp-id/irpcast.git
cd irpcast
npm install

npm run tauri dev       # run in development (opens the app window)
npm run tauri build     # production build
```

The first build downloads and compiles all Rust dependencies and takes several minutes. Later builds are fast.

Build output (Windows):
- Executable: `src-tauri/target/release/irpcast.exe`
- Installers: `src-tauri/target/release/bundle/` (NSIS / MSI)

Notes:
- **Windows PowerShell** may block `npm` scripts. Use `npm.cmd run tauri dev`, or run `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` once.
- If `cargo` is "not found" right after installing Rust, open a new terminal so `PATH` refreshes.
- A packaged installer does **not** include ffmpeg. Users must install it themselves.

## Using the app

1. **Start** IRPcast. It scans for Chromecasts and lists your cameras automatically. Press **Scan** to search again.
2. **Pick your Chromecast** in the dropdown.
3. **Choose a source** with the tabs:
   - **Camera**: pick a camera and (optionally) a microphone.
   - **Desktop**: casts all monitors as one area, scaled to fit the TV.
   - **Window**: pick an open window and press **Refresh** if it is missing. Uses Windows Graphics Capture, so GPU-drawn apps (Chrome, VS Code) work and the window can be partly covered; a minimized window pauses. Needs **ffmpeg 8 or newer**.
   - **Stream**: paste a URL such as `rtsp://raspberrypi.local:8554/cam`.
4. Choose **resolution**, **FPS** and **bitrate** (720p / 30 fps / 4 Mbps is a good start).
5. Press **Start casting**. The first time, allow IRPcast through **Windows Firewall** on private networks, because the Chromecast connects back to your PC to fetch the video.
6. The TV starts after about 2 seconds. Your own preview is shown in the app and (optionally) behind the whole window.
7. Press **Stop casting** to end. The TV returns to its home screen, or to the app that was running before (if enabled in Settings).

### What is the TV playing?

Press **Check** in the **On the TV** panel to ask the selected Chromecast. You always get the running app. Many apps also share the title and a media id or link (YouTube gives the video id, shown as a normal link). Apps that protect their content, such as Netflix, usually share little or nothing, and the panel says so.

### Shortcuts

| Action | How |
| --- | --- |
| Full screen preview | Double-click the video, click the ⛶ button, or press **F** |
| Leave full screen | **Esc**, double-click again, or click ⛶ |
| Open settings | **⚙ Settings** (top right) |

### Audio

- **Camera**: select a microphone to include sound.
- **Desktop / Window**: select an input such as "Stereo Mix" (if your sound card exposes one) or a virtual audio device to capture system sound. With no input selected the cast is video only.
- **Stream**: audio comes from the stream itself.

## Settings reference

Open **⚙ Settings**. Most options lock while casting; volume and mute stay live.

**Chromecast**
- *Volume / Mute TV*: applied immediately to the selected Chromecast.

**Video and latency**
- *Encoder*: Software (x264) always works. GPU encoders (NVIDIA NVENC, Intel Quick Sync, AMD AMF) appear only if your machine really supports them, and lower CPU use.
- *x264 speed preset*: faster means lower CPU and delay, slightly larger video.
- *Keyframe interval*: 0.5 s starts faster; 2 s uses less data.
- *Pass H.264 through*: for the Stream source only. No re-encoding, lowest latency and CPU. Resolution, FPS and mirror settings do not apply.
- *Minimal input buffering*: lower delay for streams, may be less tolerant of an unstable network.
- *Mirror horizontally*, *Show mouse cursor*.

**Audio**
- *Audio bitrate* and *Input gain* (volume of the microphone or input).

**App**
- *Show live preview in the app* and *Live camera background* (Ambient blur, Clear, or Off).
- *Reset to defaults*.

## Raspberry Pi and other stream sources

Any URL ffmpeg can read works in the **Stream** tab, for example:

| Source | URL example |
| --- | --- |
| RTSP camera / server | `rtsp://192.168.1.50:8554/cam` |
| HTTP / MJPEG (e.g. ESP32-CAM) | `http://192.168.1.60/stream` |
| RTMP | `rtmp://server/live/key` |
| Raw H.264 from a Raspberry Pi | `tcp://192.168.1.70:8888` |

**Raspberry Pi camera as a source.** On the Pi:

```bash
rpicam-vid -t 0 --inline --listen -o tcp://0.0.0.0:8888
```

Then in IRPcast choose **Stream**, enter `tcp://<pi-ip>:8888` and enable *Pass H.264 through* for the lowest latency.

## Troubleshooting

| Problem | Try |
| --- | --- |
| "No Chromecast found" | Same Wi-Fi/subnet? Turn off VPN. Disable guest-network / AP isolation. Press **Scan** again. Allow the app through the firewall |
| TV stays black or says it cannot play | Allow IRPcast in Windows Firewall (private network). Try 720p / 30 fps / 4 Mbps. Try the software encoder |
| "ffmpeg not found" | Install ffmpeg and open a **new** terminal (or restart the app) so `PATH` updates |
| No camera listed or black preview | Another app is using the camera. Close it. Only one app can open a camera at a time on Windows |
| Window missing from the list | Press **Refresh**. Minimized windows cannot be captured and appear blank |
| GPU encoder option missing | The test encode failed, so your GPU/driver does not support it. Use software x264 |
| About 2 s delay | Normal for Chromecast. Lower it with a GPU encoder, 0.5 s keyframes, or passthrough for streams |
| `npm` blocked in PowerShell | Use `npm.cmd`, or `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` |
| `cargo` not found | Open a new terminal after installing Rust |
| Cast drops after a while | Check Wi-Fi signal; lower the bitrate to 2 Mbps |

## Platform status

| Platform | Status |
| --- | --- |
| Windows 10/11 | Developed and tested (camera, desktop, window capture) |
| macOS | Code paths exist (avfoundation) but are untested |
| Linux | Code paths exist (v4l2, x11grab) but are untested. Desktop capture needs X11 (not Wayland). Window capture is not implemented |

Chromecast with Google TV, Nest Hub and other Cast devices that play the Default Media Receiver should also work, but only a standard Chromecast target has been the design focus.

## How it works

1. mDNS discovery of `_googlecast._tcp` finds the devices.
2. A small local HTTP server starts ffmpeg on demand and serves **live fragmented MP4** (H.264 + AAC).
3. The Chromecast **Default Media Receiver** is launched over CASTV2 (TLS) and told to load that URL as a live stream.
4. The same ffmpeg process also writes a small MJPEG feed that is shown in the app, so the camera or screen is opened only once.
5. Stopping (or closing the app) ends ffmpeg and closes the receiver app on the TV.

## Development

```bash
cd src-tauri
cargo fmt --check                         # formatting
cargo clippy --all-targets -- -D warnings # lints
cargo test                                # unit tests (ffmpeg argument builders, preview frame parser)
```

GitHub Actions runs the same checks on Windows, macOS and Linux for every push and pull request (`.github/workflows/ci.yml`).

## Project structure

```
src/
  index.html, styles.css, logo.svg
  main.js            Entry point: wires events to the modules below
  js/dom.js          All element lookups
  js/state.js        Shared UI state and derived values
  js/settings.js     Advanced settings: defaults, persistence, dialog sync
  js/sources.js      Camera / desktop / window / stream tabs and device lists
  js/devices.js      Chromecast discovery, remembered selections, TV volume
  js/cast.js         Start/stop casting, status events
  js/preview.js      Live preview and camera background
  js/fullscreen.js   Full-screen preview
  js/ui.js           Status line and render()
  js/backend.js      Wrappers around the Tauri commands
  js/storage.js      localStorage wrapper
src-tauri/
  src/lib.rs         Tauri commands, request/settings types
  src/error.rs       Error type shown to the UI
  src/camera.rs      Device listing, ffmpeg input and filter arguments, encoder probing
  src/discovery.rs   mDNS Chromecast discovery
  src/stream.rs      Local HTTP server, ffmpeg pipeline, preview relay
  src/cast.rs        Chromecast session, volume, previous-app restore
  tauri.conf.json    Window and bundle configuration
  capabilities/      Tauri permissions
assets/logo.svg      Logo (source for the app icons)
```

To regenerate the app icons from the logo: `npm run tauri icon assets/logo.svg`, then delete the generated `android` and `ios` folders under `src-tauri/icons`.

## License

MIT, see [LICENSE](LICENSE).
