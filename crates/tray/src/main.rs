//! Acervo's tray watcher: counts play time. It sleeps until Windows says a window came to the front
//! (SetWinEventHook, EVENT_SYSTEM_FOREGROUND), looks up which game that process belongs to, and then waits on the
//! process handle until it ends. No process listing on a timer: the only periodic work is one database write per
//! minute while a game is open.
//!
//! Switches: `--quit` closes a running watcher; `--simulate-foreground <pid>` hands a process to the running watcher
//! as if its window had come to the front (used by the tests); `--fps-file <trace.etl> <pid> <out.json>` counts one
//! process's frames from a trace file, through the same code as the live session (tests).

#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(windows)]
mod fps;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    win::main();
}

#[cfg(not(windows))]
fn main() {}
