use crate::{BG, INK, LILAC, MUTED, VIOLET, WHITE, button, center, label, r};
use cpal::{
    SampleFormat, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use eframe::egui::*;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Gains {
    pub microphone: i32,
    pub computer: i32,
    pub echo_cancel: bool,
}
impl Default for Gains {
    fn default() -> Self {
        Self {
            microphone: 0,
            computer: 0,
            echo_cancel: true,
        }
    }
}
impl Gains {
    pub const VOICE_FIRST: Self = Self {
        microphone: 6,
        computer: -6,
        echo_cancel: true,
    };
    pub fn clamp(&mut self) {
        self.microphone = self.microphone.clamp(-30, 18);
        self.computer = self.computer.clamp(-30, 18);
    }
}

// Only aggregate peaks while the user has the sound check open. No need
// for a second encoder or to play the microphone back through the speakers.
struct PlaybackMeter {
    _stream: Stream,
    peak: Arc<AtomicU32>,
}
impl PlaybackMeter {
    fn open() -> Result<Self, Box<dyn std::error::Error>> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("No output")?;
        let config = device.default_output_config()?;
        let peak = Arc::new(AtomicU32::new(0));
        let callback = peak.clone();
        let error = peak.clone();
        let stream = device.build_input_stream_raw(
            &config.config(),
            config.sample_format(),
            move |data, _| {
                let level = match data.sample_format() {
                    SampleFormat::F32 => max_sample::<f32>(data),
                    SampleFormat::F64 => max_sample::<f64>(data),
                    SampleFormat::I16 => max_sample::<i16>(data),
                    SampleFormat::I32 => max_sample::<i32>(data),
                    _ => f32::INFINITY,
                };
                callback.fetch_max(level.to_bits(), Ordering::Relaxed);
            },
            move |_| {
                error.store(f32::INFINITY.to_bits(), Ordering::Relaxed);
            },
            None,
        )?;
        stream.play()?;
        Ok(Self {
            _stream: stream,
            peak,
        })
    }
    fn read(&self) -> Option<f32> {
        let value = f32::from_bits(
            self.peak
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                    if v == f32::INFINITY.to_bits() {
                        None
                    } else {
                        Some(0)
                    }
                })
                .ok()?,
        );
        Some(20. * value.log10())
    }
}
fn max_sample<T: cpal::SizedSample>(data: &cpal::Data) -> f32
where
    f32: cpal::FromSample<T>,
{
    data.as_slice::<T>()
        .unwrap_or_default()
        .iter()
        .map(|v| v.to_sample::<f32>().abs())
        .fold(0., f32::max)
}

struct Meter {
    recent: f32,
    highest: f32,
}
impl Default for Meter {
    fn default() -> Self {
        Self {
            recent: -100.,
            highest: -100.,
        }
    }
}
impl Meter {
    fn draw(
        &mut self,
        ui: &mut Ui,
        y: f32,
        mic: bool,
        source: Result<f32, &str>,
        gain: &mut i32,
        dt: f32,
    ) {
        let p = ui.painter().clone();
        p.rect_filled(r(28., y, 744., 144.), 18, WHITE);
        label(
            &p,
            50.,
            y + 26.,
            if mic { "Microphone" } else { "Computer sound" },
            20.,
            INK,
        );
        let Ok(db) = source else {
            label(&p, 50., y + 79., source.unwrap_err(), 16., MUTED);
            return;
        };
        self.highest = self.highest.max(db);
        self.recent = db.max(self.recent - 28. * dt).max(-100.);
        let pos = |db: f32| 50. + 700. * ((db + 60.) / 60.).clamp(0., 1.);
        let value = self.recent + *gain as f32;
        let highest = self.highest + *gain as f32;
        let warning = Color32::from_rgb(191, 54, 66);
        let peak = if highest <= -60. {
            "Waiting for sound".to_owned()
        } else if highest >= 0. {
            "Too loud • lower gain".to_owned()
        } else {
            format!("Peak  {highest:.1} dBFS")
        };
        p.text(
            pos2(750., y + 26.),
            Align2::RIGHT_CENTER,
            peak,
            FontId::proportional(16.),
            if highest >= 0. { warning } else { INK },
        );
        let (lo, hi) = if mic { (-12., -6.) } else { (-24., -15.) };
        label(
            &p,
            263.,
            y + 26.,
            format!("Aim for {lo} to {hi} dBFS"),
            15.,
            MUTED,
        );
        for i in 0..60 {
            let level = i as f32 - 60.;
            let color = if level >= value {
                if (lo..hi).contains(&level) {
                    Color32::from_rgb(175, 226, 206)
                } else {
                    LILAC
                }
            } else if level >= -3. {
                warning
            } else if level >= -6. {
                Color32::from_rgb(239, 163, 38)
            } else {
                Color32::from_rgb(28, 169, 127)
            };
            p.rect_filled(r(pos(level), y + 49., 9., 18.), 2, color);
        }
        if highest > -60. {
            let x = pos(highest);
            p.line_segment(
                [pos2(x, y + 44.), pos2(x, y + 72.)],
                Stroke::new(2.5_f32, INK),
            );
        }
        label(&p, 50., y + 105., "Gain", 16., INK);
        ui.scope_builder(
            UiBuilder::new().max_rect(r(110., y + 85., 550., 40.)),
            |ui| {
                ui.spacing_mut().slider_width = 540.;
                ui.spacing_mut().interact_size.y = 40.;
                ui.add(
                    Slider::new(gain, -30..=18)
                        .show_value(false)
                        .trailing_fill(true),
                );
            },
        );
        let tag = r(665., y + 88., 84., 34.);
        p.rect_filled(tag, 9, BG);
        center(&p, tag, &format!("{:+} dB", *gain), 16., VIOLET);
    }
}

pub struct Check {
    playback: Option<PlaybackMeter>,
    computer_on: bool,
    mic: Meter,
    computer: Meter,
    last: Instant,
}
impl Check {
    pub fn new(computer_on: bool) -> Self {
        Self {
            playback: if computer_on {
                PlaybackMeter::open().ok()
            } else {
                None
            },
            computer_on,
            mic: Meter::default(),
            computer: Meter::default(),
            last: Instant::now(),
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, gains: &mut Gains, mic: Result<f32, &str>) -> bool {
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        let p = ui.painter().clone();
        let dt = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        label(&p, 30., 35., "Sound check", 27., INK);
        label(
            &p,
            30.,
            73.,
            "Speak normally and play your usual audio. Adjust each peak toward the green range.",
            16.,
            MUTED,
        );
        if button(ui, r(622., 16., 150., 39.), "Clear peaks", LILAC, VIOLET) {
            self.mic = Meter::default();
            self.computer = Meter::default();
        }
        self.mic
            .draw(ui, 103., true, mic, &mut gains.microphone, dt);
        let playback = if self.computer_on {
            self.playback
                .as_ref()
                .and_then(PlaybackMeter::read)
                .ok_or("Playback unavailable. Check the Windows output and reopen Sound check.")
        } else {
            Err("Turn on Computer sound on the main screen to check its level.")
        };
        self.computer
            .draw(ui, 259., false, playback, &mut gains.computer, dt);
        label(
            &p,
            30.,
            431.,
            "Recording levels only. Voice first raises the mic by 6 dB and lowers computer sound by 6 dB.",
            15.,
            MUTED,
        );
        if button(ui, r(28., 463., 157., 52.), "Voice first", LILAC, VIOLET) {
            *gains = Gains {
                echo_cancel: gains.echo_cancel,
                ..Gains::VOICE_FIRST
            };
        }
        if button(ui, r(197., 463., 132., 52.), "Reset", WHITE, INK) {
            *gains = Gains {
                echo_cancel: gains.echo_cancel,
                ..Gains::default()
            };
        }
        ui.scope_builder(UiBuilder::new().max_rect(r(350., 463., 245., 52.)), |ui| {
            ui.spacing_mut().interact_size.y = 52.;
            ui.spacing_mut().icon_width = 20.;
            ui.spacing_mut().icon_spacing = 8.;
            ui.checkbox(&mut gains.echo_cancel, RichText::new("Reduce speaker echo").size(16.).color(INK))
                .on_hover_text("When your mic and Computer sound are both on, remove speaker pickup from the mic while saving. The meters show levels before cleanup.");
        });
        button(ui, r(602., 463., 170., 52.), "Done", VIOLET, WHITE)
            || ui.input(|i| i.key_pressed(Key::Escape))
    }
}
