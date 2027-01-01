# CastCue

A small native Windows recorder built with Rust, eframe and FFmpeg.

![CastCue main window](castcue.png)

## Record your first video

1. Choose **Full screen** for the primary display, or **Select area** and drag over a frozen view of it. Press Esc to cancel. Select at least 64 × 64 pixels. A purple frame stays on your desktop and CastCue previews the area live. Drag the size label to move it or pull an edge or corner to resize. You can work through the open center. Double-click the size label or press **Ctrl + Shift + M** to expand the selection to the primary display. Repeat to restore the previous size and position. Choose **Full screen** to remove the selection frame.
2. **Computer sound** is checked by default. Clear it to leave out playback audio. Choose a microphone and camera if you want them. Both start off on first launch. Click **Refresh** after plugging something in. The microphone meter responds to sound. Green indicates normal levels, amber is loud and red is near clipping. The camera starts in the lower right. Drag it to move it or pull any corner to resize.
3. For precise placement, click **Place camera on screen**. Drag over the desktop snapshot inside the recording area. Press Enter to accept or Esc to undo. The camera uses a centered 16:9 crop. Position and size are fixed when recording starts.
4. Click **Start recording** or press **Ctrl + Shift + S**. CastCue minimizes and counts from 5 to 0. Click the number or press the shortcut again to cancel. Recording starts only after the countdown disappears.
5. Click **Pause** or press **Ctrl + Shift + P**. The frame turns amber and the timer freezes. **Resume** or the same shortcut continues immediately without a new countdown. The timer shows recorded hours, minutes and seconds, excluding pauses.
6. Click **Stop** on the frame, even while paused, or press **Ctrl + Shift + S** again. The shortcut works in other apps while CastCue is running. **Ctrl + Shift + F8** also stops recording if available.
7. Click **Play your recording** or open **My recordings** to see the MP4 files in the CastCue folder under Windows Videos.

![Camera placement with a synthetic test pattern and microphone tone](preview.png)

## Sound check

**Reduce speaker echo** is on by default and remembers your choice. With both the mic and **Computer sound** enabled, CastCue uses the original playback as a reference for acoustic echo cancellation (AEC3) on the microphone. You can talk over playback. The meters show levels before echo removal. If you use headphones or want the unprocessed mic, clear the checkbox.

Cleanup runs locally when you stop, before gain and mixing. Allow some extra saving time and about 35 MB per minute of temporary audio space. CastCue copies the encoded video without re-encoding it. Each segment uses fresh echo cancellation after a pause. The temporary mono microphone and stereo playback files are removed after processing. If saving fails, check the recording's `.parts` folder for recoverable files.

Before recording, select **Sound check** and speak over the computer audio you plan to record. The meters estimate the individual peaks after the gain adjustments, before mixing and limiting. Start with speech peaking around −12 to −6 dBFS and background audio around −24 to −15 dBFS. Use **Clear peaks** to measure again. If the input itself is distorted, reduce the physical microphone gain.

**Voice first** sets the microphone to +6 dB and computer audio to −6 dB. **Reset** returns both to 0 dB. The sliders change future recordings only and leave Windows volume settings alone. **Done** returns to the recorder. Each source must be enabled on the main screen to see its meter.

CastCue saves both gain values, the selected camera, microphone, computer sound checkbox, capture rectangle, pre-maximize rectangle, and camera overlay size and position in `%LOCALAPPDATA%\CastCue\settings.json`. It restores them on launch. If a device is disconnected, its selection stays saved. Reconnect it and click **Refresh**, or select **Off**. The rectangle is kept within the primary display if its resolution changes.

**Computer sound** uses the Windows default playback device when each recording or resumed segment starts. Audio routed to other outputs is outside the mix. Pause and resume after switching outputs. With both sound sources on, microphone and playback audio are mixed into a single stereo track. To record silently, turn the microphone off and clear **Computer sound**.

Selecting a device starts live monitoring immediately and keeps it active after recording stops. Select **Off** or close CastCue to release it. Restore the window while recording to see the live meter and camera. The frame turns red and locks while recording. On supported Windows systems, CastCue excludes its own window and frame from both the FFmpeg preview and the video, so windows behind them remain visible. This also hides CastCue from other capture tools that respect [Windows display affinity](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity). Keep CastCue minimized if the preview reports that exclusion is unavailable.

CastCue records one primary display region, computer playback, one optional microphone and one optional camera. Broadcasting is still planned. The screen picker holds a temporary screenshot in memory. If a device fails, check Windows camera or microphone permissions and close other apps using that device.

Pause releases the capture devices. Resume reopens them, so a camera may take a moment to reconnect. The recording area stays fixed until you stop. CastCue joins the active segments into a single MP4 without re-encoding. Temporary clips are stored in a .parts directory beside the output and removed after a successful save. If joining fails, the clips remain there for recovery.

## Run from source

Install Rust for Windows with MSVC build tools. Run `cargo run --release` from this folder. The executable is target/release/castcue.exe.

FFmpeg needs gdigrab, dshow, libx264 and AAC. Set CASTCUE_FFMPEG to the full path of a trusted executable to override detection. Otherwise the app checks for ffmpeg.exe beside CastCue, the installed Python 3.9 imageio-ffmpeg 7.1 binary on this PC, then ffmpeg.exe on PATH. Python itself is not required.

Run `cargo test --release -- --include-ignored --skip loopback_signal` for the non-hardware tests. They include all eight camera, microphone and computer sound combinations and check the decoded frequencies. The optional `cargo test --release loopback_signal -- --ignored` opens the default output device and plays a short, quiet tone to verify Windows loopback capture. Check real hardware separately by recording a clap on camera with the intended microphone, then reviewing synchronization at the start and end of a longer clip.

## Capture design and OBS findings

[OBS display capture](https://github.com/obsproject/obs-studio/blob/master/plugins/win-capture/duplicator-monitor-capture.c) supports DXGI desktop duplication and Windows Graphics Capture. OBS also has separate [DirectShow camera](https://github.com/obsproject/obs-studio/blob/master/plugins/win-dshow/win-dshow.cpp) and [WASAPI audio](https://github.com/obsproject/obs-studio/blob/master/plugins/win-wasapi/win-wasapi.cpp) plugins. The useful design lesson is to keep input selection independent of output transport. CastCue implements its own controls and process management in Rust.

For the first version, [FFmpeg Windows input devices](https://ffmpeg.org/ffmpeg-devices.html) handle capture. The picker converts a drag to primary-monitor pixels and rounds dimensions down to even values for YUV 4:2:0. The recorder passes the offsets and size to gdigrab at 30 fps. A single DirectShow input opens the chosen camera and microphone together before the first desktop frame is timestamped. This keeps device startup delays out of the screen timeline. Rust captures the default playback endpoint via CPAL and WASAPI loopback. A local named pipe delivers samples to FFmpeg, filling silent gaps when the endpoint is idle. FFmpeg scales and overlays the camera, mixes the selected sound sources, then writes H.264 and optional stereo AAC into a standard 30 fps MP4. While idle, separate FFmpeg processes supply the camera preview and peak meter. CastCue releases these devices before opening the recording session. During recording, the same FFmpeg process outputs the MP4, a 15 fps RGB preview and audio peak metadata. The worker sends q to finish cleanly. Test CPU load on high-resolution screens before adding faster capture or hardware encoding.

## Streaming plan

[OBS RTMP output](https://github.com/obsproject/obs-studio/blob/master/plugins/obs-outputs/rtmp-stream.c) handles connection and queued media separately from rendering. For CastCue, keep the same capture and composition settings. Add a separate live output with an explicit Go live action, connection status, reconnect handling and an independent stop control. Keep local recording usable if the connection drops.

- **YouTube Live** — use the ingest address and stream key from Live Control Room. Start with RTMPS, FLV, H.264, AAC, constant bitrate and two-second keyframes. For 30 fps this means a 60-frame GOP. Choose bitrate by resolution using [YouTube encoder guidance](https://support.google.com/youtube/answer/2853702?hl=en). The local recording quality settings are unsuitable for constant bitrate.
- **Twitch** — use the selected ingest endpoint with the app path and channel stream key. Start with bandwidthtest=true to check the connection in Twitch Inspector without going live. See [Twitch broadcasting documentation](https://dev.twitch.tv/docs/video-broadcast/).
- **Other destinations** — support custom ingest addresses for accounts that provide encoder access. Check each platform's eligibility and encoder settings before exposing a preset.

Keep stream keys out of command lines, logs and saved projects. A future implementation can pipe encoded FLV to an in-process publisher that handles the stream key. No service was connected or tested in this version.
