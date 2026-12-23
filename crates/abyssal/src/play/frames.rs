// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finished frames on their way from the client thread to the renderer: a
//! triple buffer, so neither waits for the other, and two signals for when
//! one of them wants to: "a new frame is there" and "it was taken".
//! Without a frame limit both do (`view/pacing.rs`); looking again and again
//! instead cost a fraction of a millisecond in every frame.

use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};

use super::render::Frame;

/// A buffer of frames: the client's end and the renderer's.
pub fn frames() -> (FrameIn, FrameOut) {
    let (input, output) = triple_buffer::triple_buffer(&Frame::default());
    let (made_tx, made_rx) = bounded(1);
    let (taken_tx, taken_rx) = bounded(1);
    (
        FrameIn {
            buffer: input,
            made: made_tx,
            taken: taken_rx,
        },
        FrameOut {
            buffer: output,
            made: made_rx,
            taken: taken_tx,
        },
    )
}

/// The client's end.
pub struct FrameIn {
    buffer: triple_buffer::Input<Frame>,
    made: Sender<()>,
    taken: Receiver<()>,
}

impl FrameIn {
    /// Hands over a finished frame; one that nobody took is lost.
    pub fn write(&mut self, frame: Frame) {
        // What was taken before says nothing about this one.
        let _ = self.taken.try_recv();
        self.buffer.write(frame);
        // A full channel already says it.
        let _ = self.made.try_send(());
    }

    /// Waits until the renderer has taken the last frame, but no longer
    /// than `longest`.
    pub fn wait_taken(&self, longest: Duration) {
        let until = std::time::Instant::now() + longest;
        // A signal may still be about the frame before.
        while !self.buffer.consumed() && self.taken.recv_deadline(until).is_ok() {}
    }
}

/// The renderer's end.
pub struct FrameOut {
    buffer: triple_buffer::Output<Frame>,
    made: Receiver<()>,
    taken: Sender<()>,
}

impl FrameOut {
    /// Takes the newest frame, if there is a new one.
    pub fn update(&mut self) -> bool {
        let fresh = self.buffer.update();
        if fresh {
            let _ = self.made.try_recv();
            let _ = self.taken.try_send(());
        }
        fresh
    }

    /// Waits for a new frame, but no longer than `longest`.
    pub fn wait_made(&self, longest: Duration) {
        if !self.buffer.updated() {
            let _ = self.made.recv_timeout(longest);
        }
    }

    /// The frame taken last.
    pub fn frame(&self) -> &Frame {
        self.buffer.output_buffer()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const LONG: Duration = Duration::from_secs(5);

    #[test]
    fn each_end_wakes_the_other() {
        let (mut client, mut renderer) = frames();
        let rounds = 200;
        let thread = std::thread::spawn(move || {
            let mut taken = 0;
            while taken < rounds {
                renderer.wait_made(LONG);
                taken += usize::from(renderer.update());
            }
        });
        let start = Instant::now();
        for _ in 0..rounds {
            client.write(Frame::default());
            client.wait_taken(LONG);
            assert!(client.buffer.consumed(), "every frame is taken");
        }
        assert!(thread.join().is_ok());
        assert!(start.elapsed() < LONG, "nobody waited in vain");
    }

    #[test]
    fn a_renderer_that_takes_nothing_does_not_stop_the_game() {
        let (mut client, renderer) = frames();
        client.write(Frame::default());
        let t = Instant::now();
        client.wait_taken(Duration::from_millis(20));
        assert!(t.elapsed() >= Duration::from_millis(20) && t.elapsed() < LONG);
        drop(renderer);
    }
}
