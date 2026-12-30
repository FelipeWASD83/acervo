//! What Steam knows of each app: only the `common.type` and `common.name` of the installed ones are read, to tell games
//! from programs, tools and redistributables. Two places: `appcache\appinfo.vdf`, one file (versions 0x27 to 0x29; 0x29
//! has a string table), and, since the Steam of December 2026, `appcache\appinfo\appinfo_00.vdf` to `_ff.vdf` (0x2a).
//!
//! A 0x2a file, all numbers in 32 bits: magic, universe, which file it is, how many files, apps, bytes of the index,
//! strings, bytes of the strings, bytes of the data, two checksums. Then the index (80 bytes per app: id, where its data
//! starts, how long it is, and what is not used here), the strings, and the data (a SHA-1 and the same binary tree).

use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AppInfo {
    pub kind: String,
    pub name: String,
}

struct Reader<'a> {
    b: &'a [u8],
    strings: Option<Vec<String>>,
}

#[derive(Debug)]
enum Val {
    Obj(Vec<(String, Val)>),
    Str(String),
    Other,
}

impl<'a> Reader<'a> {
    fn cstr(&self, pos: &mut usize) -> Option<String> {
        let start = *pos;
        let end = start + self.b.get(start..)?.iter().position(|&c| c == 0)?;
        *pos = end + 1;
        Some(String::from_utf8_lossy(&self.b[start..end]).into_owned())
    }

    fn u32(&self, pos: &mut usize) -> Option<u32> {
        let v = u32::from_le_bytes(self.b.get(*pos..*pos + 4)?.try_into().ok()?);
        *pos += 4;
        Some(v)
    }

    fn key(&self, pos: &mut usize) -> Option<String> {
        match &self.strings {
            Some(t) => {
                let i = self.u32(pos)? as usize;
                t.get(i).cloned()
            }
            None => self.cstr(pos),
        }
    }

    fn obj(&self, pos: &mut usize, depth: u32) -> Option<Vec<(String, Val)>> {
        if depth > 64 {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let t = *self.b.get(*pos)?;
            *pos += 1;
            if t == 8 {
                return Some(out);
            }
            let name = self.key(pos)?;
            let val = match t {
                0 => Val::Obj(self.obj(pos, depth + 1)?),
                1 => Val::Str(self.cstr(pos)?),
                2 | 3 | 4 | 6 => {
                    *pos += 4;
                    Val::Other
                }
                5 => {
                    while self.b.get(*pos..*pos + 2)? != [0, 0] {
                        *pos += 2;
                    }
                    *pos += 2;
                    Val::Other
                }
                7 | 10 => {
                    *pos += 8;
                    Val::Other
                }
                _ => return None,
            };
            out.push((name, val));
        }
    }
}

/// `common.type` and `common.name` of a tree that starts at the bytes of its root.
fn info(r: &Reader, pos: &mut usize) -> Option<AppInfo> {
    let items = r.obj(pos, 0)?;
    let Some(Val::Obj(common)) = find(&items, "common") else { return None };
    let s = |k| match find(common, k) {
        Some(Val::Str(v)) => v.clone(),
        _ => String::new(),
    };
    Some(AppInfo { kind: s("type").to_lowercase(), name: s("name") })
}

fn find<'v>(items: &'v [(String, Val)], key: &str) -> Option<&'v Val> {
    items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
}

/// Reads the info of the wanted app ids. Unknown format or a damaged file gives an empty map (callers fall back).
pub fn read(bytes: &[u8], wanted: &HashSet<u32>) -> HashMap<u32, AppInfo> {
    let mut out = HashMap::new();
    if bytes.len() < 16 {
        return out;
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    if magic >> 8 != 0x075644 {
        return out;
    }
    let version = magic & 0xFF;
    let mut r = Reader { b: bytes, strings: None };
    let mut pos = 8usize;
    if version >= 0x29 {
        let table = u64::from_le_bytes(bytes[8..16].try_into().unwrap()) as usize;
        pos = 16;
        let mut sp = table;
        let Some(count) = r.u32(&mut sp) else { return out };
        let mut strings = Vec::with_capacity(count as usize);
        for _ in 0..count {
            match r.cstr(&mut sp) {
                Some(s) => strings.push(s),
                None => return out,
            }
        }
        r.strings = Some(strings);
    }
    loop {
        let mut p = pos;
        let (Some(app), Some(size)) = (r.u32(&mut p), r.u32(&mut p)) else { break };
        if app == 0 {
            break;
        }
        let body = p;
        if wanted.contains(&app) {
            // info state, last updated, access token, sha1, change number, (binary sha1 from 0x28)
            let mut kv = body + 4 + 4 + 8 + 20 + 4 + if version >= 0x28 { 20 } else { 0 };
            kv += 1; // root type byte
            let root_ok = if r.strings.is_some() {
                kv += 4;
                true
            } else {
                r.cstr(&mut kv).is_some()
            };
            if root_ok {
                if let Some(i) = info(&r, &mut kv) {
                    out.insert(app, i);
                }
            }
        }
        pos = body + size as usize;
        if pos >= bytes.len() {
            break;
        }
    }
    out
}

const SHARD: u32 = 0x0756_442a;
const SHARD_HEAD: usize = 44;
const SHARD_ENTRY: usize = 80;
const SHA1: usize = 20;

/// Reads the info of the wanted app ids from one 0x2a file, as `read` does from the old one.
pub fn read_shard(bytes: &[u8], wanted: &HashSet<u32>) -> HashMap<u32, AppInfo> {
    let mut out = HashMap::new();
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?));
    let size = |at: usize| word(at).map(|v| v as usize);
    if word(0) != Some(SHARD) {
        return out;
    }
    let (Some(apps), Some(index), Some(count), Some(table)) = (size(16), size(20), size(24), size(28)) else { return out };
    if apps.checked_mul(SHARD_ENTRY) != Some(index) {
        return out;
    }
    let here: Vec<(u32, usize)> = (0..apps)
        .map_while(|i| {
            let at = SHARD_HEAD + i * SHARD_ENTRY;
            Some((word(at)?, size(at + 4)?))
        })
        .filter(|(id, _)| wanted.contains(id))
        .collect();
    if here.is_empty() {
        return out;
    }
    let names = SHARD_HEAD + index;
    let data = names + table;
    let Some(names) = bytes.get(names..data) else { return out };
    let strings: Vec<String> = names.split(|&c| c == 0).take(count).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
    let r = Reader { b: bytes, strings: Some(strings) };
    for (id, start) in here {
        // after the SHA-1, the byte and the name of the root
        let mut pos = data + start + SHA1 + 1 + 4;
        if let Some(i) = info(&r, &mut pos) {
            out.insert(id, i);
        }
    }
    out
}

/// The wanted apps from wherever this Steam keeps them. The old file may stay behind, forgotten, after the update that
/// brought the folder: what the folder says wins.
pub fn load(appcache: &Path, wanted: &HashSet<u32>) -> HashMap<u32, AppInfo> {
    let mut out = std::fs::read(appcache.join("appinfo.vdf")).map(|b| read(&b, wanted)).unwrap_or_default();
    for f in std::fs::read_dir(appcache.join("appinfo")).into_iter().flatten().flatten() {
        if let Ok(b) = std::fs::read(f.path()) {
            out.extend(read_shard(&b, wanted));
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds a 0x2a file with the given (app id, type, name) entries.
    pub fn build_shard(apps: &[(u32, &str, &str)]) -> Vec<u8> {
        let names = b"appinfo\0appid\0common\0type\0name\0";
        let (mut index, mut data) = (Vec::new(), Vec::new());
        for (id, kind, name) in apps {
            let mut d = vec![7u8; SHA1];
            d.extend([0, 0, 0, 0, 0]); // root "appinfo"
            d.extend([2, 1, 0, 0, 0]);
            d.extend(id.to_le_bytes());
            d.extend([0, 2, 0, 0, 0]);
            for (key, text) in [(3u8, kind), (4, name)] {
                d.extend([1, key, 0, 0, 0]);
                d.extend(text.as_bytes());
                d.push(0);
            }
            d.extend([8, 8]);
            let mut e = Vec::new();
            for v in [*id, data.len() as u32, d.len() as u32] {
                e.extend(v.to_le_bytes());
            }
            e.resize(SHARD_ENTRY, 0);
            index.extend(e);
            data.extend(d);
        }
        let mut out = Vec::new();
        for v in [SHARD, 1, 0x72, 256, apps.len() as u32, index.len() as u32, 5, names.len() as u32, data.len() as u32, 0, 0] {
            out.extend(v.to_le_bytes());
        }
        out.extend(index);
        out.extend(names);
        out.extend(data);
        out
    }

    #[test]
    fn reads_the_files_of_the_new_steam() {
        let b = build_shard(&[(10, "Game", "Ten"), (20, "Application", "Twenty"), (30, "Tool", "Thirty")]);
        let m = read_shard(&b, &[10, 20, 99].into_iter().collect());
        assert_eq!(m.len(), 2);
        assert_eq!(m[&10], AppInfo { kind: "game".into(), name: "Ten".into() });
        assert_eq!(m[&20].kind, "application");
        // one with no app, cut anywhere, or with numbers that lead outside: nothing, and never a panic
        let all = [10, 20, 30].into_iter().collect();
        assert!(read_shard(&build_shard(&[]), &all).is_empty());
        for cut in 0..b.len() {
            read_shard(&b[..cut], &all);
        }
        for at in 0..b.len() {
            let mut wrong = b.clone();
            wrong[at] = 0xff;
            read_shard(&wrong, &all);
        }
        assert!(read(&b, &all).is_empty());
    }

    #[test]
    fn the_folder_wins_over_the_file_left_behind() {
        let dir = std::env::temp_dir().join(format!("acervo-appinfo-{}", std::process::id()));
        let wanted = [10, 20, 30].into_iter().collect();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("appinfo.vdf"), build(&[(10, "Game", "Ten"), (20, "Game", "Twenty")])).unwrap();
        assert_eq!(load(&dir, &wanted)[&20].kind, "game");
        std::fs::create_dir_all(dir.join("appinfo")).unwrap();
        std::fs::write(dir.join("appinfo").join("appinfo_72.vdf"), build_shard(&[(20, "Application", "Twenty")])).unwrap();
        std::fs::write(dir.join("appinfo").join("appinfo_73.vdf"), build_shard(&[(30, "Tool", "Thirty")])).unwrap();
        let m = load(&dir, &wanted);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((m[&10].kind.as_str(), m[&20].kind.as_str(), m[&30].kind.as_str()), ("game", "application", "tool"));
    }

    /// Builds a version 0x29 appinfo.vdf with the given (app id, type, name) entries.
    pub fn build(apps: &[(u32, &str, &str)]) -> Vec<u8> {
        let strings = ["appinfo", "common", "type", "name"];
        let mut body_all = Vec::new();
        for (id, kind, name) in apps {
            let mut kv = vec![0u8];
            kv.extend(0u32.to_le_bytes()); // root "appinfo"
            kv.push(0);
            kv.extend(1u32.to_le_bytes()); // "common"
            kv.push(1);
            kv.extend(2u32.to_le_bytes());
            kv.extend(kind.as_bytes());
            kv.push(0);
            kv.push(1);
            kv.extend(3u32.to_le_bytes());
            kv.extend(name.as_bytes());
            kv.push(0);
            kv.push(8); // end common
            kv.push(8); // end root
            let mut entry = Vec::new();
            entry.extend([0u8; 4 + 4 + 8 + 20 + 4 + 20]);
            entry.extend(kv);
            body_all.extend(id.to_le_bytes());
            body_all.extend((entry.len() as u32).to_le_bytes());
            body_all.extend(entry);
        }
        body_all.extend(0u32.to_le_bytes());
        let mut out = Vec::new();
        out.extend(0x07564429u32.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        let table_at = 16 + body_all.len();
        out.extend((table_at as u64).to_le_bytes());
        out.extend(body_all);
        out.extend((strings.len() as u32).to_le_bytes());
        for s in strings {
            out.extend(s.as_bytes());
            out.push(0);
        }
        out
    }

    #[test]
    fn reads_types() {
        let b = build(&[(10, "Game", "Ten"), (20, "Tool", "Twenty"), (30, "game", "Thirty")]);
        let m = read(&b, &[10, 20].into_iter().collect());
        assert_eq!(m.len(), 2);
        assert_eq!(m[&10], AppInfo { kind: "game".into(), name: "Ten".into() });
        assert_eq!(m[&20].kind, "tool");
    }
}
