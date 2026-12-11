//! Command line. Normal use has no arguments; the rest is for the updater and the hidden tests.
//!
//! --plan <file>          writes what the Play button would run for every game, opens nothing, exits
//! --shots <dir>          hidden window (off every monitor) that takes the test photos into <dir>, then exits
//! --bench <seconds>      hidden window that measures the frame rate for that long, report in --out
//! --size <W>x<H>         size of the hidden window (default 3440x1440)
//! --out <dir>            where --bench writes its report
//! --update               downloads and checks the newest release without opening the window
//! --play-test <id>       hidden window that presses Play on that game like the button does, for the test of
//!                        "close Acervo when a game starts" (report and photos in --out)
//! --startup <file>       (native window) hidden window that writes how long each step of the opening took, then exits

use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct Opts {
    pub plan_out: Option<PathBuf>,
    pub shots: Option<PathBuf>,
    pub bench: Option<u64>,
    pub out: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub update_now: bool,
    pub play_test: Option<String>,
    pub startup: Option<PathBuf>,
}

impl Opts {
    pub fn parse() -> Opts {
        let mut o = Opts { width: 3440, height: 1440, ..Default::default() };
        let mut it = std::env::args().skip(1);
        while let Some(a) = it.next() {
            match a.as_str() {
                "--plan" => o.plan_out = it.next().map(PathBuf::from),
                "--shots" => o.shots = it.next().map(PathBuf::from),
                "--bench" => o.bench = it.next().and_then(|v| v.parse().ok()),
                "--out" => o.out = it.next().map(PathBuf::from),
                "--update" => o.update_now = true,
                "--play-test" => o.play_test = it.next(),
                "--startup" => o.startup = it.next().map(PathBuf::from),
                "--size" => {
                    if let Some((w, h)) = it.next().as_deref().and_then(|v| v.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
                        o.width = w;
                        o.height = h;
                    }
                }
                _ => {}
            }
        }
        o
    }

    pub fn is_test(&self) -> bool {
        self.shots.is_some() || self.bench.is_some()
    }

    /// Window off every monitor, never focused: the photo and bench runs, and the Play test (which otherwise runs like
    /// the normal app: settings are saved and the window closes for real).
    pub fn hidden(&self) -> bool {
        self.is_test() || self.play_test.is_some() || self.startup.is_some()
    }

    pub fn is_bench(&self) -> bool {
        self.bench.is_some()
    }

    pub fn mode(&self) -> Option<&'static str> {
        if self.shots.is_some() {
            Some("shots")
        } else if self.bench.is_some() {
            Some("bench")
        } else if self.play_test.is_some() {
            Some("play")
        } else {
            None
        }
    }
}
