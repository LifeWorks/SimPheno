//! Test inputs and harness pieces the Rust tests used to get from Python
//! scripts (Phase 12: `cargo test` without Python):
//!
//! - [`kasa_models_integration`] / [`kasa_models_examples`]: the model
//!   sets of `dev/oracle/kasa_models.py`;
//! - [`dv4_ladder`]: the model of `dev/oracle/dv4_ladder.py`;
//! - [`shlex_split`], [`normpath`]: Python's `shlex.split` (POSIX) and
//!   `os.path.normpath`, as those scripts use them;
//! - [`ocaml_argv`], [`ocaml_undo`], [`Accept`]: the parts of
//!   `dev/oracle/known_diffs.py` the golden replays of `integration_tier_a`
//!   and `oracle_reachability` need.
//!
//! Each function names the Python it reproduces; a change there must be
//! made here too (the live gates still run the Python).

use std::path::{Path, PathBuf};

/// `shlex.split(s)` (POSIX mode, no comments); `None` where Python raises
/// `ValueError` (no closing quotation, no escaped character).
pub fn shlex_split(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut tok = String::new();
    let mut in_tok = false;
    let mut quoted = false;
    let mut chars = s.chars().peekable();
    let ws = |c: char| matches!(c, ' ' | '\t' | '\r' | '\n');
    while let Some(c) = chars.next() {
        if ws(c) {
            if in_tok {
                out.push(std::mem::take(&mut tok));
                in_tok = false;
                quoted = false;
            }
            continue;
        }
        in_tok = true;
        match c {
            '\\' => tok.push(chars.next()?),
            '\'' => {
                quoted = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        x => tok.push(x),
                    }
                }
            }
            '"' => {
                quoted = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => {
                            let n = chars.next()?;
                            if n != '\\' && n != '"' {
                                tok.push('\\');
                            }
                            tok.push(n);
                        }
                        x => tok.push(x),
                    }
                }
            }
            x => tok.push(x),
        }
    }
    let _ = quoted;
    if in_tok {
        out.push(tok);
    }
    Some(out)
}

/// `os.path.normpath` of an absolute or relative POSIX path.
pub fn normpath(p: &str) -> String {
    if p.is_empty() {
        return ".".into();
    }
    let initial = if p.starts_with("//") && !p.starts_with("///") {
        2
    } else if p.starts_with('/') {
        1
    } else {
        0
    };
    let mut comps: Vec<&str> = Vec::new();
    for c in p.split('/') {
        if c.is_empty() || c == "." {
            continue;
        }
        if c != ".." || (initial == 0 && comps.is_empty()) || comps.last() == Some(&"..") {
            comps.push(c);
        } else if !comps.is_empty() {
            comps.pop();
        }
    }
    let s = "/".repeat(initial) + &comps.join("/");
    if s.is_empty() {
        ".".into()
    } else {
        s
    }
}

/// `os.path.join(d, t)` then [`normpath`].
fn join_norm(d: &Path, t: &str) -> String {
    if t.starts_with('/') {
        normpath(t)
    } else {
        normpath(&format!("{}/{t}", d.to_string_lossy()))
    }
}

fn sorted_dirs(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = match std::fs::read_dir(d) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| e.path())
            .collect(),
        Err(_) => Vec::new(),
    };
    v.sort();
    v
}

/// The lines of a text file as Python's `open(f, errors="replace")`
/// iterates them (universal newlines).
pub fn text_lines(path: &Path) -> Vec<String> {
    let b = std::fs::read(path).unwrap_or_default();
    let s = String::from_utf8_lossy(&b).replace("\r\n", "\n").replace('\r', "\n");
    s.split_inclusive('\n').map(str::to_string).collect()
}

/// `\b` after a match ending at byte `end` of `s`.
fn word_boundary_after(s: &str, end: usize) -> bool {
    s[end..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
}

/// `kasa_models.py integration`: every `"${KAPPABIN}"KaSa|KaSim|KaDE`
/// command of `tests/integration/*/*/README` whose `.ka` files exist:
/// `(syntax, files)` (absolute, normalized), first occurrence of each.
pub fn kasa_models_integration(repo: &Path) -> Vec<(String, Vec<String>)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut readmes = Vec::new();
    for kind in sorted_dirs(&repo.join("tests/integration")) {
        for test in sorted_dirs(&kind) {
            let r = test.join("README");
            if r.is_file() {
                readmes.push(r);
            }
        }
    }
    // Python's sorted(glob(...)): by the path string ('-' < '/'), not by components
    readmes.sort_by(|a, b| a.as_os_str().as_encoded_bytes().cmp(b.as_os_str().as_encoded_bytes()));
    for readme in readmes {
        let d = readme.parent().map(Path::to_path_buf).unwrap_or_default();
        for line in text_lines(&readme) {
            let hit = ["KaSa", "KaSim", "KaDE"].iter().any(|t| {
                let pat = format!("\"${{KAPPABIN}}\"{t}");
                line.match_indices(&pat).any(|(i, m)| word_boundary_after(&line, i + m.len()))
            });
            if !hit {
                continue;
            }
            let cmd = line.split("||").next().unwrap_or("").trim();
            let Some(toks) = shlex_split(cmd) else { continue };
            let files: Vec<String> =
                toks.iter().skip(1).filter(|t| t.ends_with(".ka")).map(|t| join_norm(&d, t)).collect();
            if files.is_empty() || !files.iter().all(|f| Path::new(f).is_file()) {
                continue;
            }
            let mut syn = "4".to_string();
            for (i, t) in toks.iter().enumerate() {
                if t == "-syntax" {
                    if let Some(n) = toks.get(i + 1) {
                        syn = n.trim_start_matches(['V', 'v']).to_string();
                    }
                }
            }
            if seen.insert((syn.clone(), files.clone())) {
                out.push((syn, files));
            }
        }
    }
    out
}

/// `kasa_models.py examples`: `examples/**/*.ka`, syntax 4, sorted.
pub fn kasa_models_examples(repo: &Path) -> Vec<(String, Vec<String>)> {
    fn walk(d: &Path, out: &mut Vec<String>) {
        for p in sorted_dirs(d) {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "ka") {
                out.push(p.to_string_lossy().to_string());
            }
        }
    }
    let mut v = Vec::new();
    walk(&repo.join("examples"), &mut v);
    v.sort();
    v.into_iter().map(|f| ("4".to_string(), vec![f])).collect()
}

/// `dv4_ladder.py A NB`: a big_1-style double-stranded DNA species of `a`
/// agents (syntax 3) in one `%init`, with `nb` extra `B(x)` agents bound
/// to the `pol` site of the last `nb` DNA agents (Phase 8d DV-4 models).
pub fn dv4_ladder(a: usize, nb: usize) -> String {
    const S: &str = "pol, lig, dnm, dg, meth~false, base_state~OK, xrc, ape";
    let p = a / 2;
    let odd = a % 2;
    let n1 = p + odd;
    let mut b = 0;
    let mut next = || {
        b += 1;
        b
    };
    let mut pair = std::collections::HashMap::new();
    let mut s1 = std::collections::HashMap::new();
    let mut s2 = std::collections::HashMap::new();
    let mut ags: Vec<String> = Vec::new();
    for k in 0..n1 {
        if k < p {
            pair.insert(k, next());
        }
        if k + 1 < n1 {
            s1.insert(k, next());
        }
        if k + 1 < p {
            s2.insert(k, next());
        }
        let e3 = format!("e3~lig{}", if k > 0 { format!("!{}", s1[&(k - 1)]) } else { String::new() });
        let e5 = format!("e5~lig{}", if k + 1 < n1 { format!("!{}", s1[&k]) } else { String::new() });
        let base = format!("base~G{}", if k < p { format!("!{}", pair[&k]) } else { String::new() });
        ags.push(format!("DNA({S}, {e3}, {base}, init~G, {e5})"));
        if k < p {
            let f5 = format!("e5~lig{}", if k > 0 { format!("!{}", s2[&(k - 1)]) } else { String::new() });
            let f3 = format!("e3~lig{}", if k + 1 < p { format!("!{}", s2[&k]) } else { String::new() });
            ags.push(format!("DNA({S}, {f5}, base~C!{}, init~C, {f3})", pair[&k]));
        }
    }
    let n0 = ags.len();
    for j in 0..nb {
        let k = n0 - 1 - j;
        let bb = next();
        ags[k] = ags[k].replacen("DNA(pol,", &format!("DNA(pol!{bb},"), 1);
        ags.push(format!("B(x!{bb})"));
    }
    format!("%init: 1 {}\n", ags.join(", \\\n\t"))
}

fn known_diffs_dir(repo: &Path) -> PathBuf {
    match std::env::var("KNOWN_DIFFS_DIR") {
        Ok(d) => PathBuf::from(d),
        Err(_) => repo.join("dev/oracle/known_diffs"),
    }
}

fn known_diffs_off() -> bool {
    std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0")
}

/// The registry entries `UB-n.json` with status "fixed" (known_diffs.py
/// `load` order: by name length, then name).
fn registry(repo: &Path) -> Vec<(String, serde_json::Value)> {
    if known_diffs_off() {
        return Vec::new();
    }
    let dir = known_diffs_dir(repo);
    let mut names: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect(),
        Err(_) => return Vec::new(),
    };
    names.retain(|f| {
        f.strip_prefix("UB-")
            .and_then(|r| r.strip_suffix(".json"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    });
    names.sort_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
    let mut out = Vec::new();
    for f in names {
        let Ok(text) = std::fs::read_to_string(dir.join(&f)) else { continue };
        let Ok(d) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        if d.get("status").and_then(|s| s.as_str()).unwrap_or("fixed") != "fixed" {
            continue;
        }
        let ub = f.trim_end_matches(".json").to_string();
        out.push((ub, d));
    }
    out
}

/// `known_diffs.ocaml_argv(args)`: the registry's `ocaml_argv_subst`
/// (`[FLAG, FROM, TO]`: `FLAG FROM` fixed = `FLAG TO` unpatched).
pub fn ocaml_argv(repo: &Path, args: &[String]) -> Vec<String> {
    let mut subst: Vec<(String, String, String)> = Vec::new();
    let mut entries = registry(repo);
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, d) in entries {
        if let Some(l) = d.get("ocaml_argv_subst").and_then(|v| v.as_array()) {
            for t in l {
                if let Some(t) = t.as_array() {
                    let s = |i: usize| t.get(i).and_then(|x| x.as_str()).unwrap_or("").to_string();
                    subst.push((s(0), s(1), s(2)));
                }
            }
        }
    }
    let mut out = args.to_vec();
    for i in 1..out.len() {
        for (flag, frm, to) in &subst {
            if out[i - 1] == *flag && out[i] == *frm {
                out[i] = to.clone();
            }
        }
    }
    out
}

/// `known_diffs.ocaml_undo(args)`: byte replacements mapping the OCaml
/// outputs of a run with `ocaml_argv(args)` back to `args`.
pub fn ocaml_undo(repo: &Path, args: &[String]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let oargs = ocaml_argv(repo, args);
    if oargs == args {
        return Vec::new();
    }
    let mut pairs = vec![(oargs.join(" ").into_bytes(), args.join(" ").into_bytes())];
    for (a, b) in oargs.iter().zip(args.iter()) {
        if a != b {
            pairs.push((format!("(default: {a})").into_bytes(), format!("(default: {b})").into_bytes()));
        }
    }
    pairs
}

/// `known_diffs.undo_bytes`.
pub fn undo_bytes(pairs: &[(Vec<u8>, Vec<u8>)], b: &[u8]) -> Vec<u8> {
    let mut b = b.to_vec();
    for (x, y) in pairs {
        b = crate::golden::replace_bytes(&b, x, y);
    }
    b
}

/// Python's `fnmatch.fnmatchcase` for `*` and `?` patterns.
fn fnmatch(s: &str, p: &str) -> bool {
    fn go(s: &[u8], p: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(b'*') => (0..=s.len()).any(|i| go(&s[i..], &p[1..])),
            Some(b'?') => !s.is_empty() && go(&s[1..], &p[1..]),
            Some(&c) => s.first() == Some(&c) && go(&s[1..], &p[1..]),
        }
    }
    go(s.as_bytes(), p.as_bytes())
}

/// A regular expression made of literals and `.` only (`None` otherwise):
/// the subset the replays evaluate.
fn simple_regex(r: &str) -> Option<Vec<Option<u8>>> {
    let mut v = Vec::new();
    for c in r.bytes() {
        match c {
            b'.' => v.push(None),
            b'\\' | b'*' | b'+' | b'?' | b'[' | b']' | b'(' | b')' | b'{' | b'}' | b'|' | b'^' | b'$' => {
                return None
            }
            c => v.push(Some(c)),
        }
    }
    Some(v)
}

fn simple_search(re: &[Option<u8>], b: &[u8]) -> bool {
    if re.is_empty() {
        return true;
    }
    b.windows(re.len()).any(|w| w.iter().zip(re).all(|(c, r)| r.is_none_or(|r| *c == r)))
}

/// The `accept` rules of the registry for one gate whose conditions are
/// `when_ocaml_run` / `unless_rust_run` patterns of literals and `.` (the
/// DV-3/DV-4 stack-overflow acceptances). A rule with other conditions
/// (hooks, other patterns) is not evaluated: the replay is then stricter
/// than the live gate (reported by [`Accept::unevaluated`]).
pub struct Accept {
    rules: Vec<AcceptRule>,
    pub unevaluated: Vec<String>,
}

struct AcceptRule {
    ub: String,
    cases: Vec<String>,
    artifacts: Vec<String>,
    when_ocaml_run: Vec<Vec<Option<u8>>>,
    unless_rust_run: Vec<Vec<Option<u8>>>,
}

impl Accept {
    pub fn load(repo: &Path, gate: &str) -> Accept {
        let mut rules = Vec::new();
        let mut unevaluated = Vec::new();
        for (ub, d) in registry(repo) {
            let Some(rs) = d.get("rules").and_then(|r| r.as_array()) else { continue };
            for rd in rs {
                let strs = |k: &str| -> Vec<String> {
                    rd.get(k)
                        .and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                        .unwrap_or_default()
                };
                if !strs("gates").iter().any(|g| fnmatch(gate, g)) {
                    continue;
                }
                let keys: Vec<&String> = rd.as_object().map(|o| o.keys().collect()).unwrap_or_default();
                let known = ["gates", "cases", "artifacts", "when_ocaml_run", "unless_rust_run", "expect"];
                let accept = rd.get("expect").and_then(|e| e.get("accept")).is_some();
                let w: Option<Vec<_>> = strs("when_ocaml_run").iter().map(|r| simple_regex(r)).collect();
                let u: Option<Vec<_>> = strs("unless_rust_run").iter().map(|r| simple_regex(r)).collect();
                match (accept && keys.iter().all(|k| known.contains(&k.as_str())), w, u) {
                    (true, Some(w), Some(u)) => rules.push(AcceptRule {
                        ub: ub.clone(),
                        cases: strs("cases"),
                        artifacts: strs("artifacts"),
                        when_ocaml_run: w,
                        unless_rust_run: u,
                    }),
                    _ => unevaluated.push(ub.clone()),
                }
            }
        }
        Accept { rules, unevaluated }
    }

    /// The UB id of the first rule that accepts a difference of `artifact`
    /// of `case`, given the runs' stdout+stderr (`ocaml_run`, `rust_run`).
    pub fn explain(&self, case: &str, artifact: &str, ocaml_run: &[u8], rust_run: &[u8]) -> Option<String> {
        self.rules
            .iter()
            .find(|r| {
                r.cases.iter().any(|c| fnmatch(case, c))
                    && r.artifacts.iter().any(|a| fnmatch(artifact, a))
                    && r.when_ocaml_run.iter().all(|re| simple_search(re, ocaml_run))
                    && !r.unless_rust_run.iter().any(|re| simple_search(re, rust_run))
            })
            .map(|r| r.ub.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shlex_and_normpath_as_python() {
        let s = |x: &str| shlex_split(x).map(|v| v.join("|"));
        assert_eq!(s(r#""${KAPPABIN}"KaSa ../a.ka -syntax 3"#).as_deref(), Some("${KAPPABIN}KaSa|../a.ka|-syntax|3"));
        assert_eq!(s(r#"a 'b c' "d\"e" f\ g "h\i""#).as_deref(), Some(r#"a|b c|d"e|f g|h\i"#));
        assert_eq!(s("x ''").as_deref(), Some("x|"));
        assert_eq!(s("x 'y"), None);
        assert_eq!(normpath("/a/b/../c/./d//e/"), "/a/c/d/e");
        assert_eq!(normpath("/../a"), "/a");
        assert_eq!(normpath("../a/.."), "..");
    }

    #[test]
    fn dv4_ladder_small() {
        assert_eq!(
            dv4_ladder(3, 1),
            "%init: 1 DNA(pol, lig, dnm, dg, meth~false, base_state~OK, xrc, ape, e3~lig, base~G!1, init~G, e5~lig!2), \\\n\
             \tDNA(pol, lig, dnm, dg, meth~false, base_state~OK, xrc, ape, e5~lig, base~C!1, init~C, e3~lig), \\\n\
             \tDNA(pol!3, lig, dnm, dg, meth~false, base_state~OK, xrc, ape, e3~lig!2, base~G, init~G, e5~lig), \\\n\
             \tB(x!3)\n"
        );
    }
}
