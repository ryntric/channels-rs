use channels_rs::prelude::*;
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Default, Debug)]
struct Event {
    #[allow(dead_code)]
    number: i32,
}

impl Event {
    #[inline(always)]
    pub fn new(value: i32) -> Self {
        Self { number: value }
    }
}

fn bench_ring_buffer_offer_poll(c: &mut Criterion) {
    let (tx, rx) = spmc::<Event>(8192);
    let is_running = Arc::new(AtomicBool::new(true));

    let mut handles = Vec::new();

    for _ in 0..4 {
        let rx = rx.clone();
        let running = is_running.clone();

        handles.push(std::thread::spawn(move || {
            while running.load(Ordering::Relaxed) {
                rx.try_with_lease(512, |handle| {
                    for slot in handle {
                        std::hint::black_box(slot.into_inner());
                    }
                });
            }
        }));
    }

    let mut group = c.benchmark_group("spmc/batch");
    group.throughput(Throughput::Elements(512));

    let mut sequence = 0i32;
    group.bench_function("push_512", |b| {
        b.iter(|| {
            tx.with_lease(512, |mut handle| {
                for i in 0..512i32 {
                    handle.write(Event::new(sequence.wrapping_add(i))).unwrap();
                }
            });
            sequence = sequence.wrapping_add(512);
        });
    });

    group.finish();

    is_running.store(false, Ordering::Relaxed);

    for handle in handles {
        handle.join().expect("Consumer thread panicked");
    }
}

criterion_group!(benches, bench_ring_buffer_offer_poll);
criterion_main!(benches);
