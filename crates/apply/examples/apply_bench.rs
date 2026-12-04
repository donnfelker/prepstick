//! Apply one update file to a stick folder with the TEST ONLY keys (`test-sign-1` and
//! `test-launcher-1` from `prepstick_update::test_keys`) and time each phase, to measure
//! a real add-on end to end (the North America map holds a file over 8 GiB). Build the
//! file with `make-update addon ... --allow-test-keys`, with key files holding those two
//! test keys (`id:hex` lines, outside the repo). Such a file opens only here and in
//! tests: launchers refuse `test-` keys.
//!
//! ```text
//! cargo run --release -p prepstick-apply --example apply_bench -- \
//!     <update file> <stick folder> [<simulated stick bytes> <simulated free bytes>]
//! ```
//!
//! Prints the plan on this volume (and, with the two numbers, on a simulated exFAT and a
//! simulated FAT32 stick of that size), then applies the file on this volume and prints
//! the time of each phase and the peak RSS.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use prepstick_apply::volume::DEFAULT_CLUSTER;
use prepstick_apply::{
    Choices, FsKind, Hooks, OsVolume, Phase, Plan, Progress, VolumeInfo, prepare,
};
use prepstick_common::release::FAT32_MAX_FILE_BYTES;
use prepstick_update::test_keys;

type Error = Box<dyn std::error::Error>;

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 && args.len() != 4 {
        eprintln!(
            "usage: apply_bench <update file> <stick folder> \
             [<simulated stick bytes> <simulated free bytes>]"
        );
        std::process::exit(2);
    }
    let file = PathBuf::from(&args[0]);
    let stick = PathBuf::from(&args[1]);
    let simulated: Option<(u64, u64)> = match &args[2..] {
        [total, free] => Some((total.parse()?, free.parse()?)),
        _ => None,
    };
    let keys = test_keys::keys(&[1], &[1]);

    // Each phase's start, printed with the previous phase's time when the next begins.
    let clock: Arc<Mutex<(Option<Phase>, Instant)>> = Arc::new(Mutex::new((None, Instant::now())));
    let c = Arc::clone(&clock);
    let progress = move |p: Progress| {
        let mut g = c.lock().expect("clock");
        if g.0 != Some(p.phase) {
            if let Some(prev) = g.0 {
                println!("phase {prev:?}: {:.1} s", g.1.elapsed().as_secs_f64());
            }
            *g = (Some(p.phase), Instant::now());
        }
    };

    let t = Instant::now();
    let p = prepare(&file, &stick, &keys, &progress)?;
    println!(
        "prepare: {:.1} s (kind {}, components {:?}, body {} bytes, plain {} bytes, \
         file {} bytes, mode {:?})",
        t.elapsed().as_secs_f64(),
        p.header.kind.as_str(),
        p.header.components,
        p.header.body_bytes,
        p.header.plain_bytes,
        p.file_bytes,
        p.mode
    );
    println!(
        "release.json: kind {}, filesystem_features {:?}",
        p.release.kind, p.release.filesystem_features
    );
    for (_, f) in p.release.files() {
        println!("  {} {} bytes", f.path, f.bytes);
    }

    let choices = Choices::default();
    let here = p.plan(&choices, &OsVolume)?;
    show("this volume", &here);
    if let Some((total, free)) = simulated {
        for (name, fs) in [("exFAT", FsKind::ExFat), ("FAT32", FsKind::Fat32)] {
            let max_file = (fs == FsKind::Fat32).then_some(FAT32_MAX_FILE_BYTES);
            let info = VolumeInfo {
                total,
                free,
                cluster: DEFAULT_CLUSTER,
                fs,
                max_file,
            };
            show(
                &format!("simulated {name} stick, {total} bytes, {free} free"),
                &p.plan_with(&choices, &info),
            );
        }
    }

    let t = Instant::now();
    let outcome = p.run(&here, &choices, &OsVolume, &Hooks::default(), &progress)?;
    {
        let g = clock.lock().expect("clock");
        if let Some(prev) = g.0 {
            println!("phase {prev:?}: {:.1} s", g.1.elapsed().as_secs_f64());
        }
    }
    println!("run: {:.1} s", t.elapsed().as_secs_f64());
    println!("outcome: {}", serde_json::to_string(&outcome)?);
    println!("peak RSS: {}", peak_rss());
    Ok(())
}

fn show(what: &str, plan: &Plan) {
    let optional: Vec<_> = plan
        .optional
        .iter()
        .map(|o| (o.id.as_str(), o.write_bytes, o.fs_blocked, o.left_out))
        .collect();
    println!(
        "plan on {what}: case {:?}, need {}, available {}, write {} bytes in {} files, \
         fs {}, required blocked by fs {:?}, optional (id, write, fs_blocked, left_out) {:?}",
        plan.case,
        plan.need,
        plan.available,
        plan.write_bytes,
        plan.write_files,
        plan.fs,
        plan.fs_blocked_required,
        optional
    );
}

/// `VmHWM` from `/proc/self/status` (Linux).
fn peak_rss() -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .map(|l| l["VmHWM:".len()..].trim().to_string())
        })
        .unwrap_or_else(|| "not available on this OS".into())
}
