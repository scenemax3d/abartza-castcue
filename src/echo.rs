//! Remove speaker pickup before applying either recording gain. Process one
//! segment at a time so a device change on resume resets the acoustic path.
use crate::{capture::command, mixer::Gains};
use aec3::{nodes::audio::AudioFormat, pipelines::linear};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::Path,
    process::Stdio,
};

const N: usize = 480; // 10 ms at 48 kHz

fn read_block(input: &mut impl Read, samples: &mut [f32]) -> io::Result<usize> {
    let mut bytes = [0; N * 8];
    let len = samples.len() * 4;
    let mut used = 0;
    while used < len {
        let n = input.read(&mut bytes[used..len])?;
        if n == 0 {
            break;
        }
        used += n;
    }
    for (x, b) in samples.iter_mut().zip(bytes.chunks_exact(4)) {
        *x = f32::from_le_bytes(b.try_into().unwrap());
    }
    Ok(used / 4)
}

fn mix(
    mut mic: impl Read,
    mut pc: impl Read,
    mut dest: impl Write,
    gains: Gains,
) -> io::Result<()> {
    let format = AudioFormat::ten_ms(48_000, 1);
    // DirectShow starts before the loopback pipe opens. Allow for up to
    // roughly a second of startup skew in addition to acoustic propagation.
    let mut config = aec3::api::config::EchoCanceller3Config::default();
    config.delay.num_filters = 10;
    let mut aec = linear::builder(format, format)
        .aec3_config(config)
        .enable_gain_controller2(false)
        .enable_noise_suppression(false)
        .enable_post_filter(false)
        .build()
        .map_err(io::Error::other)?;
    let voice = 10_f32.powf(gains.microphone as f32 / 20.);
    let playback = 10_f32.powf(gains.computer as f32 / 20.);
    let mut capture = [0.; N];
    let mut reference = [0.; N];
    let mut clean = [0.; N];
    let mut stereo = [0.; N * 2];
    loop {
        let m = read_block(&mut mic, &mut capture)?;
        let p = read_block(&mut pc, &mut stereo)? / 2;
        if m.max(p) == 0 {
            break;
        }
        for (x, pair) in reference.iter_mut().zip(stereo.chunks_exact(2)) {
            *x = (pair[0] + pair[1]) * 0.5;
        }
        aec.handle_render_frame(&reference)
            .map_err(io::Error::other)?;
        if !aec
            .process_capture_frame(&capture, &mut clean)
            .map_err(io::Error::other)?
        {
            return Err(io::Error::other(
                "No microphone output from echo cancellation",
            ));
        }
        for (pair, x) in stereo.chunks_exact(2).zip(clean).take(m.max(p)) {
            for sample in pair {
                dest.write_all(&(*sample * playback + x * voice).to_le_bytes())?;
            }
        }
    }
    dest.flush()
}

pub fn save(file: &Path, gains: Gains) -> io::Result<()> {
    let mic = file.with_extension("mic");
    let pc = file.with_extension("pc");
    let output = file.with_extension("mixed.mp4");
    let input = |path: &Path| -> io::Result<_> {
        let f = File::open(path)?;
        if f.metadata()?.len() == 0 {
            return Err(io::Error::other("Empty audio input"));
        }
        Ok(BufReader::new(f))
    };
    let (voice, playback) = (input(&mic)?, input(&pc)?);
    let mut encoder = command()
        .args([
            "-nostdin", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0", "-i",
        ])
        .arg(file)
        .args([
            "-map",
            "1:v:0",
            "-map",
            "0:a:0",
            "-c:v",
            "copy",
            "-af",
            "alimiter=limit=0.95:level=0:latency=1",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
        ])
        .arg(&output)
        .stdin(Stdio::piped())
        .spawn()?;
    let result = mix(
        voice,
        playback,
        BufWriter::new(encoder.stdin.take().unwrap()),
        gains,
    );
    let status = encoder.wait()?;
    result?;
    if !status.success() {
        return Err(io::Error::other("Could not encode cleaned audio"));
    }
    fs::rename(output, file)?;
    fs::remove_file(mic)?;
    fs::remove_file(pc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_echo_and_local_voice() {
        let mut seed = 123u32;
        let mut render = Vec::new();
        let mut microphone = Vec::new();
        let mut pc = Vec::new();
        let delay = N * 12;
        for i in 0..48000 * 6 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = (seed as i32 as f32 / i32::MAX as f32) * 0.2;
            render.push(x);
            pc.extend(x.to_le_bytes());
            pc.extend(x.to_le_bytes());
            let near = if i >= 48000 * 4 {
                0.1 * (i as f32 * 0.057).sin()
            } else {
                0.
            };
            microphone.extend(
                (near
                    + if i >= delay {
                        render[i - delay] * 0.5
                    } else {
                        0.
                    })
                .to_le_bytes(),
            );
        }
        let mut out = vec![];
        mix(&microphone[..], &pc[..], &mut out, Gains::default()).unwrap();
        assert_eq!(out.len(), pc.len());
        let residual: Vec<_> = out
            .chunks_exact(8)
            .zip(render)
            .map(|(b, x)| f32::from_le_bytes(b[..4].try_into().unwrap()) - x)
            .collect();
        let rms = |s: &[f32]| (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt();
        let echo = rms(&residual[48000 * 3..48000 * 4]);
        // Measure the actual local tone, so leftover noise can't pass as speech.
        let (mut re, mut im) = (0., 0.);
        for (i, x) in residual[48000 * 5..].iter().enumerate() {
            let (s, c) = (i as f32 * 0.057).sin_cos();
            re += x * c;
            im += x * s;
        }
        let speech = re.hypot(im) / 24000.;
        eprintln!("echo rms {echo}, local amplitude {speech}");
        assert!(echo < 0.015);
        assert!((0.07..0.12).contains(&speech));
    }
}
