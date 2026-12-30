//! Optional measured site heat for split C. Choose a small set of stable
//! PIC probes, including in callbacks outside statically visible loops.
//! The profile is never a type, purity or signature proof.
use super::*;
use crate::lir_opt::OOp;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Pick { kind: u8, target: u64 }

enum Mode {
    Train,
    Use(FxHashMap<u64, Pick>),
}

// One program per process, as for the other emission options.
static MODE: OnceLock<Mode> = OnceLock::new();
const LIMIT: usize = 256;

fn parse(text: &str, targets: &FxHashSet<u64>) -> Result<FxHashMap<u64, Pick>, String> {
    let mut lines = text.lines();
    if lines.next() != Some("tsn-dispatch-v1") {
        return Err("expected tsn-dispatch-v1 header".into());
    }
    let mut ranked = Vec::new();
    for (i, row) in lines.enumerate() {
        let bad = || format!("invalid dispatch profile row {}", i + 2);
        let mut cols = row.split_ascii_whitespace();
        let id = u64::from_str_radix(cols.next().ok_or_else(bad)?, 16).map_err(|_| bad())?;
        let n: u64 = cols.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let votes: u64 = cols.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let kind: u8 = cols.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let target = u64::from_str_radix(cols.next().ok_or_else(bad)?, 16).map_err(|_| bad())?;
        if cols.next().is_some() || votes > n || kind > 4 || n == 0 {
            return Err(bad());
        }
        if n >= 1024 && votes >= n - n / 10 && kind != 0
            && (kind != 4 || target != 0) && (target == 0 || targets.contains(&target))
        {
            ranked.push((votes, id, kind, target));
        }
    }
    ranked.sort_unstable_by(|a, b| b.cmp(a));
    let mut out = FxHashMap::default();
    for (_, id, kind, target) in ranked {
        // Fast-loop copies can record the same instruction more than once.
        out.entry(id).or_insert(Pick { kind, target });
        if out.len() == LIMIT { break; }
    }
    Ok(out)
}

pub(crate) fn install(funcs: &[crate::mir::Func]) -> Result<(), String> {
    let Some(path) = std::env::var_os("TSN_V2_DISPATCH").filter(|s| !s.is_empty()) else { return Ok(()) };
    if std::env::var_os("TSN_V2_SPLIT").is_none_or(|d| d.is_empty()) {
        return Err("TSN_V2_DISPATCH requires TSN_V2_SPLIT".into());
    }
    #[cfg(feature = "forge")]
    if super::forge::on() {
        return Err("TSN_V2_DISPATCH requires the C backend".into());
    }
    let mode = if path == "generate" {
        Mode::Train
    } else {
        let targets = funcs.iter().filter(|f| !f.is_init).map(|f| f.id.0).collect();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read dispatch profile {path:?}: {e}"))?;
        Mode::Use(parse(&text, &targets)?)
    };
    MODE.set(mode).map_err(|_| "dispatch profile already installed".to_string())
}

pub(crate) fn enabled() -> bool { MODE.get().is_some() }

pub(crate) fn training() -> bool { matches!(MODE.get(), Some(Mode::Train)) }

pub(super) fn header(o: &mut String) {
    if !enabled() { return; }
    if training() { o.push_str("#define TSN2_DP_TRAIN 1\n"); }
    o.push_str("#include \"tsn2_dispatch.h\"\n");
}

pub(super) fn entries(o: &mut String, units: &[&Unit], used: &FxHashSet<u64>) {
    if !training() { return; }
    let mut table = String::new();
    for u in units.iter().filter(|u| used.contains(&u.id.0)) {
        let e = ename(u.id);
        let _ = writeln!(o, "TsnV {e}(TsnFn2 *, TsnV, int, const TsnV *);");
        let _ = writeln!(table, "  {{ {e}, 0x{:016x}ULL }},", u.id.0);
    }
    let _ = writeln!(o, "const TsnDpEntry2 tsn2_dp_entries[] = {{\n{table}  {{ NULL, 0 }}\n}};");
}

/// Only plain PIC operations. Keep specialized builtins and result-unused
/// variants intact. The original expression (including cold outlining) is
/// the fallback. The receiver and arguments here are already SSA values.
pub(super) fn expr(f: &LFunc, fr: &emit_gc::Frame, strs: &Strings, i: &LInst, e: &str) -> Option<String> {
    let mode = MODE.get()?;
    let LOp::Opt(op) = &i.op else { return None };
    let (tag, n, recv, key, loaded, args) = match op {
        OOp::GetM(n, r, k) | OOp::LoadM(n, r, k, _) if e.starts_with("tsn2p_getm(") || e.starts_with("tsn2p_getmp(") || e.starts_with("tsn2p_loadm(") =>
            (0u8, Some(*n), r, k, None, None),
        OOp::CallM(n, r, k, a) if e.starts_with("tsn2p_callm(") => (1, Some(*n), r, k, None, Some(a)),
        OOp::CallMF(m, r, k, a) if e.starts_with("tsn2p_callmf(") => (2, None, r, k, Some(*m), Some(a)),
        _ => return None,
    };
    let id = crate::driver::Fnv::new().field(&f.id.0.to_le_bytes()).field(&i.dst.to_le_bytes())
        .field(&i.src.to_le_bytes()).field(&[tag]).field(strs.list[*key as usize].as_bytes()).fold64();
    let obj = fr.v(*recv);
    let pic = || n.map(|n| format!("pic{}", site(f, n))).unwrap_or_else(|| "NULL".into());
    let Mode::Use(picks) = mode else {
        let m = loaded.map(|x| fr.v(x)).unwrap_or("TSN2_UNDEF");
        return Some(format!("({{ static TsnDp2 dp_; tsn2_dp_observe(&dp_, 0x{id:016x}ULL, {obj}, {}, {tag}, {m}); {e}; }})", pic()));
    };
    let &Pick { kind, target } = picks.get(&id)?;
    if (kind == 4) != loaded.is_some() || (target != 0) != args.is_some() { return None; }
    if std::env::var("TSN_V2_STATS").as_deref() == Ok("dispatch") {
        let loc = f.locs.iter().find(|l| l.off == i.src).map(|l| format!("{}:{}:{}", l.url, l.line, l.col)).unwrap_or_default();
        eprintln!("v2 dispatch: {id:016x} {loc} {:?} kind={kind} target={target:016x}", strs.list[*key as usize]);
    }
    let p = pic();
    let probe = format!("tsn2_dp_read({obj}, {p}, {kind}, &v_)");
    let Some(args) = args else {
        return Some(format!("({{ TsnV v_; __builtin_expect({probe}, 1) ? v_ : {e}; }})"));
    };
    let argv = if args.is_empty() { "NULL".into() } else {
        format!("(const TsnV[]){{{}}}", args.iter().map(|&x| fr.v(x)).collect::<Vec<_>>().join(", "))
    };
    let (init, test, raised) = match loaded {
        Some(m) => (format!(" = {}", fr.v(m)), "!tsn2_pend".into(), String::new()),
        None => (String::new(), probe, format!("TSN2_RAISED_AT(&{p});")),
    };
    // Use the generic entry and actual closure, just like tsn2p_callm_any.
    // On a miss no user code has run, and no getter has been invoked.
    let entry = ename(DeclId(target));
    Some(format!(
        "({{ /* tsn2_dp_call */ TsnV v_{init}, r_; if (__builtin_expect({test} && tsn2p_isfnc(v_, {entry}), 1)) {{ \
         r_ = {entry}((TsnFn2 *)tsn2_o(v_), {obj}, {}, {argv}); {raised} }} else r_ = {e}; r_; }})",
        args.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_concentrated_live_sites() {
        let data = "tsn-dispatch-v1\n1 1024 922 1 0\n2 1024 921 2 0\n3 1023 1023 1 0\n4 4000 3999 3 ff\n5 1024 999 4 ab\n";
        let picked = parse(data, &[0xab].into_iter().collect()).unwrap();
        assert_eq!(picked.len(), 2);
        assert_eq!(picked[&1], Pick { kind: 1, target: 0 });
        assert_eq!(picked[&5], Pick { kind: 4, target: 0xab });
    }
    #[test]
    fn rejects_bad_profiles_and_limits_growth() {
        let mut data = "tsn-dispatch-v1\n".to_string();
        let live = FxHashSet::default();
        for row in ["1 1 2 1 0", "1 1 1 5 0", "1 4", "1 1 1 2 0 x"] {
            assert!(parse(&format!("{data}{row}"), &live).is_err());
        }
        assert!(parse("wrong header", &live).is_err());
        for i in 1..=LIMIT + 1 {
            let _ = writeln!(data, "{i:x} 2000 {} 1 0", 1800 + i / 2);
        }
        let picks = parse(&data, &live).unwrap();
        assert_eq!(picks.len(), LIMIT);
        assert!(!picks.contains_key(&1));
    }
}
