//! Feed Windows playback audio to FFmpeg without taking over its command stdin.
use cpal::{
    SampleFormat, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    process::Command,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::Pipes::*};

pub struct Loopback {
    name: String,
    format: &'static str,
    rate: u32,
    channels: u16,
    _stream: Stream,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    failed: mpsc::Receiver<String>,
}

impl Loopback {
    pub fn start() -> Result<Self, String> {
        Self::open().map_err(|e|format!("Computer sound unavailable. Check the default playback device or uncheck computer sound. {e}"))
    }
    fn open() -> Result<Self, Box<dyn std::error::Error>> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("No playback device")?;
        let config = device.default_output_config()?;
        let rate = config.sample_rate().0;
        let channels = config.channels();
        let sample = config.sample_format();
        let format = match sample {
            SampleFormat::F32 => "f32le",
            SampleFormat::I16 => "s16le",
            SampleFormat::I32 => "s32le",
            SampleFormat::F64 => "f64le",
            _ => return Err("Unsupported playback sample format".into()),
        };
        let name = format!(
            r"\\.\pipe\castcue-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        );
        let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
        // Nonblocking until FFmpeg connects. A failed camera open must not
        // strand this thread waiting for a pipe reader.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                262144,
                0,
                0,
                null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().into());
        }
        let pipe = unsafe { File::from_raw_handle(handle) };
        let (tx, rx) = mpsc::sync_channel(64);
        let (fail, failed) = mpsc::channel();
        let device_error = fail.clone();
        // CPAL opens a WASAPI loopback stream when the input is a render endpoint.
        let stream = device.build_input_stream_raw(
            &config.config(),
            sample,
            move |data, _| {
                let _ = tx.try_send(data.bytes().to_vec());
            },
            move |e| {
                let _ = device_error.send(e.to_string());
            },
            None,
        )?;
        stream.play()?;
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let stride = sample.sample_size() * usize::from(channels);
        let worker = thread::spawn(move || {
            if let Err(e) = write_audio(pipe, rx, rate, stride, &done) {
                let _ = fail.send(e.to_string());
            }
        });
        Ok(Self {
            name,
            rate,
            channels,
            format,
            _stream: stream,
            stop,
            worker: Some(worker),
            failed,
        })
    }
    pub fn input(&self, c: &mut Command) {
        c.args([
            "-thread_queue_size",
            "128",
            "-f",
            self.format,
            "-ar",
            &self.rate.to_string(),
            "-ac",
            &self.channels.to_string(),
            "-probesize",
            "32",
            "-analyzeduration",
            "1",
            "-i",
            &self.name,
        ]);
    }
    pub fn error(&self) -> Option<String> {
        self.failed.try_recv().ok()
    }
}
impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn write_audio(
    mut pipe: File,
    rx: mpsc::Receiver<Vec<u8>>,
    rate: u32,
    stride: usize,
    stop: &AtomicBool,
) -> io::Result<()> {
    while !stop.load(Ordering::Acquire) {
        if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) } != 0 {
            break;
        }
        match unsafe { GetLastError() } {
            ERROR_PIPE_CONNECTED => break,
            ERROR_PIPE_LISTENING => thread::sleep(Duration::from_millis(5)),
            e => return Err(io::Error::from_raw_os_error(e as i32)),
        }
    }
    // Drop packets from before FFmpeg opened the pipe. WASAPI can go
    // completely idle during silence, but FFmpeg still needs a clocked track.
    while rx.try_recv().is_ok() {}
    let start = Instant::now();
    let mut queue = VecDeque::new();
    let mut written = 0u64;
    while !stop.load(Ordering::Acquire) {
        thread::sleep(Duration::from_millis(5));
        for packet in rx.try_iter() {
            queue.extend(packet)
        }
        let due = (start
            .elapsed()
            .saturating_sub(Duration::from_millis(25))
            .as_secs_f64()
            * rate as f64) as u64;
        let frames = due.saturating_sub(written).min(u64::from(rate) / 20);
        if frames == 0 {
            continue;
        }
        let bytes = frames as usize * stride;
        let mut block: Vec<u8> = queue.drain(..bytes.min(queue.len())).collect();
        block.resize(bytes, 0);
        let mut remaining = &block[..];
        while !remaining.is_empty() && !stop.load(Ordering::Acquire) {
            match pipe.write(remaining)? {
                0 => thread::sleep(Duration::from_millis(3)),
                n => remaining = &remaining[n..],
            }
        }
        written += frames;
    }
    Ok(())
}
#[test]
#[ignore = "opens the Windows playback device and plays a short test tone"]
fn loopback_signal() {
    let audio = Loopback::start().unwrap();
    let mut c = crate::capture::command();
    audio.input(&mut c);
    let mut child = c
        .args([
            "-t", "2", "-ac", "1", "-ar", "8000", "-f", "s16le", "pipe:1",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let t = Instant::now();
    thread::sleep(Duration::from_millis(500));
    let tone = thread::spawn(|| {
        let device = cpal::default_host().default_output_device().unwrap();
        let cfg = device.default_output_config().unwrap().config();
        let mut phase = 0f32;
        let stream = device
            .build_output_stream(
                &cfg,
                move |out: &mut [f32], _| {
                    for frame in out.chunks_mut(cfg.channels as usize) {
                        frame.fill(phase.sin() * 0.025);
                        phase += std::f32::consts::TAU * 654. / cfg.sample_rate.0 as f32;
                    }
                },
                |_| {},
                None,
            )
            .unwrap();
        stream.play().unwrap();
        thread::sleep(Duration::from_millis(550));
    });
    let mut stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).unwrap();
        bytes
    });
    while child.try_wait().unwrap().is_none() {
        if t.elapsed() > Duration::from_secs(6) {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    tone.join().unwrap();
    let bytes = reader.join().unwrap();
    let out = child.wait_with_output().unwrap();
    eprintln!(
        "{} bytes, status {:?}, error {:?}, {}",
        bytes.len(),
        out.status,
        audio.error(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success() && bytes.len() >= 31000);
    let values: Vec<_> = bytes
        .chunks_exact(2)
        .map(|v| i16::from_le_bytes([v[0], v[1]]) as f32)
        .collect();
    let level = values
        .chunks_exact(800)
        .map(|chunk| {
            let (mut x, mut y) = (0., 0.);
            for (i, v) in chunk.iter().enumerate() {
                let p = i as f32 * std::f32::consts::TAU * 654. / 8000.;
                x += v * p.sin();
                y += v * p.cos();
            }
            x.hypot(y) / 400.
        })
        .fold(0f32, f32::max);
    eprintln!("654 Hz peak {level}");
    assert!(level > 1.);
}
