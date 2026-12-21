use std::time::Instant;

#[derive(Clone, Copy)]
struct Position {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Clone, Copy)]
struct Velocity {
    x: f32,
    y: f32,
    z: f32,
}

fn main() {
    let entity_count: usize = 100_000;
    let ticks: usize = 200;
    let mut positions: Vec<Position> = Vec::with_capacity(entity_count);
    let mut velocities: Vec<Velocity> = Vec::with_capacity(entity_count);
    for i in 0..entity_count {
        positions.push(Position {
            x: i as f32 * 0.001,
            y: 0.0,
            z: 0.0,
        });
        velocities.push(Velocity {
            x: 0.1,
            y: 0.2,
            z: 0.0,
        });
    }
    let mut acc: f32 = 0.0;
    let start = Instant::now();
    for _ in 0..ticks {
        for i in 0..entity_count {
            let p = &mut positions[i];
            let v = velocities[i];
            p.x += v.x;
            p.y += v.y;
            p.z += v.z;
            acc += p.x * 0.000001;
        }
    }
    let dur = start.elapsed();
    let ms = dur.as_secs_f64() * 1000.0;
    let updates = (entity_count * ticks) as f64;
    let ups = updates / (dur.as_secs_f64());
    println!(
        "entities={} ticks={} time_ms={:.2} updates={} UPS={:.0} check={:.6}",
        entity_count, ticks, ms, updates as u64, ups, acc
    );
}
