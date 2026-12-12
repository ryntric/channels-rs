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
        let rx_clone = rx.clone();
        let is_running_clone = is_running.clone();

        let handle = std::thread::spawn(move || {
            while is_running_clone.load(Ordering::Relaxed) {
                if let Some(slot) = rx_clone.try_take() {
                    std::hint::black_box(slot.into_inner());
                } else {
                    std::hint::spin_loop();
                }
            }
        });
        handles.push(handle);
    }

    let mut group = c.benchmark_group("spmc/single");
    group.throughput(Throughput::Elements(1));
    group.bench_function("push", |b| {
        let mut sequence = 0i32;
        b.iter(|| {
            tx.push(Event::new(sequence));
            sequence = sequence.wrapping_add(1);
        });
    });

    group.finish();
    is_running.store(false, Ordering::Relaxed);

    for handle in handles {
        handle.join().expect("consumer thread panicked");
    }
}

criterion_group!(benches, bench_ring_buffer_offer_poll);
criterion_main!(benches);
