//! Reads every store on this PC and prints what it found, with timings. Changes nothing.
use acervo_core::{library, settings::Settings};

fn main() {
    let s = Settings::default();
    let (snap, rep) = library::refresh(&library::Snapshot::default(), &s, true);
    println!("full read: {:.1} ms", rep.ms);
    for r in &rep.sources {
        println!("  {:9} {:4} games  {:7.1} ms", r.source, r.games, r.ms);
    }
    let (_, rep2) = library::refresh(&snap, &s, false);
    println!("check with nothing changed: {:.1} ms (changed={})", rep2.ms, rep2.changed);
    if std::env::args().any(|a| a == "--list") {
        for g in &snap.games {
            println!("{:28} {:40} {:>8} min  art:{}{}{}", g.id, g.name, g.steam_minutes.unwrap_or(-1),
                if g.local_art.cover.is_some() {"C"} else {"-"}, if g.local_art.hero.is_some() {"H"} else {"-"}, if g.local_art.logo.is_some() {"L"} else {"-"});
        }
    }
}
