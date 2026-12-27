//! A deterministic, fixed-timestep game workload. No host-dependent math,
//! clock, CPU dispatch, engine checks or random input. Workers own disjoint
//! groups of actors. The Windows harness runs the same PE on every engine.
#![no_std]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
#[repr(C)]
struct Actor {
    x: i32,
    y: i32,
    vx: i32,
    vy: i32,
    phase: u32,
    tint: u32,
    projected: u32,
    gain: u32,
}

const EDGE: i32 = 0x7ffff;
fn mix(mut n: u32) -> u32 {
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb_352d);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846c_a68b);
    n ^ (n >> 16)
}
fn bounce(value: &mut i32, velocity: &mut i32) {
    if value.unsigned_abs() > EDGE as u32 {
        *velocity = -*velocity * 7 / 8;
        *value = (*value).clamp(-EDGE, EDGE);
    }
}
fn stage(actors: &mut [Actor], base: u32, frame: u32, pass: u32, terrain: u32) -> u32 {
    let input_x = ((frame.wrapping_mul(731) & 0xfffff) as i32) - EDGE;
    let input_y = ((frame.wrapping_mul(319) & 0xfffff) as i32) - EDGE;
    let mut word = 0u32;
    for (i, a) in actors.iter_mut().enumerate() {
        let id = base.wrapping_add(i as u32);
        match pass {
            0 => {
                // Spawn and steer toward the recorded input.
                if frame == 0 {
                    let seed = mix(id ^ 0xb91d_136f);
                    a.x = ((seed & 0xfffff) as i32) - EDGE;
                    a.y = ((mix(seed) & 0xfffff) as i32) - EDGE;
                    a.phase = seed;
                }
                a.phase = a.phase.wrapping_add(337 + (id & 255));
                let noise = mix(a.phase ^ terrain);
                a.vx += ((input_x - a.x) >> 13) + (noise & 127) as i32 - 63;
                a.vy += ((input_y - a.y) >> 13) + ((noise >> 9) & 127) as i32 - 63;
                a.vx = a.vx.clamp(-4500, 4500);
                a.vy = a.vy.clamp(-4500, 4500);
            }
            1 => {
                a.x += a.vx;
                a.y += a.vy;
                bounce(&mut a.x, &mut a.vx);
                bounce(&mut a.y, &mut a.vy);
                let floor = (terrain & 0x3ffff) as i32 + 196608;
                if a.y > floor && a.vy > 0 {
                    a.vy = -a.vy;
                }
            }
            2 => {
                // Visibility and a short range attenuation model.
                let dx = (a.x - input_x) >> 6;
                let dy = (a.y - input_y) >> 6;
                let d2 = (dx * dx + dy * dy) as u32;
                a.gain = 65535u32.saturating_sub(d2 >> 10);
                let intensity = ((a.phase >> 12) & 63) + (a.gain >> 11);
                a.tint = 0x417697 + intensity * 0x010101;
            }
            _ => {
                let x = (((a.x + EDGE) * 1600) >> 20) as u32;
                let y = (((a.y + EDGE) * 900) >> 20) as u32;
                a.projected = x | (y << 16);
                // Reduction of the command stream for all actors, including
                // the actors outside the sample submitted to D3D11.
                word = word.wrapping_add(mix(a.projected ^ a.tint ^ a.gain ^ id));
            }
        }
    }
    word
}

#[unsafe(no_mangle)]
unsafe extern "C" fn arc_simulate(
    data: *mut Actor,
    count: u32,
    base: u32,
    frame: u32,
    pass: u32,
    terrain: u32,
) -> u32 {
    // SAFETY: each Windows worker owns exactly count initialized Actor
    // elements for this dispatch and the harness joins before reuse.
    stage(
        unsafe { core::slice::from_raw_parts_mut(data, count as usize) },
        base,
        frame,
        pass,
        terrain,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partition_and_serial_replays_are_equivalent() {
        let mut all = [Actor::default(); 128];
        let mut groups = all;
        let mut checksum = 0;
        for frame in 0..800 {
            for pass in 0..4 {
                let seed = mix(frame / 8);
                let serial = stage(&mut all, 0, frame, pass, seed);
                let mut parallel = 0u32;
                for (i, part) in groups.chunks_mut(32).enumerate() {
                    parallel =
                        parallel.wrapping_add(stage(part, (i * 32) as u32, frame, pass, seed));
                }
                assert_eq!(serial, parallel);
                checksum ^= serial;
            }
        }
        assert_eq!(all, groups);
        assert_ne!(checksum, 0);
        assert!(all.iter().all(|p| p.x.abs() <= EDGE && p.y.abs() <= EDGE));
    }
}
