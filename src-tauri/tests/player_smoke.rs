//! Plays real files through the real output device, so it only runs when asked:
//!
//!   NWAVE_TEST_FILES="/path/a.flac:/path/b.mp3" cargo test --test player_smoke -- --nocapture
//!
//! It cannot hear anything. It checks what can be measured: the file decodes,
//! the position advances at the right rate, a loop keeps the position inside
//! its bounds, and an A/B switch lands at the same point in time.

use nwave_lib::player::{decode, Player};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[test]
fn plays_loops_and_switches() {
    let Ok(list) = std::env::var("NWAVE_TEST_FILES") else {
        eprintln!("NWAVE_TEST_FILES not set; skipping");
        return;
    };
    let player = Player::new();
    // Quiet: this runs on whatever the machine is plugged into.
    player.set_volume(0.03);
    for path in list.split(':').filter(|p| !p.is_empty()) {
        let t = Instant::now();
        let buf = decode(Path::new(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        let dur = buf.duration();
        println!(
            "{path}\n  decoded {:.2}s, {} Hz, {} ch in {:?}",
            dur,
            buf.rate(),
            buf.channels(),
            t.elapsed()
        );
        assert!(dur > 0.5, "too short to test");
        let b = buf.clone();
        // Loading one slot leaves the other alone: empty both for a fresh start.
        player.unload(0).unwrap();
        player.unload(1).unwrap();
        player.load(0, buf).unwrap();
        player.load(1, b).unwrap();

        // Position advances in real time.
        player.play().unwrap();
        sleep(Duration::from_millis(300));
        let p0 = player.status().unwrap().position;
        sleep(Duration::from_millis(1000));
        let p1 = player.status().unwrap().position;
        let rate = p1 - p0;
        println!("  advanced {rate:.3}s in 1.000s");
        assert!((0.9..1.1).contains(&rate), "position rate off: {rate}");

        // A loop holds the position inside its bounds across many wraps.
        let (a, z) = (0.10, 0.35f64.min(dur * 0.8));
        player.set_loop(Some((a, z))).unwrap();
        player.seek(a).unwrap();
        let end = Instant::now() + Duration::from_millis(1500);
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        while Instant::now() < end {
            let p = player.status().unwrap().position;
            lo = lo.min(p);
            hi = hi.max(p);
            sleep(Duration::from_millis(2));
        }
        println!("  loop {a:.2}-{z:.2}: seen {lo:.4}-{hi:.4}");
        assert!(lo >= a - 0.001 && hi <= z + 0.001, "left the loop");
        assert!(hi - lo > (z - a) * 0.8, "did not sweep the loop");

        // A/B switch keeps the point in time and keeps playing.
        player.set_loop(None).unwrap();
        player.seek(0.2).unwrap();
        sleep(Duration::from_millis(100));
        let before = player.status().unwrap().position;
        let t = Instant::now();
        player.select(1).unwrap();
        let took = t.elapsed();
        let after = player.status().unwrap();
        println!("  A->B in {took:?}: {before:.4} -> {:.4}", after.position);
        assert_eq!(after.slot, 1);
        assert!(after.playing);
        assert!((after.position - before).abs() < 0.05);

        // Cue, while playing, goes on with both, held in the same loop.
        player.set_loop(Some((0.0, z))).unwrap();
        player.cue().unwrap();
        let end = Instant::now() + Duration::from_millis(800);
        while Instant::now() < end {
            let s = player.status().unwrap();
            assert!(s.playing && s.slot == 0 && s.mix == 0.5);
            assert!(s.position <= z + 0.001, "left the loop");
            sleep(Duration::from_millis(2));
        }
        println!("  both together: in the loop");
        player.set_loop(None).unwrap();

        // Playing off the end stops by itself.
        player.seek(dur - 0.1).unwrap();
        sleep(Duration::from_millis(500));
        let s = player.status().unwrap();
        assert!(!s.playing, "did not stop at the end");
        player.pause();
    }
}
