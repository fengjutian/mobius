//! Playing a video file.
//!
//! The decoding is done by `ffmpeg-next`, the Rust bindings of FFmpeg, in the
//! process of the editor: one thread per open video reads packets and turns
//! them into pictures or samples. The sound is played by `cpal`.
//!
//! Nothing here knows about winit, wgpu or the document tabs. A [`Player`]
//! starts from a path, says how long the video is, hands out RGBA pictures in
//! order, and plays its sound. The caller decides where the picture goes and
//! what a control does.
//!
//! The formats are the ones the linked FFmpeg was built with; the editor does
//! not keep a list of codecs of its own.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::StreamTrait;
use ffmpeg_next as ffmpeg;

/// The files that FFmpeg can open as a video. These are containers rather
/// than codecs: what is inside is FFmpeg's business.
const EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "3gp",
];

/// One second in the time base of the format context (`AV_TIME_BASE`).
const MICROSECONDS: f64 = 1_000_000.0;

/// Whether a file of this kind is a video the editor tries to play.
pub fn supports(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

/// What the player needs to know about a video before the first picture.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    /// How long the video is, in seconds. `0.0` when the file does not say.
    pub duration: f64,
    /// How many pictures there are in a second.
    pub fps: f64,
    /// Whether the file has a sound track at all.
    pub has_audio: bool,
}

/// One decoded picture, in the order of the screen.
pub struct Frame {
    /// Where in the video the picture is, in seconds from the place the
    /// decoder started (a seek starts a new count from zero).
    pub time: f64,
    /// `width * height * 4` bytes of RGBA.
    pub rgba: Vec<u8>,
}

/// Starts FFmpeg once (or again: it is idempotent) and says why when it
/// cannot.
fn start_ffmpeg() -> Result<(), String> {
    ffmpeg::init().map_err(|error| format!("ffmpeg: {error}"))
}

/// Turns a time in seconds into the time base of a stream.
fn pts_of(seconds: f64, time_base: ffmpeg::Rational) -> i64 {
    let denominator = f64::from(time_base.denominator());
    if denominator <= 0.0 {
        return 0;
    }
    (seconds * denominator / f64::from(time_base.numerator()).max(1.0)) as i64
}

/// Reads the header of a video.
pub fn probe(path: &Path) -> Result<VideoInfo, String> {
    start_ffmpeg()?;
    let input = ffmpeg::format::input(path).map_err(|error| format!("{error}"))?;
    let video = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or_else(|| "the file has no video stream".to_owned())?;
    let context = ffmpeg::codec::context::Context::from_parameters(video.parameters())
        .map_err(|error| format!("{error}"))?;
    let decoder = context
        .decoder()
        .video()
        .map_err(|error| format!("{error}"))?;
    let (width, height) = (decoder.width(), decoder.height());
    if width == 0 || height == 0 {
        return Err("the video has no picture".to_owned());
    }
    let time_base = video.time_base();
    let rate = |rate: ffmpeg::Rational| {
        (rate.numerator() > 0 && rate.denominator() > 0)
            .then(|| f64::from(rate.numerator()) / f64::from(rate.denominator()))
            .filter(|fps| fps.is_finite() && *fps > 0.0)
    };
    let fps = rate(video.avg_frame_rate())
        .or_else(|| rate(video.rate()))
        .unwrap_or(30.0);
    let duration = if input.duration() > 0 {
        input.duration() as f64 / MICROSECONDS
    } else if video.duration() > 0 {
        video.duration() as f64 * f64::from(time_base.numerator())
            / f64::from(time_base.denominator()).max(1.0)
    } else {
        0.0
    };
    let has_audio = input.streams().best(ffmpeg::media::Type::Audio).is_some();
    Ok(VideoInfo {
        width,
        height,
        duration,
        fps,
        has_audio,
    })
}

/// One picture in RGBA, copied out of the frame FFmpeg filled.
fn rgba_of(frame: &ffmpeg::util::frame::video::Video, width: u32, height: u32) -> Vec<u8> {
    let stride = frame.stride(0);
    let row = width as usize * 4;
    let mut rgba = Vec::with_capacity(row * height as usize);
    let data = frame.data(0);
    for line in 0..height as usize {
        let start = line * stride;
        rgba.extend_from_slice(&data[start..start + row]);
    }
    rgba
}

/// Puts a picture on its way, waiting when the window is not keeping up.
///
/// The answer is false when the decoder has been told to stop.
fn send_frame(send: &SyncSender<Frame>, mut frame: Frame, cancel: &AtomicBool) -> bool {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        match send.try_send(frame) {
            Ok(()) => return true,
            Err(TrySendError::Full(returned)) => {
                frame = returned;
                std::thread::sleep(Duration::from_millis(4));
            }
            Err(TrySendError::Disconnected(_)) => return false,
        }
    }
}

/// Receives decoded pictures from the decoder and scales them to RGBA.
#[allow(clippy::too_many_arguments)]
fn receive_pictures(
    decoder: &mut ffmpeg::decoder::Video,
    scaler: &mut ffmpeg::software::scaling::Context,
    width: u32,
    height: u32,
    target: i64,
    time_base: ffmpeg::Rational,
    segment: f64,
    fps: f64,
    next: &mut u64,
    cancel: &AtomicBool,
    send: &SyncSender<Frame>,
) -> bool {
    let mut decoded = ffmpeg::util::frame::video::Video::empty();
    let mut scaled = ffmpeg::util::frame::video::Video::empty();
    while decoder.receive_frame(&mut decoded).is_ok() {
        let pts = decoded.pts();
        if pts.is_some_and(|pts| pts < target) {
            continue;
        }
        if scaler.run(&decoded, &mut scaled).is_err() {
            continue;
        }
        let index = *next;
        *next += 1;
        let time = match pts {
            Some(pts) => {
                pts as f64 * f64::from(time_base.numerator())
                    / f64::from(time_base.denominator()).max(1.0)
                    - segment
            }
            None => index as f64 / fps,
        };
        let frame = Frame {
            time: time.max(0.0),
            rgba: rgba_of(&scaled, width, height),
        };
        if !send_frame(send, frame, cancel) {
            return false;
        }
    }
    true
}

/// One decoding thread and the pictures it has made.
struct Decoder {
    frames: Receiver<Frame>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    eof: bool,
}

impl Decoder {
    fn start(path: &Path, at: f64, width: u32, height: u32, fps: f64) -> Result<Self, String> {
        start_ffmpeg()?;
        let mut input = ffmpeg::format::input(path).map_err(|error| format!("{error}"))?;
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or_else(|| "the file has no video stream".to_owned())?;
        let stream_index = stream.index();
        let time_base = stream.time_base();
        let context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .map_err(|error| format!("{error}"))?;
        let mut decoder = context
            .decoder()
            .video()
            .map_err(|error| format!("{error}"))?;
        decoder.set_packet_time_base(time_base);
        if at > 0.0 {
            let ts = (at * MICROSECONDS) as i64;
            input.seek(ts, ..ts).map_err(|error| format!("{error}"))?;
            decoder.flush();
        }
        let target = if at > 0.0 {
            pts_of(at, time_base)
        } else {
            i64::MIN
        };
        let (send, frames) = sync_channel::<Frame>(2);
        let cancel = Arc::new(AtomicBool::new(false));
        let thread_cancel = Arc::clone(&cancel);
        let thread = std::thread::spawn(move || {
            // The scaler is made here and not before the thread: a scaler is
            // not safe to move between threads.
            let Ok(mut scaler) = ffmpeg::software::scaling::Context::get(
                decoder.format(),
                decoder.width(),
                decoder.height(),
                ffmpeg::format::Pixel::RGBA,
                width,
                height,
                ffmpeg::software::scaling::flag::Flags::BILINEAR,
            ) else {
                return;
            };
            let mut next = 0u64;
            for (stream, packet) in input.packets() {
                if stream.index() != stream_index {
                    continue;
                }
                if decoder.send_packet(&packet).is_err() {
                    return;
                }
                if !receive_pictures(
                    &mut decoder,
                    &mut scaler,
                    width,
                    height,
                    target,
                    time_base,
                    at,
                    fps,
                    &mut next,
                    &thread_cancel,
                    &send,
                ) {
                    return;
                }
            }
            if decoder.send_eof().is_ok() {
                receive_pictures(
                    &mut decoder,
                    &mut scaler,
                    width,
                    height,
                    target,
                    time_base,
                    at,
                    fps,
                    &mut next,
                    &thread_cancel,
                    &send,
                );
            }
        });
        Ok(Self {
            frames,
            cancel,
            thread: Some(thread),
            eof: false,
        })
    }

    /// The next picture, if one is ready.
    fn try_next(&mut self) -> Option<Frame> {
        match self.frames.try_recv() {
            Ok(frame) => Some(frame),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.eof = true;
                None
            }
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Adds samples to the queue the sound device reads, waiting when it is full.
///
/// The answer is false when the decoder has been told to stop.
fn push_samples(
    queue: &Arc<Mutex<VecDeque<f32>>>,
    samples: &[f32],
    room: usize,
    cancel: &AtomicBool,
) -> bool {
    let mut at = 0;
    while at < samples.len() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let pushed = {
            let mut queue = queue.lock().expect("the sound queue");
            let left = room.saturating_sub(queue.len());
            if left == 0 {
                0
            } else {
                let take = left.min(samples.len() - at);
                queue.extend(samples[at..at + take].iter().copied());
                take
            }
        };
        at += pushed;
        if at < samples.len() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    true
}

/// Turns decoded sound frames into the samples the device wants.
#[allow(clippy::too_many_arguments)]
fn receive_samples(
    decoder: &mut ffmpeg::decoder::Audio,
    resampler: &mut ffmpeg::software::resampling::Context,
    rate: u32,
    layout: ffmpeg::ChannelLayout,
    target: i64,
    queue: &Arc<Mutex<VecDeque<f32>>>,
    room: usize,
    cancel: &AtomicBool,
) -> bool {
    let mut decoded = ffmpeg::util::frame::audio::Audio::empty();
    while decoder.receive_frame(&mut decoded).is_ok() {
        if decoded.pts().is_some_and(|pts| pts < target) {
            continue;
        }
        let source_rate = decoded.rate().max(1);
        let expected =
            (decoded.samples() as u64 * u64::from(rate) / u64::from(source_rate)) as usize + 64;
        let mut output = ffmpeg::util::frame::audio::Audio::new(
            ffmpeg::format::Sample::F32(ffmpeg::format::sample::Type::Packed),
            expected,
            layout,
        );
        if resampler.run(&decoded, &mut output).is_err() {
            continue;
        }
        let samples = output.plane::<f32>(0);
        if !push_samples(queue, samples, room, cancel) {
            return false;
        }
    }
    true
}

/// The sound of a video: a device that plays the samples, a queue between the
/// decoder and the device, and the thread that makes the samples.
struct Audio {
    stream: cpal::Stream,
    /// Kept alive for as long as the sound plays: dropping it stops decoding.
    _decoder: AudioDecoder,
}

impl Audio {
    fn start(path: &Path, at: f64) -> Option<Self> {
        use cpal::traits::{DeviceTrait, HostTrait};

        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let channels = usize::from(config.channels);
        let rate = config.sample_rate;
        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let stream = match format {
            cpal::SampleFormat::F32 => {
                let queue = Arc::clone(&queue);
                device
                    .build_output_stream(
                        &config,
                        move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                            let mut queue = queue.lock().expect("the sound queue");
                            for sample in data {
                                *sample = queue.pop_front().unwrap_or(0.0);
                            }
                        },
                        |_| {},
                        None,
                    )
                    .ok()?
            }
            cpal::SampleFormat::I16 => {
                let queue = Arc::clone(&queue);
                device
                    .build_output_stream(
                        &config,
                        move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                            let mut queue = queue.lock().expect("the sound queue");
                            for sample in data {
                                let value = queue.pop_front().unwrap_or(0.0).clamp(-1.0, 1.0);
                                *sample = (value * f32::from(i16::MAX)) as i16;
                            }
                        },
                        |_| {},
                        None,
                    )
                    .ok()?
            }
            cpal::SampleFormat::U16 => {
                let queue = Arc::clone(&queue);
                device
                    .build_output_stream(
                        &config,
                        move |data: &mut [u16], _: &cpal::OutputCallbackInfo| {
                            let mut queue = queue.lock().expect("the sound queue");
                            for sample in data {
                                let value = queue.pop_front().unwrap_or(0.0).clamp(-1.0, 1.0);
                                *sample = ((value * 0.5 + 0.5) * f32::from(u16::MAX)) as u16;
                            }
                        },
                        |_| {},
                        None,
                    )
                    .ok()?
            }
            _ => return None,
        };
        stream.play().ok()?;
        let decoder = AudioDecoder::start(path, at, rate, channels, queue)?;
        Some(Self {
            stream,
            _decoder: decoder,
        })
    }

    fn pause(&self) {
        let _ = self.stream.pause();
    }

    fn resume(&self) {
        let _ = self.stream.play();
    }
}

/// The thread that decodes the sound and fills the queue.
struct AudioDecoder {
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioDecoder {
    fn start(
        path: &Path,
        at: f64,
        rate: u32,
        channels: usize,
        queue: Arc<Mutex<VecDeque<f32>>>,
    ) -> Option<Self> {
        start_ffmpeg().ok()?;
        let mut input = ffmpeg::format::input(path).ok()?;
        let stream = input.streams().best(ffmpeg::media::Type::Audio)?;
        let stream_index = stream.index();
        let time_base = stream.time_base();
        let context = ffmpeg::codec::context::Context::from_parameters(stream.parameters()).ok()?;
        let mut decoder = context.decoder().audio().ok()?;
        decoder.set_packet_time_base(time_base);
        if at > 0.0 {
            let ts = (at * MICROSECONDS) as i64;
            input.seek(ts, ..ts).ok()?;
            decoder.flush();
        }
        let target = if at > 0.0 {
            pts_of(at, time_base)
        } else {
            i64::MIN
        };
        let thread_cancel = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&thread_cancel);
        let thread = std::thread::spawn(move || {
            // The resampler and the layout are made here: neither is safe to
            // move between threads.
            let Ok(channels) = i32::try_from(channels) else {
                return;
            };
            let layout = ffmpeg::ChannelLayout::default(channels);
            let source_layout = decoder.channel_layout();
            let source_layout = if source_layout.channels() <= 0 {
                ffmpeg::ChannelLayout::default(i32::from(decoder.channels()))
            } else {
                source_layout
            };
            let Ok(mut resampler) = ffmpeg::software::resampling::Context::get(
                decoder.format(),
                source_layout,
                decoder.rate(),
                ffmpeg::format::Sample::F32(ffmpeg::format::sample::Type::Packed),
                layout,
                rate,
            ) else {
                return;
            };
            let room = (rate as usize * channels as usize).max(1);
            for (stream, packet) in input.packets() {
                if stream.index() != stream_index {
                    continue;
                }
                if decoder.send_packet(&packet).is_err() {
                    return;
                }
                if !receive_samples(
                    &mut decoder,
                    &mut resampler,
                    rate,
                    layout,
                    target,
                    &queue,
                    room,
                    &thread_cancel,
                ) {
                    return;
                }
            }
            if decoder.send_eof().is_ok() {
                receive_samples(
                    &mut decoder,
                    &mut resampler,
                    rate,
                    layout,
                    target,
                    &queue,
                    room,
                    &thread_cancel,
                );
            }
        });
        Some(Self {
            cancel,
            thread: Some(thread),
        })
    }
}

impl Drop for AudioDecoder {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A video that can be played, paused, sought and shown.
pub struct Player {
    path: PathBuf,
    info: VideoInfo,
    decoder: Option<Decoder>,
    /// The place in the video that time 0 of the current decoder is at.
    segment: f64,
    frames: VecDeque<Frame>,
    shown: bool,
    playing: bool,
    ended: bool,
    anchor: Instant,
    anchor_position: f64,
    audio: Option<Audio>,
    error: Option<String>,
}

impl Player {
    /// Opens a video, reads its header and starts decoding its first picture.
    ///
    /// The first picture is not on the screen yet: the caller asks for it
    /// with [`Player::next_frame`].
    pub fn open(path: &Path) -> Result<Self, String> {
        let info = probe(path)?;
        let decoder = Decoder::start(path, 0.0, info.width, info.height, info.fps)?;
        Ok(Self {
            path: path.to_path_buf(),
            info,
            decoder: Some(decoder),
            segment: 0.0,
            frames: VecDeque::new(),
            shown: false,
            playing: false,
            ended: false,
            anchor: Instant::now(),
            anchor_position: 0.0,
            audio: None,
            error: None,
        })
    }

    pub fn info(&self) -> &VideoInfo {
        &self.info
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Where in the video the play head is, in seconds.
    pub fn position(&self) -> f64 {
        let position = if self.playing {
            self.anchor_position + self.anchor.elapsed().as_secs_f64()
        } else {
            self.anchor_position
        };
        if self.info.duration > 0.0 {
            position.min(self.info.duration)
        } else {
            position
        }
    }

    /// Starts (or resumes) playing.
    pub fn play(&mut self) {
        if self.error.is_some() || self.playing {
            return;
        }
        if self.ended {
            self.seek(0.0);
        }
        self.playing = true;
        if let Some(audio) = &self.audio {
            audio.resume();
        } else if self.info.has_audio {
            self.audio = Audio::start(&self.path, self.anchor_position);
        }
        // The clock starts once the sound device is ready: opening it takes
        // long enough that counting that time would make the first second
        // of the video go by before the first picture is shown.
        self.anchor = Instant::now();
    }

    /// Stops playing, keeping the play head where it is.
    pub fn pause(&mut self) {
        if !self.playing {
            return;
        }
        self.anchor_position = self.position();
        self.playing = false;
        if let Some(audio) = &self.audio {
            audio.pause();
        }
    }

    /// Plays if the video is standing still, and stops it otherwise.
    pub fn toggle(&mut self) {
        if self.playing {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Moves the play head and starts decoding from there.
    ///
    /// Whether the sound is moved too is part of the call: a seek during
    /// playback keeps listening from the new place.
    pub fn seek(&mut self, at: f64) {
        if self.error.is_some() {
            return;
        }
        let at = if self.info.duration > 0.0 {
            at.clamp(0.0, self.info.duration)
        } else {
            at.max(0.0)
        };
        let was_playing = self.playing;
        self.anchor_position = at;
        self.anchor = Instant::now();
        self.ended = false;
        self.frames.clear();
        self.shown = false;
        self.audio = None;
        self.decoder = None;
        match Decoder::start(
            &self.path,
            at,
            self.info.width,
            self.info.height,
            self.info.fps,
        ) {
            Ok(decoder) => {
                self.decoder = Some(decoder);
                self.segment = at;
                if was_playing && self.info.has_audio {
                    self.audio = Audio::start(&self.path, at);
                }
                self.anchor = Instant::now();
            }
            Err(error) => {
                self.playing = false;
                self.error = Some(error);
            }
        }
    }

    /// Says that the play head has reached the end, or that decoding stopped.
    ///
    /// The caller asks once a frame; the answer says whether the state on the
    /// screen changed (the video reached its end).
    pub fn tick(&mut self) -> bool {
        if !self.playing {
            return false;
        }
        let reached_the_end = self.info.duration > 0.0 && self.position() >= self.info.duration;
        let decoder_stopped = self.decoder.as_ref().is_some_and(|decoder| decoder.eof)
            && self.frames.is_empty()
            && self.shown;
        if reached_the_end || decoder_stopped {
            let at = if self.info.duration > 0.0 {
                self.info.duration
            } else {
                self.position()
            };
            self.anchor_position = at;
            self.playing = false;
            self.ended = true;
            self.audio = None;
            return true;
        }
        false
    }

    /// The picture that belongs on the screen now, if it is new.
    ///
    /// While the video plays, pictures that are already behind the play head
    /// are dropped without being shown: a slow upload does not make the
    /// video play in slow motion.
    pub fn next_frame(&mut self) -> Option<Frame> {
        let target = (self.position() - self.segment).max(0.0);
        // Pull just far enough: the newest picture the play head has passed
        // is the one that belongs on the screen.
        while self.frames.len() < 4 {
            if self.frames.back().is_some_and(|frame| frame.time >= target) {
                break;
            }
            let Some(decoder) = self.decoder.as_mut() else {
                break;
            };
            match decoder.try_next() {
                Some(frame) => self.frames.push_back(frame),
                None => break,
            }
        }
        // All but the last picture behind the play head are dropped unshown.
        while self.frames.len() >= 2 && self.frames[1].time <= target {
            self.frames.pop_front();
        }
        let frame = self.frames.front()?;
        if frame.time > target {
            return None;
        }
        let frame = self.frames.pop_front()?;
        self.shown = true;
        Some(frame)
    }

    /// Says that the picture cannot be shown, and stops.
    pub fn fail(&mut self, error: String) {
        self.error = Some(error);
        self.playing = false;
        self.audio = None;
    }
}

/// Turns seconds into `m:ss`, the way a player shows the play head.
pub fn timestamp(seconds: f64) -> String {
    let seconds = if seconds.is_finite() && seconds > 0.0 {
        seconds.floor() as u64
    } else {
        0
    };
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Where a point on the track of the player names, in seconds.
pub fn time_at(fraction: f32, duration: f64) -> f64 {
    f64::from(fraction.clamp(0.0, 1.0)) * duration.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_files_are_known_by_their_extension() {
        for path in ["a.mp4", "B.MKV", "clip.webm", "movie.MOV"] {
            assert!(supports(Path::new(path)), "{path} is a video");
        }
        for path in ["a.rs", "b.png", "c.txt", "d", "e.mp4.txt", "main.ts"] {
            assert!(!supports(Path::new(path)), "{path} is not a video");
        }
    }

    #[test]
    fn a_time_in_seconds_maps_to_the_time_base_of_a_stream() {
        // A stream whose clock ticks a thousand times a second.
        let time_base = ffmpeg::Rational::new(1, 1000);
        assert_eq!(pts_of(0.0, time_base), 0);
        assert_eq!(pts_of(1.5, time_base), 1500);
        assert_eq!(pts_of(-1.0, time_base), -1000);
        // A broken time base does not panic.
        assert_eq!(pts_of(1.0, ffmpeg::Rational::new(1, 0)), 0);
    }

    #[test]
    fn the_play_head_is_shown_as_minutes_and_seconds() {
        assert_eq!(timestamp(0.0), "0:00");
        assert_eq!(timestamp(61.9), "1:01");
        assert_eq!(timestamp(-1.0), "0:00");
        assert_eq!(timestamp(f64::NAN), "0:00");
        assert_eq!(timestamp(3600.0), "60:00");
    }

    #[test]
    fn the_track_names_a_place_in_the_video() {
        assert_eq!(time_at(0.5, 10.0), 5.0);
        assert_eq!(time_at(2.0, 10.0), 10.0);
        assert_eq!(time_at(-1.0, 10.0), 0.0);
        assert_eq!(time_at(0.5, 0.0), 0.0);
    }

    /// The whole player against a real file. It is ignored because it needs
    /// `ffmpeg` to make the sample, opens the sound device of the machine and
    /// takes a few seconds: run it by hand with
    /// `cargo test -p mobius-platform a_generated_video -- --ignored`.
    #[test]
    #[ignore = "needs ffmpeg, an audio device and a few seconds"]
    fn a_generated_video_plays_seeks_and_reaches_its_end() {
        let folder = crate::testing::scratch_dir("video-player");
        let path = folder.join("sample.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=10",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-t",
                "2",
                "-c:v",
                "mpeg4",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&path)
            .status()
            .expect("ffmpeg runs");
        assert!(made.success(), "ffmpeg wrote a sample video");

        let mut player = Player::open(&path).expect("the video opens");
        assert_eq!(player.info().width, 160);
        assert_eq!(player.info().height, 120);
        assert!(player.info().duration > 1.5, "about two seconds long");
        assert!(player.info().has_audio, "the sample has a sound track");

        // The first picture is decoded while the player is still paused.
        let mut first = false;
        for _ in 0..200 {
            if player.next_frame().is_some() {
                first = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(first, "a paused video shows its first picture");

        player.play();
        let started = Instant::now();
        let mut frames = 0;
        while started.elapsed() < Duration::from_secs(10) {
            if player.next_frame().is_some() {
                frames += 1;
            }
            if player.tick() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            frames > 5,
            "the video played more than a handful of pictures"
        );
        assert!(!player.playing(), "the player stops at the end");

        // Playing again starts from the beginning.
        player.play();
        assert!(player.position() < 0.5, "it started again from the front");
        player.seek(1.0);
        assert!((player.position() - 1.0).abs() < 0.2);
        player.pause();

        let _ = std::fs::remove_dir_all(&folder);
    }
}
