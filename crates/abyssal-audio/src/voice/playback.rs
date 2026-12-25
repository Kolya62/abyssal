// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The thread that decodes the voices of other players and feeds them to the mixer.
//! Rules: `docs/specs/net-voice.md` §6.1, §6.2 (volume above 1, filters), §7.1 (amplitude).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TrySendError};

use super::filter::VoiceFilters;
use super::{RATE, VoiceDecoder};
use crate::engine::AudioError;
use crate::mixer::StreamSource;

/// Frames that wait for the mixer behind the one it plays.
const AHEAD: usize = 3;
/// How often the streams are looked after.
const PASS: Duration = Duration::from_millis(10);
/// Seconds without a packet after which a stream ends.
const PATIENCE: f64 = 1.2;

/// The packets of one speaker, in the order they are to be played.
pub trait Packets: Send + 'static {
    /// What comes over the network.
    type News: Send + 'static;

    /// Begins with the first news of a speaker.
    fn begin(news: Self::News) -> Self;

    /// Takes more.
    fn take(&mut self, news: Self::News);

    /// The packet to play next; `None` if there is none yet.
    fn next(&mut self) -> Option<&[u8]>;
}

/// How a voice is changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Treatment {
    /// Volume; only the part above 1 is applied here, the rest is the mixer's.
    pub gain: f32,
    /// Through a wall.
    pub muffled: bool,
    /// Over the radio.
    pub radio: bool,
}

impl Default for Treatment {
    fn default() -> Self {
        Self {
            gain: 1.0,
            muffled: false,
            radio: false,
        }
    }
}

#[derive(Debug, Default)]
struct Shared {
    amplitude: AtomicU32,
    ended: AtomicBool,
}

/// What can be seen of a voice from outside.
#[derive(Debug, Clone)]
pub struct VoiceStream(Arc<Shared>);

impl VoiceStream {
    /// How loud it is right now, 0–1, before volume and filters.
    #[must_use]
    pub fn amplitude(&self) -> f32 {
        f32::from_bits(self.0.amplitude.load(Ordering::Relaxed))
    }

    /// It has fallen silent and is over.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.0.ended.load(Ordering::Acquire)
    }
}

enum Message<P: Packets> {
    Begin(u8, Box<Stream<P>>),
    News(u8, P::News),
    Treat(u8, Treatment),
    End(u8),
}

/// A voice being played.
struct Stream<P> {
    packets: P,
    decoder: VoiceDecoder,
    filters: VoiceFilters,
    treatment: Treatment,
    blocks: Sender<Vec<f32>>,
    shared: Arc<Shared>,
    /// The peaks of the last frames, and the place of the oldest one.
    peaks: [f32; AHEAD + 1],
    oldest: usize,
    /// When there last was something to play.
    fed: f64,
}

impl<P: Packets> Stream<P> {
    /// Decodes what is due. False when the voice is over.
    fn feed(&mut self, now: f64) -> bool {
        while !self.blocks.is_full() {
            let Some(packet) = self.packets.next() else {
                break;
            };
            self.fed = now;
            let Some(mut samples) = self.decoder.decode(packet) else {
                continue;
            };
            self.peaks[self.oldest] = samples.iter().fold(0.0, |m, s| m.max(s.abs()));
            self.oldest = (self.oldest + 1) % self.peaks.len();
            self.filters.apply(&mut samples, self.treatment);
            if let Err(TrySendError::Disconnected(_)) = self.blocks.try_send(samples) {
                // The mixer has no room for it, or it is gone.
                return false;
            }
        }
        // Matches original behaviour: what is heard now is the oldest of the frames given away.
        let now_heard = self.peaks[self.oldest].to_bits();
        self.shared.amplitude.store(now_heard, Ordering::Relaxed);
        now - self.fed <= PATIENCE
    }
}

impl<P> Drop for Stream<P> {
    fn drop(&mut self) {
        self.shared.amplitude.store(0, Ordering::Relaxed);
        self.shared.ended.store(true, Ordering::Release);
    }
}

/// Plays voices, on a thread of its own that ends with it.
#[derive(Debug)]
pub struct VoicePlayer<P: Packets> {
    messages: Sender<Message<P>>,
    clock: Instant,
}

impl<P: Packets> VoicePlayer<P> {
    /// Starts the thread.
    pub fn start() -> Result<Self, AudioError> {
        let (messages, inbox) = crossbeam_channel::unbounded();
        let clock = Instant::now();
        std::thread::Builder::new()
            .name("voice-out".to_owned())
            .spawn(move || play(&inbox, clock))
            .map_err(|e| AudioError::Stream(e.to_string()))?;
        Ok(Self { messages, clock })
    }

    fn tell(&self, message: Message<P>) {
        // The thread lives as long as this sender.
        let _ = self.messages.send(message);
    }

    /// Begins the voice of a speaker. The source goes to the mixer.
    pub fn begin(
        &self,
        speaker: u8,
        news: P::News,
        treatment: Treatment,
    ) -> Result<(StreamSource, VoiceStream), AudioError> {
        let (blocks, source) = crossbeam_channel::bounded(AHEAD);
        let shared = Arc::new(Shared::default());
        let now = self.clock.elapsed().as_secs_f64();
        self.tell(Message::Begin(
            speaker,
            Box::new(Stream {
                packets: P::begin(news),
                decoder: VoiceDecoder::new()?,
                filters: VoiceFilters::new(),
                treatment,
                blocks,
                shared: Arc::clone(&shared),
                peaks: [0.0; AHEAD + 1],
                oldest: 0,
                fed: now,
            }),
        ));
        let source = StreamSource {
            channels: 1,
            rate: RATE,
            blocks: source,
            played: None,
        };
        Ok((source, VoiceStream(shared)))
    }

    /// More of a voice.
    pub fn take(&self, speaker: u8, news: P::News) {
        self.tell(Message::News(speaker, news));
    }

    /// Changes how a voice sounds.
    pub fn treat(&self, speaker: u8, treatment: Treatment) {
        self.tell(Message::Treat(speaker, treatment));
    }

    /// Ends a voice at once.
    pub fn end(&self, speaker: u8) {
        self.tell(Message::End(speaker));
    }
}

fn play<P: Packets>(inbox: &Receiver<Message<P>>, clock: Instant) {
    let mut streams: BTreeMap<u8, Box<Stream<P>>> = BTreeMap::new();
    loop {
        // Nobody speaks most of the time.
        let first = if streams.is_empty() {
            inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            inbox.recv_timeout(PASS)
        };
        if matches!(first, Err(RecvTimeoutError::Disconnected)) {
            return;
        }
        for message in first.into_iter().chain(inbox.try_iter()) {
            match message {
                Message::Begin(id, stream) => {
                    streams.insert(id, stream);
                }
                Message::News(id, news) => {
                    if let Some(s) = streams.get_mut(&id) {
                        s.packets.take(news);
                    }
                }
                Message::Treat(id, treatment) => {
                    if let Some(s) = streams.get_mut(&id) {
                        s.treatment = treatment;
                    }
                }
                Message::End(id) => {
                    streams.remove(&id);
                }
            }
        }
        let now = clock.elapsed().as_secs_f64();
        streams.retain(|_, s| s.feed(now));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::mixer::{Category, Mixer, PlayRequest, Source, VoiceId};
    use crate::voice::{FRAME, VoiceEncoder};

    /// Plays everything in the order it comes.
    struct Queue(VecDeque<Vec<u8>>, Vec<u8>);

    impl Packets for Queue {
        type News = Vec<Vec<u8>>;

        fn begin(news: Self::News) -> Self {
            Self(news.into(), Vec::new())
        }

        fn take(&mut self, news: Self::News) {
            self.0.extend(news);
        }

        fn next(&mut self) -> Option<&[u8]> {
            self.1 = self.0.pop_front()?;
            Some(&self.1)
        }
    }

    fn tone(level: f32, frames: usize) -> Vec<Vec<u8>> {
        let mut encoder = VoiceEncoder::new().unwrap();
        (0..frames)
            .map(|n| {
                let frame: Vec<i16> = (n * FRAME..(n + 1) * FRAME)
                    .map(|i| {
                        let t = i as f32 / RATE as f32;
                        ((std::f32::consts::TAU * 300.0 * t).sin() * level * 32_767.0) as i16
                    })
                    .collect();
                encoder.encode(&frame).to_vec()
            })
            .collect()
    }

    fn stream(packets: Vec<Vec<u8>>) -> (Stream<Queue>, Receiver<Vec<f32>>) {
        let (blocks, out) = crossbeam_channel::bounded(AHEAD);
        let stream = Stream {
            packets: Queue::begin(packets),
            decoder: VoiceDecoder::new().unwrap(),
            filters: VoiceFilters::new(),
            treatment: Treatment::default(),
            blocks,
            shared: Arc::default(),
            peaks: [0.0; AHEAD + 1],
            oldest: 0,
            fed: 0.0,
        };
        (stream, out)
    }

    #[test]
    fn a_stream_keeps_a_few_frames_ahead_and_ends_in_silence() {
        let (mut s, out) = stream(tone(0.5, 5));
        let seen = VoiceStream(Arc::clone(&s.shared));
        assert!(s.feed(0.0));
        assert_eq!(out.len(), 3);
        assert_eq!(seen.amplitude(), 0.0, "fewer than four frames yet");
        assert!(out.try_iter().all(|b| b.len() == FRAME));
        assert!(s.feed(0.02));
        assert_eq!(out.try_iter().count(), 2);
        let loud = seen.amplitude();
        assert!((0.4..0.6).contains(&loud), "{loud}");
        assert!(s.feed(0.5));
        assert_eq!(seen.amplitude(), loud, "it stays while the stream lives");
        assert!(s.feed(1.2));
        assert!(!s.feed(1.23));
        assert!(!seen.ended());
        drop(s);
        assert!(seen.ended());
        assert_eq!(seen.amplitude(), 0.0);
    }

    #[test]
    fn broken_packets_are_skipped() {
        let mut packets = tone(0.5, 2);
        // A packet that claims several frames and has none.
        packets.insert(1, vec![0xFF; 3]);
        let (mut s, out) = stream(packets);
        assert!(s.feed(0.0));
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn a_stream_nobody_plays_is_over() {
        let (mut s, out) = stream(tone(0.5, 2));
        drop(out);
        assert!(!s.feed(0.0));
    }

    /// Through the thread and the mixer, at a different output rate.
    #[test]
    fn a_voice_is_heard_through_the_mixer() {
        let player = VoicePlayer::<Queue>::start().unwrap();
        let (source, voice) = player.begin(7, tone(0.5, 3), Treatment::default()).unwrap();
        let mut mixer = Mixer::new(RATE, 2, 32);
        mixer.set_gain(Category::Voip, 0.5);
        mixer.play(PlayRequest::plain(
            VoiceId(1),
            Source::Stream(source),
            Category::Voip,
            1.0,
            false,
        ));
        player.take(7, tone(0.5, 3));
        let (mut heard, mut peak) = (0, 0.0_f32);
        let begun = Instant::now();
        while heard < 6 * FRAME / 2 && begun.elapsed() < Duration::from_secs(5) {
            let mut out = vec![0.0; 2 * 480];
            mixer.mix(&mut out);
            heard += out.chunks(2).filter(|f| f[0].abs() > 0.01).count();
            peak = out.iter().fold(peak, |m, s| m.max(s.abs()));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(heard >= 6 * FRAME / 2, "{heard}");
        assert!((0.15..0.4).contains(&peak), "{peak}");
        player.end(7);
        while !voice.ended() {
            assert!(begun.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        mixer.mix(&mut vec![0.0; 2 * 9600]);
        assert!(!mixer.is_playing(VoiceId(1)));
    }
}
