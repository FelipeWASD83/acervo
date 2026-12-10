//! Valve's text KeyValues format (libraryfolders.vdf, appmanifest_*.acf, localconfig.vdf, loginusers.vdf).

#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Child by key, case-insensitive (Valve is not consistent: "LastPlayed" and "lastplayed" both exist).
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    pub fn path(&self, keys: &[&str]) -> Option<&Vdf> {
        keys.iter().try_fold(self, |node, k| node.get(k))
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Vdf::str)
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get_str(key).and_then(|s| s.trim().parse().ok())
    }

    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

enum Tok {
    Text(String),
    Open,
    Close,
}

fn tokens(src: &str) -> Vec<Tok> {
    let b: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c == '{' {
            out.push(Tok::Open);
            i += 1;
        } else if c == '}' {
            out.push(Tok::Close);
            i += 1;
        } else if c == '"' {
            i += 1;
            let mut s = String::new();
            while i < b.len() && b[i] != '"' {
                if b[i] == '\\' && i + 1 < b.len() {
                    i += 1;
                    s.push(match b[i] {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                } else {
                    s.push(b[i]);
                }
                i += 1;
            }
            i += 1;
            out.push(Tok::Text(s));
        } else if c == '[' {
            // platform conditional like [$WIN32]: ignored
            while i < b.len() && b[i] != ']' {
                i += 1;
            }
            i += 1;
        } else {
            let mut s = String::new();
            while i < b.len() && !b[i].is_whitespace() && !matches!(b[i], '{' | '}' | '"') {
                s.push(b[i]);
                i += 1;
            }
            out.push(Tok::Text(s));
        }
    }
    out
}

/// Parses a whole file into an object holding its top-level keys.
pub fn parse(src: &str) -> Vdf {
    let toks = tokens(src);
    let mut pos = 0;
    parse_obj(&toks, &mut pos, false)
}

fn parse_obj(t: &[Tok], pos: &mut usize, nested: bool) -> Vdf {
    let mut items = Vec::new();
    while *pos < t.len() {
        match &t[*pos] {
            Tok::Close => {
                *pos += 1;
                if nested {
                    break;
                }
            }
            Tok::Open => {
                // stray brace: read and drop the block
                *pos += 1;
                parse_obj(t, pos, true);
            }
            Tok::Text(key) => {
                let key = key.clone();
                *pos += 1;
                match t.get(*pos) {
                    Some(Tok::Open) => {
                        *pos += 1;
                        items.push((key, parse_obj(t, pos, true)));
                    }
                    Some(Tok::Text(v)) => {
                        items.push((key, Vdf::Str(v.clone())));
                        *pos += 1;
                    }
                    _ => {}
                }
            }
        }
    }
    Vdf::Obj(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested() {
        let v = parse(
            r#""AppState"
            {
                "appid"     "123"
                "name"      "A \"quoted\" Game"
                "InstalledDepots" { "1" { "size" "8" } }
                // comment
                "LastPlayed" "1700000000" [$WIN32]
            }"#,
        );
        let app = v.get("appstate").unwrap();
        assert_eq!(app.get_i64("APPID"), Some(123));
        assert_eq!(app.get_str("name"), Some("A \"quoted\" Game"));
        assert_eq!(app.path(&["InstalledDepots", "1", "size"]).and_then(Vdf::str), Some("8"));
        assert_eq!(app.get_i64("lastplayed"), Some(1700000000));
    }
}
