//! Steam's binary appinfo.vdf (appcache\appinfo.vdf): only the `common.type` and `common.name` of the installed
//! apps are read, to tell games from tools and redistributables. Versions 0x27 to 0x29 (0x29 has a string table).

use std::collections::{HashMap, HashSet};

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
                if let Some(items) = r.obj(&mut kv, 0) {
                    if let Some(Val::Obj(common)) = find(&items, "common") {
                        let s = |k| match find(common, k) {
                            Some(Val::Str(v)) => v.clone(),
                            _ => String::new(),
                        };
                        out.insert(app, AppInfo { kind: s("type").to_lowercase(), name: s("name") });
                    }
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
