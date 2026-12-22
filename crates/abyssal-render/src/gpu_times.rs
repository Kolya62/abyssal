// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! How long the graphics card works on each pass, for measurements:
//! `RUST_LOG=abyssal::gpu_times=debug` logs the averages every 5 s. Without
//! it nothing is measured.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use crate::GpuContext;

/// Passes measured in one frame at most.
const PASSES: u32 = 48;
const BYTES: u64 = PASSES as u64 * 2 * 8;
/// Time between two reports.
const REPORT: Duration = Duration::from_secs(5);

/// Where the numbers of the last measured frame are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// This frame is measured.
    Measuring,
    /// Its times were copied for reading.
    Copied,
    /// Waiting for the copy.
    Mapping,
}

/// The device features the measurement needs.
pub const FEATURES: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY;

#[derive(Debug)]
struct Meter {
    set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    copy: wgpu::Buffer,
    stage: Stage,
    mapped: Arc<AtomicU8>,
    labels: RefCell<Vec<String>>,
    /// Sum of ms per pass, in the order they were first seen.
    sums: Vec<(String, f64)>,
    frames: u32,
    since: Instant,
    /// Nanoseconds per count.
    period: f32,
}

/// The times of the passes; does nothing unless asked for.
#[derive(Debug, Default)]
pub struct GpuTimes(Option<Meter>);

impl GpuTimes {
    /// Measures when the log asks for it and the card can.
    pub fn new(gpu: &GpuContext) -> Self {
        let wanted = tracing::enabled!(target: "abyssal::gpu_times", tracing::Level::DEBUG);
        if !wanted || !gpu.device.features().contains(FEATURES) {
            return Self(None);
        }
        let buffer = |usage| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pass times"),
                size: BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        Self(Some(Meter {
            set: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass times"),
                ty: wgpu::QueryType::Timestamp,
                count: PASSES * 2,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            copy: buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
            stage: Stage::Measuring,
            mapped: Arc::default(),
            labels: RefCell::default(),
            sums: Vec::new(),
            frames: 0,
            since: Instant::now(),
            period: gpu.queue.get_timestamp_period(),
        }))
    }

    /// A new frame begins: takes in the numbers of the last measured one.
    pub fn begin_frame(&mut self) {
        let Some(m) = &mut self.0 else { return };
        match m.stage {
            Stage::Measuring => m.labels.borrow_mut().clear(),
            Stage::Copied => {
                m.mapped.store(0, Ordering::Release);
                let done = Arc::clone(&m.mapped);
                m.copy.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                    done.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
                });
                m.stage = Stage::Mapping;
            }
            Stage::Mapping => match m.mapped.load(Ordering::Acquire) {
                0 => {}
                1 => {
                    m.read();
                    m.stage = Stage::Measuring;
                }
                _ => m.stage = Stage::Measuring,
            },
        }
    }

    /// The time marks of a pass that begins now.
    pub fn pass(&self, label: &str) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let m = self.0.as_ref()?;
        let mut labels = m.labels.borrow_mut();
        let i = labels.len() as u32;
        if m.stage != Stage::Measuring || i >= PASSES {
            return None;
        }
        labels.push(label.to_owned());
        Some(wgpu::RenderPassTimestampWrites {
            query_set: &m.set,
            beginning_of_pass_write_index: Some(2 * i),
            end_of_pass_write_index: Some(2 * i + 1),
        })
    }

    /// All passes are recorded.
    pub fn end_frame(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(m) = &mut self.0 else { return };
        let n = m.labels.borrow().len() as u32;
        if m.stage != Stage::Measuring || n == 0 {
            return;
        }
        encoder.resolve_query_set(&m.set, 0..2 * n, &m.resolved, 0);
        encoder.copy_buffer_to_buffer(&m.resolved, 0, &m.copy, 0, BYTES);
        m.stage = Stage::Copied;
    }
}

impl Meter {
    fn read(&mut self) {
        let labels = std::mem::take(&mut *self.labels.borrow_mut());
        if let Ok(data) = self.copy.slice(..).get_mapped_range() {
            let marks: &[u64] = bytemuck::cast_slice(&data);
            for (label, t) in labels.iter().zip(marks.as_chunks::<2>().0) {
                let ms = t[1].saturating_sub(t[0]) as f64 * f64::from(self.period) / 1e6;
                match self.sums.iter_mut().find(|(l, _)| l == label) {
                    Some((_, sum)) => *sum += ms,
                    None => self.sums.push((label.clone(), ms)),
                }
            }
            self.frames += 1;
        }
        self.copy.unmap();
        if self.since.elapsed() >= REPORT {
            let n = f64::from(self.frames.max(1));
            let all: f64 = self.sums.iter().map(|(_, s)| s / n).sum();
            let list: Vec<String> = self
                .sums
                .iter()
                .map(|(l, s)| format!("{l} {:.3}", s / n))
                .collect();
            tracing::debug!(
                target: "abyssal::gpu_times",
                "graphics card: {all:.2} ms a frame ({})",
                list.join(", ")
            );
            self.sums.clear();
            self.frames = 0;
            self.since = Instant::now();
        }
    }
}
