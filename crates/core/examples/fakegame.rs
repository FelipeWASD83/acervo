//! A stand-in "game" for the tests: does nothing for a while, then exits. The time comes from the first numeric
//! argument or FAKEGAME_SECS (so it can also pose as an emulator called with "-f -g <file>"), 5 seconds by default.
fn main() {
    let secs: u64 = std::env::args()
        .skip(1)
        .find_map(|a| a.parse().ok())
        .or_else(|| std::env::var("FAKEGAME_SECS").ok()?.parse().ok())
        .unwrap_or(5);
    std::thread::sleep(std::time::Duration::from_secs(secs));
}
