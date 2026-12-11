//! Frame rate of a play session, counted from the times the game handed each frame to Windows (its "Present" calls,
//! seen by the tray watcher through Windows' own event tracing). Frame times go into a histogram, so a session of
//! hours costs the same few kilobytes as one of a minute, and the slow percentile comes out exact to 0.05 ms.

/// Width of one histogram bucket, in milliseconds.
const STEP_MS: f64 = 0.05;
/// Frame times above this are pauses (loading, the game in the background not drawing), not frames: left out.
pub const PAUSE_MS: f64 = 250.0;
const BUCKETS: usize = (PAUSE_MS / STEP_MS) as usize;
/// Less than this much measured time says nothing about the game.
pub const MIN_SECS: f64 = 10.0;

#[derive(Clone)]
pub struct Frames {
    hist: Vec<u32>,
    frames: u64,
    total_ms: f64,
}

impl Default for Frames {
    fn default() -> Self {
        Frames { hist: vec![0; BUCKETS], frames: 0, total_ms: 0.0 }
    }
}

/// What a session (or a game, over its sessions) gets.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FpsSummary {
    /// frames per second over the measured time
    pub avg: f64,
    /// the "1% low": the rate at the frame time that only 1% of the frames were slower than
    pub low1: f64,
    pub frames: u64,
    /// measured time, in seconds (pauses left out)
    pub secs: f64,
}

impl Frames {
    /// One frame that took `ms` since the previous one.
    pub fn add(&mut self, ms: f64) {
        if !(ms > 0.0) || ms >= PAUSE_MS {
            return;
        }
        let b = ((ms / STEP_MS) as usize).min(BUCKETS - 1);
        self.hist[b] += 1;
        self.frames += 1;
        self.total_ms += ms;
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn secs(&self) -> f64 {
        self.total_ms / 1000.0
    }

    pub fn merge(&mut self, o: &Frames) {
        for (a, b) in self.hist.iter_mut().zip(&o.hist) {
            *a += b;
        }
        self.frames += o.frames;
        self.total_ms += o.total_ms;
    }

    pub fn summary(&self) -> Option<FpsSummary> {
        if self.frames == 0 || self.total_ms <= 0.0 {
            return None;
        }
        // the slowest 1%: walk down from the longest frame times until 1% of the frames are behind
        let want = (self.frames as f64 * 0.01).ceil().max(1.0) as u64;
        let mut seen = 0u64;
        let mut p99 = STEP_MS;
        for (i, n) in self.hist.iter().enumerate().rev() {
            seen += *n as u64;
            if seen >= want {
                p99 = (i as f64 + 0.5) * STEP_MS;
                break;
            }
        }
        Some(FpsSummary { avg: self.frames as f64 * 1000.0 / self.total_ms, low1: 1000.0 / p99, frames: self.frames, secs: self.secs() })
    }
}

/// A game over its sessions: frames over time for the average, the 1% low weighted by each session's time.
pub fn combine(list: &[FpsSummary]) -> Option<FpsSummary> {
    let good: Vec<&FpsSummary> = list.iter().filter(|s| s.secs >= MIN_SECS && s.frames > 0).collect();
    let secs: f64 = good.iter().map(|s| s.secs).sum();
    if secs <= 0.0 {
        return None;
    }
    let frames: u64 = good.iter().map(|s| s.frames).sum();
    let low1 = good.iter().map(|s| s.low1 * s.secs).sum::<f64>() / secs;
    Some(FpsSummary { avg: frames as f64 / secs, low1, frames, secs })
}

/// Whether the watcher may measure: Windows starts the trace session it needs only for an administrator or a member
/// of "Performance Log Users", and a new group membership only counts after signing out and back in.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    /// this sign-in has the group (or runs as administrator): measuring
    Ready,
    /// the account is in the group, but this sign-in started before: sign out and back in
    SignOut,
    /// not in the group yet
    Needed,
}

#[cfg(windows)]
pub use access::{access, grant};

#[cfg(not(windows))]
pub fn access() -> Access {
    Access::Needed
}

#[cfg(windows)]
mod access {
    use super::Access;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::*;
    use windows::Win32::NetworkManagement::NetManagement::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn well_known(kind: WELL_KNOWN_SID_TYPE) -> Vec<u8> {
        let mut size = SECURITY_MAX_SID_SIZE;
        let mut buf = vec![0u8; size as usize];
        unsafe {
            let _ = CreateWellKnownSid(kind, None, Some(PSID(buf.as_mut_ptr() as _)), &mut size);
        }
        buf
    }

    fn in_token(sid: &mut [u8]) -> bool {
        let mut yes = windows::core::BOOL(0);
        unsafe { CheckTokenMembership(None, PSID(sid.as_mut_ptr() as _), &mut yes) }.is_ok() && yes.as_bool()
    }

    /// (name, domain) of a SID, as this Windows names it (the group's name is translated).
    fn name_of(sid: PSID) -> Option<(String, String)> {
        let mut name = [0u16; 256];
        let mut dom = [0u16; 256];
        let (mut nl, mut dl) = (name.len() as u32, dom.len() as u32);
        let mut use_ = SID_NAME_USE::default();
        unsafe { LookupAccountSidW(PCWSTR::null(), sid, Some(PWSTR(name.as_mut_ptr())), &mut nl, Some(PWSTR(dom.as_mut_ptr())), &mut dl, &mut use_) }.ok()?;
        Some((String::from_utf16_lossy(&name[..nl as usize]), String::from_utf16_lossy(&dom[..dl as usize])))
    }

    /// The signed-in account, as DOMAIN\name.
    fn me() -> Option<String> {
        unsafe {
            let mut tok = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
            let mut buf = vec![0u64; 64];
            let mut len = 0u32;
            let r = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), (buf.len() * 8) as u32, &mut len);
            let _ = CloseHandle(tok);
            r.ok()?;
            let user = &*(buf.as_ptr() as *const TOKEN_USER);
            let (n, d) = name_of(user.User.Sid)?;
            Some(format!("{d}\\{n}"))
        }
    }

    fn group_name() -> Option<String> {
        let mut sid = well_known(WinBuiltinPerfLoggingUsersSid);
        name_of(PSID(sid.as_mut_ptr() as _)).map(|(n, _)| n)
    }

    /// The account's local groups as saved (not as this sign-in got them).
    fn saved_member() -> bool {
        let (Some(me), Some(group)) = (me(), group_name()) else { return false };
        let user: Vec<u16> = me.encode_utf16().chain(Some(0)).collect();
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let (mut read, mut total) = (0u32, 0u32);
        let r = unsafe { NetUserGetLocalGroups(PCWSTR::null(), PCWSTR(user.as_ptr()), 0, LG_INCLUDE_INDIRECT, &mut ptr, u32::MAX, &mut read, &mut total) };
        if r != 0 || ptr.is_null() {
            return false;
        }
        let list = unsafe { std::slice::from_raw_parts(ptr as *const LOCALGROUP_USERS_INFO_0, read as usize) };
        let found = list.iter().any(|g| unsafe { g.lgrui0_name.to_string() }.is_ok_and(|n| n.eq_ignore_ascii_case(&group)));
        unsafe { NetApiBufferFree(Some(ptr as _)) };
        found
    }

    #[cfg(test)]
    #[test]
    fn finds_the_group_and_the_account() {
        // read-only: the names as this Windows gives them, and the access as it is now
        assert!(group_name().is_some_and(|n| !n.is_empty()));
        assert!(me().is_some_and(|m| m.contains('\\')));
        let _ = access();
    }

    pub fn access() -> Access {
        if in_token(&mut well_known(WinBuiltinPerfLoggingUsersSid)) || in_token(&mut well_known(WinBuiltinAdministratorsSid)) {
            Access::Ready
        } else if saved_member() {
            Access::SignOut
        } else {
            Access::Needed
        }
    }

    /// Puts the signed-in account in "Performance Log Users": Windows' own `net localgroup`, run as administrator
    /// (Windows asks the person first). Gives back the access after it, the same as before when the person said no.
    pub fn grant() -> Result<Access, String> {
        let me = me().ok_or("could not read the signed-in account")?;
        let group = group_name().ok_or("could not find the Performance Log Users group")?;
        let params: Vec<u16> = format!("localgroup \"{group}\" \"{me}\" /add").encode_utf16().chain(Some(0)).collect();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: windows::core::w!("runas"),
            lpFile: windows::core::w!("net.exe"),
            lpParameters: PCWSTR(params.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(access());
            }
            return Err(e.message());
        }
        if !info.hProcess.is_invalid() {
            unsafe {
                WaitForSingleObject(info.hProcess, 60_000);
                let _ = CloseHandle(info.hProcess);
            }
        }
        // "already a member" also ends in an error code: the saved groups say what really happened
        Ok(access())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_rate() {
        let mut f = Frames::default();
        for _ in 0..6000 {
            f.add(1000.0 / 120.0);
        }
        let s = f.summary().unwrap();
        assert!((s.avg - 120.0).abs() < 0.01, "{s:?}");
        assert!((s.low1 - 120.0).abs() < 1.0, "{s:?}");
        assert!((s.secs - 50.0).abs() < 0.01);
    }

    #[test]
    fn slow_frames_pull_the_low_down_and_pauses_are_left_out() {
        let mut f = Frames::default();
        for i in 0..1000 {
            // 2% of the frames take 25 ms (40 fps), the rest 10 ms (100 fps)
            f.add(if i % 50 == 0 { 25.0 } else { 10.0 });
        }
        f.add(2000.0); // a loading screen
        f.add(0.0);
        let s = f.summary().unwrap();
        assert_eq!(s.frames, 1000);
        assert!((s.low1 - 40.0).abs() < 0.2, "{s:?}");
        assert!(s.avg > 95.0 && s.avg < 100.0, "{s:?}");
    }

    #[test]
    fn games_combine_by_time() {
        let a = FpsSummary { avg: 60.0, low1: 50.0, frames: 3600, secs: 60.0 };
        let b = FpsSummary { avg: 120.0, low1: 100.0, frames: 21600, secs: 180.0 };
        let tiny = FpsSummary { avg: 999.0, low1: 999.0, frames: 9990, secs: 1.0 };
        let c = combine(&[a, b, tiny]).unwrap();
        assert!((c.avg - 105.0).abs() < 1e-9, "{c:?}");
        assert!((c.low1 - 87.5).abs() < 1e-9, "{c:?}");
        assert_eq!(combine(&[tiny]), None);
        assert_eq!(Frames::default().summary(), None);
    }
}
