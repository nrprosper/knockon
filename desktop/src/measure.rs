use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::App;
use gpui_kit::profiler::{FrameEvent, FrameTimingCollector, set_trace_enabled};

const EVERY: Duration = Duration::from_secs(2);

/// Repeats how long keys and drawing have taken so far.
pub fn init(cx: &mut App) {
    set_trace_enabled(true);
    let mut frames = FrameTimingCollector::new();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(EVERY).await;
            cx.update(print);
            print_phases(&frames.collect_unseen());
        }
    })
    .detach();
}

fn print(cx: &mut App) {
    for window in cx.windows() {
        let _ = window.update(cx, |_, window, _| {
            let delays = window.input_latency_snapshot().latency_histogram;
            let draws = window.frame_duration_snapshot().draw_duration_histogram;
            for (name, times) in [("delays", delays), ("draws", draws)] {
                let at = |part: f64| times.value_at_quantile(part) / 1000;
                let (half, most, worst) = (at(0.5), at(0.95), times.max() / 1000);
                println!("measure {name} {} {half} {most} {worst}", times.len());
            }
        });
    }
}

fn print_phases(events: &[FrameEvent]) {
    let mut parts = [const { Vec::new() }; 5];
    for event in events {
        match event {
            FrameEvent::Draw(frame) => {
                let phases = frame.phases;
                let waited = frame.dirty_to_draw_duration().unwrap_or_default();
                let waited = waited.saturating_sub(frame.draw_duration());
                let times = [waited, phases.request_layout, phases.prepaint, phases.paint];
                for (part, time) in parts.iter_mut().zip(times) {
                    part.push(time);
                }
            }
            FrameEvent::Present(frame) => parts[4].push(frame.present_duration()),
        }
    }
    let names = ["wait", "layout", "prepaint", "paint", "present"];
    for (name, mut times) in names.into_iter().zip(parts) {
        times.sort();
        if let Some(half) = times.get(times.len() / 2) {
            println!("measure phase {name} {} {}", times.len(), half.as_micros());
        }
    }
}

/// Says when something happened, on the clock that the measuring program reads too.
pub fn moment(name: &str) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    println!("measure at {} {name}", now.unwrap_or_default().as_micros());
}
