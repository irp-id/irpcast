<p align="center"><img src="assets/logo.svg" width="96" alt="IRPcast logo" /></p>

# IRPcast

Beam anything to your Chromecast: your **camera**, your **desktop**, a single **window**, or a **network stream** (for example from a Raspberry Pi). Everything runs on your local network, with no cloud relay.

Built with [Tauri](https://tauri.app) (Rust + a small HTML/JS UI), ffmpeg and the Chromecast CASTV2 protocol.

## Features

- Finds Chromecasts on your network automatically (mDNS)
- Sources: camera, desktop, window (Windows), network stream (RTSP, HTTP, RTMP, SRT, raw H.264)
- Live in-app preview, with an optional full-window camera background and full screen mode
- Low-latency H.264 encoding, with optional GPU encoders (NVENC, Quick Sync, AMF) and H.264 passthrough for streams
- TV volume and mute, plus relaunching the previous TV app when you stop
- Resizable, responsive window

## Requirements

- [ffmpeg](https://ffmpeg.org/download.html) on your `PATH` (`winget install Gyan.FFmpeg` on Windows)
- Your PC and the Chromecast on the same network (no guest Wi-Fi / AP isolation)
- To build: [Rust](https://rustup.rs), [Node.js](https://nodejs.org), and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) (on Windows: Visual Studio C++ Build Tools and WebView2)

## Run

```bash
npm install
npm run tauri dev      # development
npm run tauri build    # installer / executable in src-tauri/target/release
```

On Windows PowerShell use `npm.cmd` if script execution is disabled. Allow the app through Windows Firewall on private networks the first time: the Chromecast pulls the video from your PC.

## Raspberry Pi as a camera

On the Pi:

```bash
rpicam-vid -t 0 --inline --listen -o tcp://0.0.0.0:8888
```

In IRPcast choose **Stream** and enter `tcp://<pi-ip>:8888`. Enable *pass H.264 through* in Settings for the lowest latency.

## Platform status

| Platform | Status |
| --- | --- |
| Windows 10/11 | Developed and tested |
| macOS, Linux | Code paths exist (avfoundation, v4l2, x11grab) but are untested; window capture is Windows-only |

## How it works

1. mDNS discovery of `_googlecast._tcp`
2. A local HTTP server starts ffmpeg on demand and serves live fragmented MP4
3. The Chromecast Default Media Receiver is launched and told to load that URL
4. The same ffmpeg process also feeds a small MJPEG stream for the in-app preview

Typical delay is about 2 seconds, which is normal for a Chromecast.

## License

MIT, see [LICENSE](LICENSE).
