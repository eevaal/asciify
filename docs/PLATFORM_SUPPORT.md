# Platform support

The table describes planned targets. Build coverage, desktop runtime, live capture, and GPU support are tracked independently.

| Target | Studio and capture path | Capability checks |
| --- | --- | --- |
| Windows x64, MSVC | GPUI uses DirectX 11. Evaluate Windows Graphics Capture for user-selected windows and displays, XCap's WGC option where suitable, and DXGI Output Duplication for a display backend when permitted. The Phase 3 helper uses MediaFrameReader. Independent wgpu uses DX12 first. | Picker startup from a desktop window, camera privacy settings, DPI changes, closed/minimized windows, suspended display, protected surfaces, GPU device loss, and desktop capture indicator. |
| macOS arm64 | GPUI uses Metal. Prefer ScreenCaptureKit for display/window streaming, with XCap where its capture interface meets the contract. The Phase 3 helper uses AVFoundation directly. wgpu uses Metal. | Screen recording and camera permission flows, camera usage text in the app bundle, initial denial or revocation, Retina sizes and stride, stop/restart, and display changes. Verify minimum OS from the selected GPUI and ScreenCaptureKit APIs. |
| Linux x64, X11 | GPUI uses its X11 backend with wgpu. Evaluate paced display and window acquisition into a bounded mailbox. XCap's snapshot APIs are candidates for the acquisition step. The Phase 3 helper uses V4L2 through GStreamer. | X11 session, output geometry changes, native XCB/libs, camera device permissions, compositor behavior, driver limits and resize on at least one target distribution. |
| Linux x64, Wayland | GPUI uses its Wayland backend with wgpu. Request a ScreenCast session through the desktop portal, let the compositor picker select the source, then consume its PipeWire stream. Use V4L2 or the applicable portal path for sandboxed webcam access. | Portal availability and source flags, compositor-dependent window/monitor selection, canceled picker, PipeWire format and buffer lifetime, session closure, and absence of supported sources. Exercise GNOME and KDE before claiming Wayland coverage. |

Use the real capture capability exposed by the system. Window enumeration under Wayland is compositor-controlled through the picker. Games behave as window or display sources where the system permits them. Protected content, exclusive modes, or applications that block capture may yield an unavailable or blank surface. Respect system restrictions and indicators. [Windows Graphics Capture](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture), [ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos), [XDG ScreenCast portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html).

## Studio build prerequisites

The workspace pins Rust 1.100.1 for GPUI 0.3.0. GPUI's macros use `str::trim_prefix`, which is stable starting with Rust 1.100. The lockfile resolves both `gpui` and `gpui_platform` to 0.3.0. Windows, macOS, and Linux use GPU-backed window compositing for the CPU-generated glyph raster.

| Platform | Build and runtime requirements |
| --- | --- |
| Windows x64 | MSVC C++ build tools and the Windows SDK, with a working Direct3D 11 renderer in the desktop session. CI builds on Windows Server 2025. |
| macOS arm64 | Xcode command-line tools and a macOS SDK, with a Metal device in the running session. CI builds on macOS 15. Studio enables GPUI's runtime shader compilation. |
| Ubuntu 24.04 x64 | `libfontconfig1-dev libfreetype6-dev libwayland-dev libx11-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev`. For desktop use, run in an X11 or Wayland session with working graphics drivers and a compatible desktop-file chooser portal. CI's X11 smoke environment adds Xvfb, xauth, and Mesa Vulkan. |

[GitHub runner reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) · [GPUI platform source](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui_platform)

### Studio smoke tests

Launch the test on a desktop with a working GPUI graphics backend:

```sh
cargo run --locked -p asciify-studio -- --smoke-test --fullscreen
```

The test opens a real window, waits for a successful preview paint, changes the grid and viewport, and checks that 12 bursts of synthetic frames publish only the final image in each burst. It waits for the previous CPU image reference to be released after every replacement. The native GPUI 0.3.0 atlases use the default membership probe, which returns false even for resident images. Atlas retirement was inspected in `Window::drop_image`, frame-end eviction and each renderer's removal path. The smoke checks the public painting path and application image lifetimes. Omit `--fullscreen` for sessions without a window manager. Append the path to a local PNG or JPEG to also exercise successful source replacement and a failed open. [GPUI atlas trait](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui/src/platform.rs) · [GPUI window cache](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui/src/window.rs)

| Test environment | Verified Studio behavior |
| --- | --- |
| Windows 11 Pro x64, NVIDIA RTX 4060, driver 32.0.16.2101 | Visible orbital preview and native file chooser. The smoke test exercised local PNG replacement and failed-open recovery, a settings update, resize, full-screen transitions, and image release. |
| Windows 2025 x64 and macOS 15 arm64 runners | Locked builds and desktop smoke passed, including full-screen transitions. |
| Ubuntu 24.04 x64 with Xvfb | Locked build and X11 window smoke passed. Wayland has build coverage. Runtime testing with a compositor and its native file chooser remains pending. |

[Phase 2 smoke run](https://github.com/eevaal/asciify/actions/runs/48828253742)

Capture and permission checks require a desktop session and any devices used by the source. Record the OS build, compositor, graphics driver, negotiated format, capture path, and outcome in the relevant milestone.

## Live capture

Use a native Cargo build in its original target directory. Studio starts on a static sample. **Display or window…** and **Camera…** launch separate video-only selection flows. No OS permission is requested by the test pattern. Keep the OS capture indicator visible. Cancel returns to an empty preview. A closed stream, rejected permission, unavailable runtime or invalid frame clears the session and reports an error. Some drivers report revoked access as disconnection.

| Target | Adapter and prerequisites | Validation status |
| --- | --- | --- |
| macOS 14+ | Swift helper built with Xcode and a macOS 14 or newer SDK, embedded camera usage text in the helper app's Info.plist. ScreenCaptureKit system picker for one window or display. AVFoundation camera selector, video authorization and BGRA output. | Local Apple M3 results below. Full display, denial, revocation, disconnect, resize and minimum OS testing remain open. |
| Windows x64 MSVC | C++20, Windows SDK with C++/WinRT, D3D11 and Media Foundation. Windows Graphics Capture picker and two-frame pool. Camera selection through confirmation dialogs, then MediaFrameReader BGRA8. | Pending native build and desktop tests. |
| Linux X11 | System Python 3, PyGObject, GTK 3 and GStreamer. Explicit whole X11 desktop via ximagesrc. Single windows require a ScreenCast portal supporting window selection and PipeWire. V4L2 camera picker requires read and write access. | Pending desktop tests. X11 desktop selection spans the root window. Occlusion, compositor effects and minimized windows can affect output. |
| Linux Wayland | Desktop portal with ScreenCast support, D-Bus, PipeWire and GStreamer. The compositor determines offered source types. Camera access is for unsandboxed V4L2 sessions. | Pending GNOME and KDE checks. No direct X11 fallback on Wayland. |

For Ubuntu 24.04 install the runtime components needed for your session alongside the Studio build prerequisites.

```sh
sudo apt install python3-gi python3-dbus gir1.2-gtk-3.0 gir1.2-gstreamer-1.0 gir1.2-gst-plugins-base-1.0 gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-x gstreamer1.0-pipewire xdg-desktop-portal
```

Use the matching desktop portal backend. A missing service, plugin, device, unsupported format or a denied request prevents that session from starting. The helpers run locally. A bare copy of the Studio executable does not include the macOS or Windows helper.

### Manual capture checks

Launch `cargo run --locked --release -p asciify-studio -- --capture-check` for opt-in terminal counters and teardown timings. The normal invocation does not emit these diagnostics. For each adapter:

1. Cancel selection, then deny access if the OS offers the choice. Confirm the preview clears, no stream continues and a retry is possible. Verify an unavailable or disconnected source reports an error.
2. Choose a synthetic test window, resize and close it, repeat with a display and check permissions and OS indicators. On Wayland record which choices are exposed by the compositor.
3. Select a camera and change rendering controls. Stop, check that the indicator goes out and verify another application can acquire the device. Restart, switch sources and repeat with device removal or permission revocation.
4. Stop while starting, while rendering and in full screen. Close Studio during capture. Check for remaining helper processes, late frames and device activity. Record timing, adapter and dimensions only.

On 2026-12-12, macOS 27.3 arm64 with Apple M3 and the system Metal driver, a user-selected ScreenCaptureKit stream delivered 1660 × 1080 BGRA (656 inputs, 655 submissions, no mailbox drops). Switching to AVFoundation cleared the preview in 0.36 ms and acknowledged helper exit in 38.82 ms. Camera delivery was 1920 × 1080 BGRA (270 inputs, 263 submissions, 3 mailbox replacements). Camera stop cleared preview state in 0.32 ms and acknowledged exit in 180.00 ms. These timings cover application state and helper exit. The operator confirmed window and camera previews and successful stop. Physical indicator timing and independent device reacquisition were not measured.
