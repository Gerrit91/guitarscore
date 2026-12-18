#![allow(clippy::all, clippy::pedantic, clippy::restriction)]
use gscore_guitar::*;
use stats_alloc as _;
const RATE: f32 = 48_000.0;
const N: usize = 16384;

fn fft(a: &mut [(f64, f64)]) {
    let n = a.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (c, s) = ((ang * k as f64).cos(), (ang * k as f64).sin());
                let (ur, ui) = a[i + k];
                let (vr, vi) = a[i + k + len / 2];
                let (tr, ti) = (vr * c - vi * s, vr * s + vi * c);
                a[i + k] = (ur + tr, ui + ti);
                a[i + k + len / 2] = (ur - tr, ui - ti);
            }
        }
        len <<= 1;
    }
}

fn render(style: &str, open: f32, fret: u8) -> Vec<f32> {
    let mut model = GuitarModel::Steel.strings();
    let bank = match style {
        "finger" => PluckBank::shared(PluckSet::SteelFinger, 48_000),
        "pick" => PluckBank::shared(PluckSet::SteelPick, 48_000),
        _ => None,
    };
    if style == "computed" {
        model.pluck = PluckStyle::Computed;
    }
    let mut voice = StringVoice::new(RATE, 25.0, model);
    voice.set_open(open);
    let f = open * (f32::from(fret) / 12.0).exp2();
    let mut pre = 0;
    let v = 79.0 / 127.0;
    match bank.as_ref().and_then(|b| b.choose(open, fret, v)) {
        Some((p, amp, speed)) => {
            pre = (PRE_SECONDS * RATE) as usize;
            let b = bank.as_ref().unwrap();
            let tone = b.tone(b.fret_for(open, fret, v), v, p, speed);
            voice.pluck_recorded_onset(
                f,
                amp,
                speed,
                p,
                PluckColour {
                    lift: 6.0,
                    presence: -6.0,
                    tone,
                },
            );
        }
        None => voice.pluck(Pluck {
            frequency: f,
            velocity: 0.6,
            attack: Attack::Pick,
            palm_mute: false,
            dead: false,
            harmonic: false,
        }),
    }
    let total = pre + (1.2 * RATE) as usize;
    let mut out = vec![0.0f32; total];
    for b in out.chunks_mut(64) {
        voice.render(b);
    }
    out[pre..].to_vec()
}

/// (between-partials share above 1 kHz in dB, envelope wobble in dB)
fn measure(x: &[f32], f0: f32) -> (f64, f64) {
    let start = (0.05 * RATE) as usize;
    let mut a: Vec<(f64, f64)> = (0..N)
        .map(|i| {
            let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N as f64).cos();
            (f64::from(x[start + i]) * w, 0.0)
        })
        .collect();
    fft(&mut a);
    let bin = RATE as f64 / N as f64;
    let p: Vec<f64> = a[..N / 2].iter().map(|(r, i)| r * r + i * i).collect();
    // tonal: within ±4 bins of a local peak that is the max within ±f0/3
    let half = ((f64::from(f0) / 3.0) / bin) as usize;
    let mut tonal = vec![false; p.len()];
    for k in 1..p.len() - 1 {
        let lo = k.saturating_sub(half);
        let hi = (k + half).min(p.len() - 1);
        if p[lo..=hi].iter().all(|v| *v <= p[k]) {
            for t in k.saturating_sub(4)..=(k + 4).min(p.len() - 1) {
                tonal[t] = true;
            }
        }
    }
    let (mut on, mut off) = (1e-30, 1e-30);
    for k in (1000.0 / bin) as usize..(8000.0 / bin) as usize {
        if tonal[k] { on += p[k] } else { off += p[k] }
    }
    // envelope wobble: RMS in 10 ms frames, 0.05..0.6 s, deviation from a fitted exp decay
    let fr = (0.01 * RATE) as usize;
    let db: Vec<f64> = (0..55)
        .map(|i| {
            let s = &x[start + i * fr..start + (i + 1) * fr];
            10.0 * (s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / fr as f64 + 1e-20)
                .log10()
        })
        .collect();
    let n = db.len() as f64;
    let mx = (n - 1.0) / 2.0;
    let my = db.iter().sum::<f64>() / n;
    let slope = db
        .iter()
        .enumerate()
        .map(|(i, y)| (i as f64 - mx) * (y - my))
        .sum::<f64>()
        / db.iter()
            .enumerate()
            .map(|(i, _)| (i as f64 - mx).powi(2))
            .sum::<f64>();
    let wob = (db
        .iter()
        .enumerate()
        .map(|(i, y)| (y - my - slope * (i as f64 - mx)).powi(2))
        .sum::<f64>()
        / n)
        .sqrt();
    (10.0 * (off / on).log10(), wob)
}

fn render_set(set: PluckSet, open: f32, fret: u8, v: f32) -> Vec<f32> {
    let model = set.instrument().strings();
    let bank = PluckBank::shared(set, 48_000).unwrap();
    let mut voice = StringVoice::new(RATE, 25.0, model);
    voice.set_open(open);
    let f = open * (f32::from(fret) / 12.0).exp2();
    let (p, amp, speed) = bank.choose(open, fret, v).unwrap();
    let tone = bank.tone(bank.fret_for(open, fret, v), v, p, speed);
    let steel = set.instrument() == GuitarModel::Steel;
    let colour = if steel {
        PluckColour {
            lift: 6.0,
            presence: -6.0,
            tone,
        }
    } else {
        PluckColour {
            tone,
            ..PluckColour::default()
        }
    };
    voice.pluck_recorded_onset(f, amp, speed, p, colour);
    let pre = (PRE_SECONDS * RATE) as usize;
    let mut out = vec![0.0f32; pre + (1.0 * RATE) as usize];
    for b in out.chunks_mut(64) {
        voice.render(b);
    }
    out[pre..].to_vec()
}

/// How unevenly the 2.5-8 kHz band rings from 30 ms to 500 ms: dB deviation from a straight decay.
fn beat(x: &[f32]) -> f64 {
    const W: usize = 512; // ~10.7 ms frames, hop 256
    let start = (0.03 * RATE) as usize;
    let end = (0.5 * RATE) as usize;
    let mut db = Vec::new();
    let mut at = start;
    while at + W <= end.min(x.len()) {
        let mut a: Vec<(f64, f64)> = (0..W)
            .map(|i| {
                let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / W as f64).cos();
                (f64::from(x[at + i]) * w, 0.0)
            })
            .collect();
        fft(&mut a);
        let bin = RATE as f64 / W as f64;
        let e: f64 = (1..W / 2)
            .filter(|k| {
                let f = *k as f64 * bin;
                f >= 2500.0 && f < 8000.0
            })
            .map(|k| a[k].0 * a[k].0 + a[k].1 * a[k].1)
            .sum();
        db.push(10.0 * (e + 1e-20).log10());
        at += 256;
    }
    let n = db.len() as f64;
    let mx = (n - 1.0) / 2.0;
    let my = db.iter().sum::<f64>() / n;
    let slope = db
        .iter()
        .enumerate()
        .map(|(i, y)| (i as f64 - mx) * (y - my))
        .sum::<f64>()
        / db.iter()
            .enumerate()
            .map(|(i, _)| (i as f64 - mx).powi(2))
            .sum::<f64>();
    (db.iter()
        .enumerate()
        .map(|(i, y)| (y - my - slope * (i as f64 - mx)).powi(2))
        .sum::<f64>()
        / n)
        .sqrt()
}

fn bright(x: &[f32]) -> f64 {
    let start = (0.03 * RATE) as usize;
    let mut a: Vec<(f64, f64)> = (0..N)
        .map(|i| {
            let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N as f64).cos();
            (f64::from(x[start + i]) * w, 0.0)
        })
        .collect();
    fft(&mut a);
    let bin = RATE as f64 / N as f64;
    let (mut lo, mut hi) = (1e-30, 1e-30);
    for k in 1..N / 2 {
        let p = a[k].0 * a[k].0 + a[k].1 * a[k].1;
        let f = k as f64 * bin;
        if f < 2000.0 {
            lo += p
        } else if f < 8000.0 {
            hi += p
        }
    }
    10.0 * (hi / lo).log10()
}

fn band_db(x: &[f32], from: f32, len: f32, lo: f64, hi: f64) -> f64 {
    let n = 4096usize;
    let start = (from * RATE) as usize;
    let mut acc = 0.0;
    let frames = ((len * RATE) as usize / n).max(1);
    for k in 0..frames {
        let mut a: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
                (f64::from(x[start + k * n + i]) * w, 0.0)
            })
            .collect();
        fft(&mut a);
        let bin = RATE as f64 / n as f64;
        acc += (1..n / 2)
            .filter(|j| {
                let f = *j as f64 * bin;
                f >= lo && f < hi
            })
            .map(|j| a[j].0 * a[j].0 + a[j].1 * a[j].1)
            .sum::<f64>();
    }
    10.0 * (acc + 1e-30).log10()
}

fn band_ratio(x: &[f32], from: f32, to: f32, top: (f64, f64)) -> f64 {
    let a = (from * RATE) as usize;
    let b = ((to * RATE) as usize).min(x.len());
    let n = (b - a).next_power_of_two();
    let mut d: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let v = if a + i < b {
                f64::from(x[a + i])
                    * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (b - a) as f64).cos())
            } else {
                0.0
            };
            (v, 0.0)
        })
        .collect();
    fft(&mut d);
    let bin = RATE as f64 / n as f64;
    let band = |lo: f64, hi: f64| {
        (1..n / 2)
            .filter(|k| {
                let f = *k as f64 * bin;
                f >= lo && f < hi
            })
            .map(|k| d[k].0 * d[k].0 + d[k].1 * d[k].1)
            .sum::<f64>()
            + 1e-30
    };
    10.0 * (band(top.0, top.1) / band(200.0, 1500.0)).log10()
}

fn main() {
    if std::env::var("LOADTIME").is_ok() {
        for set in [
            PluckSet::SteelPick,
            PluckSet::NylonFinger,
            PluckSet::ElectricPick,
        ] {
            let t = std::time::Instant::now();
            let _ = PluckBank::load(set, 48_000).unwrap();
            println!("{set:?}: {:.2} s", t.elapsed().as_secs_f32());
        }
        return;
    }
    if std::env::var("STAGES").is_ok() {
        let bank = match std::env::var("BANKFILE") {
            Ok(path) => {
                let file = PluckFile::decode(&std::fs::read(path).unwrap()).unwrap();
                let mut bank = PluckBank::from_file(&file, 48_000).unwrap();
                let model = GuitarModel::Steel.strings();
                bank.measure_onsets(model, 48_000);
                bank.measure_loudness(model, 48_000);
                std::sync::Arc::new(bank)
            }
            Err(_) => PluckBank::shared(PluckSet::SteelPick, 48_000).unwrap(),
        };
        for (name, open, fret) in [
            ("D12", 146.83f32, 12u8),
            ("D5", 146.83, 5),
            ("A12", 110.0, 12),
            ("A5", 110.0, 5),
            ("G12", 196.0, 12),
            ("E12", 329.63, 12),
        ] {
            let (p, amp, speed) = bank.choose(open, fret, 0.62).unwrap();
            let f = open * (f32::from(fret) / 12.0).exp2();
            let tone = bank.tone(bank.fret_for(open, fret, 0.62), 0.62, p, speed);
            let _ = tone;
            for (stage, colour, model) in
                [("bare", PluckColour::default(), GuitarModel::Steel.strings())]
            {
                let mut voice = StringVoice::new(RATE, 25.0, model);
                voice.set_open(open);
                voice.pluck_recorded_onset(f, amp, speed, p, colour);
                let pre = (PRE_SECONDS * RATE) as usize;
                let mut out = vec![0.0f32; pre + (0.7 * RATE) as usize];
                for b in out.chunks_mut(64) {
                    voice.render(b);
                }
                let bytes: Vec<u8> = out[pre..].iter().flat_map(|v| v.to_le_bytes()).collect();
                let path =
                    format!("/tmp/claude-1000/s/469364891356/scratchpad/st_{name}_{stage}.f32");
                std::fs::write(&path, bytes).unwrap();
                println!("{path},{f}");
            }
        }
        return;
    }
    if let Ok(spec) = std::env::var("RAWPART") {
        for item in spec.split(';') {
            let f: Vec<&str> = item.split(',').collect();
            let b = std::fs::read(f[0]).unwrap();
            let x: Vec<f32> = b
                .chunks(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            let f0: f64 = f[1].parse().unwrap();
            let seg = &x[4800..28800.min(x.len())];
            let lvl = |hz: f64| {
                let n = seg.len() as f64;
                let (mut re, mut im) = (0.0, 0.0);
                for (i, v) in seg.iter().enumerate() {
                    let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n).cos();
                    let a = 2.0 * std::f64::consts::PI * hz * i as f64 / RATE as f64;
                    re += f64::from(*v) * w * a.cos();
                    im += f64::from(*v) * w * a.sin();
                }
                10.0 * (re * re + im * im + 1e-30).log10()
            };
            let peak = |k: f64| {
                let mut best = f64::MIN;
                let mut c = -60.0;
                while c <= 60.0 {
                    best = best.max(lvl(f0 * k * (c / 1200.0f64).exp2()));
                    c += 2.0;
                }
                best
            };
            let parts: Vec<f64> = (1..=8).map(|k| peak(k as f64)).collect();
            let top = parts.iter().copied().fold(f64::MIN, f64::max);
            print!("{}: ", f[0]);
            for (k, l) in parts.iter().enumerate() {
                print!(" {}:{:.0}", k + 1, l - top);
            }
            println!();
        }
        return;
    }
    if std::env::var("PARTIALS").is_ok() {
        for (name, open) in [("D", 146.83f32), ("G", 196.0), ("A", 110.0)] {
            for fret in 5..=14u8 {
                let bank = PluckBank::shared(PluckSet::SteelPick, 48_000).unwrap();
                let (p, _, speed) = bank.choose(open, fret, 0.62).unwrap();
                let x = render_set(PluckSet::SteelPick, open, fret, 0.62);
                let f0 = open * (f32::from(fret) / 12.0).exp2();
                // Each partial's level (dB) and offset (cents) over 0.1-0.6 s.
                let seg = &x[4800..28800];
                let lvl = |hz: f64| {
                    let n = seg.len() as f64;
                    let (mut re, mut im) = (0.0, 0.0);
                    for (i, v) in seg.iter().enumerate() {
                        let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n).cos();
                        let a = 2.0 * std::f64::consts::PI * hz * i as f64 / RATE as f64;
                        re += f64::from(*v) * w * a.cos();
                        im += f64::from(*v) * w * a.sin();
                    }
                    10.0 * (re * re + im * im + 1e-30).log10()
                };
                let peak = |k: f64| {
                    let mut best = (f64::MIN, 0.0);
                    let mut c = -60.0;
                    while c <= 60.0 {
                        let hz = f64::from(f0) * k * (c / 1200.0f64).exp2();
                        let l = lvl(hz);
                        if l > best.0 {
                            best = (l, c);
                        }
                        c += 2.0;
                    }
                    best
                };
                let parts: Vec<(f64, f64)> = (1..=8).map(|k| peak(k as f64)).collect();
                let top = parts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
                print!(
                    "{name} {fret:2} (speed {:+.1} st, bright {:.0}): ",
                    12.0 * speed.log2(),
                    p.brightness
                );
                for (k, (l, c)) in parts.iter().enumerate() {
                    print!(" {}:{:.0}dB{:+.0}c", k + 1, l - top, c);
                }
                println!();
            }
        }
        return;
    }
    if std::env::var("AUDIT").is_ok() {
        let set = PluckSet::SteelPick;
        for (tuning, strings) in [
            ("standard", [329.63f32, 246.94, 196.0, 146.83, 110.0, 82.41]),
            ("C#", [277.18f32, 207.65, 164.81, 123.47, 92.5, 69.3]),
            ("dropD", [329.63f32, 246.94, 196.0, 146.83, 110.0, 73.42]),
        ] {
            for v in [0.37f32, 0.62, 0.87] {
                for (si, open) in strings.iter().enumerate() {
                    for fret in 0..=20u8 {
                        let bank = PluckBank::shared(set, 48_000).unwrap();
                        let (p, _, speed) = bank.choose(*open, fret, v).unwrap();
                        let x = render_set(set, *open, fret, v);
                        let f0 = open * (f32::from(fret) / 12.0).exp2();
                        let att = band_ratio(&x, 0.0, 0.03, (3000.0, 12000.0));
                        let ring = band_ratio(&x, 0.03, 0.1, (3000.0, 6000.0));
                        let (rough, _) = measure(&x, f0);
                        println!(
                            "{tuning} {v} {si} {open} {fret} {:.2} {:.1} {:.1} {:.1} {:.1} {:.1}",
                            12.0 * speed.log2(),
                            att,
                            ring,
                            rough,
                            p.attack_top,
                            p.brightness
                        );
                    }
                }
            }
        }
        return;
    }
    if std::env::var("BOARD").is_ok() {
        for set in [PluckSet::SteelPick, PluckSet::SteelFinger] {
            let bank = PluckBank::shared(set, 48_000).unwrap();
            for (tuning, strings) in [
                ("standard", [329.63f32, 246.94, 196.0, 146.83, 110.0, 82.41]),
                ("C#", [277.18f32, 207.65, 164.81, 123.47, 92.5, 69.3]),
                ("drop D", [329.63f32, 246.94, 196.0, 146.83, 110.0, 73.42]),
            ] {
                for v in [0.37f32, 0.62, 0.87] {
                    println!(
                        "== {set:?} {tuning} v{v}: attack top of the take played (dB), * = sped/slowed over 5 semitones"
                    );
                    for open in strings {
                        print!("{open:7.2}:");
                        for fret in 0..=20u8 {
                            let (p, _, speed) = bank.choose(open, fret, v).unwrap();
                            let shift = (12.0 * speed.log2()).abs();
                            print!(
                                " {:4.0}{}",
                                p.attack_top,
                                if shift > 5.0 { "*" } else { " " }
                            );
                        }
                        println!();
                    }
                }
            }
        }
        return;
    }
    if std::env::var("PEAKS").is_ok() {
        let note = 466.16f32;
        for open in [207.65f32, 246.94] {
            let mut model = GuitarModel::Steel.strings();
            model.pluck = PluckStyle::Computed;
            let mut voice = StringVoice::new(RATE, 25.0, model);
            voice.set_open(open);
            voice.pluck(Pluck {
                frequency: note,
                velocity: 0.6,
                attack: Attack::Pick,
                palm_mute: false,
                dead: false,
                harmonic: false,
            });
            let mut out = vec![0.0f32; (2.0 * RATE) as usize];
            for b in out.chunks_mut(64) {
                voice.render(b);
            }
            let spec = |from: f32| {
                let n = 16384usize;
                let st = (from * RATE) as usize;
                let mut a: Vec<(f64, f64)> = (0..n)
                    .map(|i| {
                        let w =
                            0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
                        (f64::from(out[st + i]) * w, 0.0)
                    })
                    .collect();
                fft(&mut a);
                a[..n / 2]
                    .iter()
                    .map(|(r, i)| 10.0 * (r * r + i * i + 1e-30).log10())
                    .collect::<Vec<f64>>()
            };
            let (e, l) = (spec(0.05), spec(1.2));
            let bin = RATE as f64 / 16384.0;
            print!("open {open}: ");
            for k in 2..e.len() - 2 {
                let f = k as f64 * bin;
                if f < 466.0 * 0.6 || f > 8000.0 {
                    continue;
                }
                if e[k] > e[k - 1]
                    && e[k] >= e[k + 1]
                    && e[k] > e[k - 2]
                    && e[k] >= e[k + 2]
                    && e[k] > -40.0
                {
                    print!(" {:.0}Hz({:.2}):{:.0}", f, f / 466.16, e[k] - l[k]);
                }
            }
            println!();
        }
        return;
    }
    if std::env::var("NYLON").is_ok() {
        for open in [82.41f32, 110.0, 146.83, 196.0, 246.94, 329.63] {
            print!("nylon {open:7.2}:");
            for fret in 9..=15u8 {
                let note = open * (f32::from(fret) / 12.0).exp2();
                let mut model = GuitarModel::Nylon.strings();
                model.pluck = PluckStyle::Computed;
                let mut voice = StringVoice::new(RATE, 25.0, model);
                voice.set_open(open);
                voice.pluck(Pluck {
                    frequency: note,
                    velocity: 0.6,
                    attack: Attack::Pick,
                    palm_mute: false,
                    dead: false,
                    harmonic: false,
                });
                let mut out = vec![0.0f32; (2.0 * RATE) as usize];
                for b in out.chunks_mut(64) {
                    voice.render(b);
                }
                print!(
                    " {fret}:{:.0}",
                    band_db(&out, 0.05, 0.2, 3000.0, 8000.0)
                        - band_db(&out, 1.2, 0.2, 3000.0, 8000.0)
                );
            }
            println!();
        }
        return;
    }
    if std::env::var("FRAC").is_ok() {
        for cents in [
            -50.0f32, -40.0, -30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0, 40.0, 50.0,
        ] {
            let note = 466.16f32 * (cents / 1200.0).exp2();
            let mut model = GuitarModel::Steel.strings();
            model.pluck = PluckStyle::Computed;
            model.inharmonicity = 0.0;
            let mut voice = StringVoice::new(RATE, 25.0, model);
            voice.pluck(Pluck {
                frequency: note,
                velocity: 0.6,
                attack: Attack::Pick,
                palm_mute: false,
                dead: false,
                harmonic: false,
            });
            let mut out = vec![0.0f32; (2.0 * RATE) as usize];
            for b in out.chunks_mut(64) {
                voice.render(b);
            }
            println!(
                "{cents:+} cents (period {:.2} samples): 4-8k falls {:.1} dB",
                RATE / note,
                band_db(&out, 0.05, 0.2, 4000.0, 8000.0) - band_db(&out, 1.2, 0.2, 4000.0, 8000.0)
            );
        }
        return;
    }
    if std::env::var("SWEEP").is_ok() {
        let note = 466.16f32;
        for inh in [true, false] {
            for open in [
                146.83f32, 164.81, 185.0, 196.0, 207.65, 220.0, 246.94, 277.18, 329.63,
            ] {
                let mut model = GuitarModel::Steel.strings();
                model.pluck = PluckStyle::Computed;
                if !inh {
                    model.inharmonicity = 0.0;
                }
                let mut voice = StringVoice::new(RATE, 25.0, model);
                voice.set_open(open);
                voice.pluck(Pluck {
                    frequency: note,
                    velocity: 0.6,
                    attack: Attack::Pick,
                    palm_mute: false,
                    dead: false,
                    harmonic: false,
                });
                let mut out = vec![0.0f32; (2.0 * RATE) as usize];
                for b in out.chunks_mut(64) {
                    voice.render(b);
                }
                let early = band_db(&out, 0.05, 0.2, 4000.0, 8000.0);
                let late = band_db(&out, 1.2, 0.2, 4000.0, 8000.0);
                let fe = band_db(&out, 0.05, 0.2, 400.0, 600.0);
                let fl = band_db(&out, 1.2, 0.2, 400.0, 600.0);
                println!(
                    "inh {inh} open {open:7.2} fret {:4.1}: 4-8k falls {:5.1} dB, fundamental falls {:5.1} dB",
                    12.0 * (note / open).log2(),
                    early - late,
                    fe - fl
                );
            }
        }
        return;
    }
    if let Ok(spec) = std::env::var("WAVV") {
        for item in spec.split(';') {
            let f: Vec<&str> = item.split(',').collect();
            let x = render_set(
                PluckSet::SteelPick,
                f[0].parse().unwrap(),
                f[1].parse().unwrap(),
                f[2].parse().unwrap(),
            );
            let bytes: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(f[3], bytes).unwrap();
        }
        return;
    }
    if let Ok(spec) = std::env::var("WAV") {
        for item in spec.split(';') {
            let f: Vec<&str> = item.split(',').collect();
            let x = render(f[0], f[1].parse().unwrap(), f[2].parse().unwrap());
            let bytes: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(f[3], bytes).unwrap();
        }
        return;
    }
    if std::env::var("ROUGH").is_ok() {
        for set in [
            PluckSet::SteelPick,
            PluckSet::SteelFinger,
            PluckSet::NylonPick,
            PluckSet::NylonFinger,
        ] {
            let bank = PluckBank::shared(set, 48_000).unwrap();
            for open in [82.41f32, 110.0, 146.83, 196.0, 246.94, 329.63] {
                print!("{set:?} {open:7.2}:");
                for fret in [0u8, 5, 12] {
                    for v in [0.37f32, 0.62, 0.87] {
                        if let Some((p, _, speed)) = bank.choose(open, fret, v) {
                            if (speed - 1.0).abs() < 1e-3 {
                                print!(
                                    " {fret}/{v}:{:+.1}/{:.1}{}",
                                    p.attack_top,
                                    p.roughness,
                                    if p.rough { "R" } else { "" }
                                );
                            }
                        }
                    }
                }
                println!();
            }
        }
        return;
    }
    if std::env::var("TONEDUMP").is_ok() {
        let bank = PluckBank::shared(PluckSet::SteelPick, 48_000).unwrap();
        let v = 79.0 / 127.0;
        for (n, open) in [("B", 246.94f32), ("G", 196.0), ("A", 110.0), ("G#", 207.65)] {
            for fret in 9..=17u8 {
                let (p, _a, speed) = bank.choose(open, fret, v).unwrap();
                let t = bank.tone(bank.fret_for(open, fret, v), v, p, speed);
                println!(
                    "{n} {fret}: speed {speed:.3} bright {:.1} aim {:.1} rec {:?} reach {:.2} tone {t:+.1}",
                    p.brightness, p.aim, p.recorded_brightness, p.tone_reach
                );
            }
        }
        return;
    }
    if std::env::var("TAKES").is_ok() {
        for set in [
            PluckSet::SteelPick,
            PluckSet::SteelFinger,
            PluckSet::NylonPick,
            PluckSet::NylonFinger,
        ] {
            let bank = PluckBank::shared(set, 48_000).unwrap();
            let opens = if matches!(set, PluckSet::SteelPick | PluckSet::SteelFinger) {
                [82.41f32, 110.0, 146.83, 196.0, 246.94, 329.63]
            } else {
                [82.41f32, 110.0, 146.83, 196.0, 246.94, 329.63]
            };
            println!(
                "== {set:?}: string fret vel | brightness attack_top roughness rough | rendered 2-8k"
            );
            for open in opens {
                for fret in [0u8, 5, 12] {
                    for v in [0.37f32, 0.62, 0.87] {
                        let Some((p, amp, speed)) = bank.choose(open, fret, v) else {
                            continue;
                        };
                        if (speed - 1.0).abs() > 0.01 {
                            continue;
                        }
                        let style = if matches!(set, PluckSet::SteelPick | PluckSet::NylonPick) {
                            "pick"
                        } else {
                            "finger"
                        };
                        let _ = amp;
                        let x = render_set(set, open, fret, v);
                        println!(
                            "  {open:7.2} {fret:2} {v:.2} | bright {:6.1} | beat {:5.2} dB",
                            p.brightness,
                            beat(&x)
                        );
                        let _ = style;
                    }
                }
            }
        }
        return;
    }
    if let Ok(files) = std::env::var("RAW") {
        for f in files.split(',') {
            let b = std::fs::read(f).unwrap();
            let x: Vec<f32> = b
                .chunks(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            println!("{f}: {:.1} dB, beat {:.2} dB", bright(&x), beat(&x));
        }
        return;
    }
    if std::env::var("BRIGHT").is_ok() {
        for (tuning, strings) in [
            (
                "standard",
                [
                    ("E", 329.63f32),
                    ("B", 246.94),
                    ("G", 196.0),
                    ("D", 146.83),
                    ("A", 110.0),
                    ("E2", 82.41),
                ],
            ),
            (
                "C#",
                [
                    ("C#", 277.18f32),
                    ("G#", 207.65),
                    ("E", 164.81),
                    ("B", 123.47),
                    ("F#", 92.5),
                    ("C#2", 69.3),
                ],
            ),
        ] {
            for style in ["pick", "finger", "computed"] {
                println!("== {tuning} {style}: dB at 2-8 kHz against below 2 kHz");
                print!("fret");
                for (n, _) in strings {
                    print!(" {n:>6}");
                }
                println!();
                for fret in 0..=20u8 {
                    print!("{fret:4}");
                    for (_, open) in strings {
                        print!(" {:6.1}", bright(&render(style, open, fret)));
                    }
                    println!();
                }
            }
        }
        return;
    }
    for set in [PluckSet::SteelPick, PluckSet::SteelFinger] {
        let bank = PluckBank::shared(set, 48_000).unwrap();
        for (name, open) in [("C#", 277.18f32), ("G#", 207.65)] {
            print!("{set:?} {name}: ");
            for fret in 9..=20u8 {
                for v in [0.6f32] {
                    let (p, _a, speed) = bank.choose(open, fret, v).unwrap();
                    let t = bank.tone(bank.fret_for(open, fret, v), v, p, speed);
                    print!("{fret}:{t:+.1} ");
                }
            }
            println!();
        }
    }
    if std::env::var("TONES_ONLY").is_ok() {
        return;
    }
    let strings = [
        ("C#", 277.18f32),
        ("G#", 207.65),
        ("E", 164.81),
        ("B", 123.47),
    ];
    for style in ["computed", "pick", "finger"] {
        println!("== {style}: between-partials dB (1-8 kHz) / envelope wobble dB");
        print!("fret ");
        for (n, _) in strings {
            print!("  {n:>14}");
        }
        println!();
        for fret in 0..=22u8 {
            print!("{fret:4} ");
            for (_, open) in strings {
                let f0 = open * (f32::from(fret) / 12.0).exp2();
                let (r, w) = measure(&render(style, open, fret), f0);
                print!("  {r:7.1} /{w:5.2}");
            }
            println!();
        }
    }
}
