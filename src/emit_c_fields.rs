//! Group numeric [[Get]]s of one SSA value in a hot block, optionally
//! continuing down one arm of a branch. Only a short, effect-free prefix
//! is copied. The original LIR and its exception edges remain the fallback.
use super::*;
use crate::lir_opt::OOp;
use rustc_hash::{FxHashMap, FxHashSet};

pub(crate) fn group_fields_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("TSN_V2_GROUP_FIELDS").is_ok_and(|v| v == "0"))
}

#[derive(Default)]
pub(super) struct Groups {
    pub before: FxHashMap<LVal, String>,
    pub after: FxHashSet<LVal>,
}

const MAX_INSTS: usize = 32;
const MAX_READS: usize = 6;
const MAX_GROUPS: usize = 4;

// A nonthrowing instruction can still write. Allow only local computations
// and layout-proven own slot reads. In particular no generic coercions,
// getters, calls, stores (even through other operands), or allocations.
fn inert(i: &LInst) -> bool {
    matches!(i.op,
        LOp::ConstF64(_) | LOp::ConstBool(_) | LOp::ConstUndef | LOp::ConstNull
        | LOp::F64Bin(..) | LOp::F64Cmp(..) | LOp::F64Neg(_) | LOp::BoolNot(_)
        | LOp::BoxF64(_) | LOp::BoxBool(_) | LOp::BoolToF64(_)
        | LOp::Opt(OOp::ConstI32(_) | OOp::Unbox(..) | OOp::Conv(..)
            | OOp::IntBin(..) | OOp::IntCmp(..) | OOp::BitBin(..)
            | OOp::InstGet { proven: true, .. } | OOp::LoadSlot(..)))
}

// Return the end of the last numeric read and whether it is safe to
// continue past this block. Only accept reads the solver already unboxes.
fn scan(xs: &[LInst], obj: LVal, keys: &mut Vec<u32>, limit: usize) -> (usize, bool) {
    let (mut j, mut end) = (0, 0);
    while j < xs.len() {
        if j >= limit || keys.len() == MAX_READS {
            return (end, false);
        }
        let i = &xs[j];
        if let LOp::Opt(OOp::GetM(_, recv, key)) = i.op {
            if recv != obj || j + 2 > limit || !xs.get(j + 1).is_some_and(|u|
                matches!(u.op, LOp::Opt(OOp::Unbox(LTy::F64 | LTy::I32 | LTy::I64, v)) if v == i.dst))
            {
                return (end, false);
            }
            keys.push(key);
            j += 2;
            end = j;
        } else if inert(i) {
            j += 1;
        } else {
            return (end, false);
        }
    }
    (end, true)
}

pub(super) fn plan(f: &LFunc, fr: &emit_gc::Frame, strs: &Strings, cold: &cold::Cold,
                   fl: &fast::Plan, sw: &switch::Switches) -> Groups {
    let mut groups = Groups::default();
    let mut used = FxHashSet::default();
    for (bi, b) in f.blocks.iter().enumerate() {
        if !cold.hot(bi) { continue; }
        for (j, i) in b.insts.iter().enumerate() {
            if groups.before.len() >= MAX_GROUPS { return groups; }
            let LOp::Opt(OOp::GetM(_, obj, _)) = i.op else { continue };
            if used.contains(&i.dst) || fl.side(&mut String::new(), bi, j) { continue; }
            let mut keys = Vec::new();
            let xs = &b.insts[j..];
            let (end, through) = scan(xs, obj, &mut keys, MAX_INSTS);
            if end == 0 { continue; }
            let mut first = &xs[..end];
            let mut tail: &[LInst] = &[];
            let mut exit = String::new();
            // The chosen arm starts with another load. Emit the real branch
            // before reading it. Neither successor needs a parallel copy.
            if through && !sw.has(bi as u32)
                && let LTerm::Branch(cond, t, ta, e, ea) = &b.term
                && ta.is_empty() && ea.is_empty() && t != e
            {
                for (to, other, neg) in [(*t, *e, "!"), (*e, *t, "")] {
                    let bb = &f.blocks[to as usize];
                    if to as usize <= bi || !cold.hot(to as usize) || !bb.params.is_empty()
                        || !matches!(bb.insts.first().map(|x| &x.op), Some(LOp::Opt(OOp::GetM(_, r, _))) if *r == obj)
                    {
                        continue;
                    }
                    let (n, _) = scan(&bb.insts, obj, &mut keys, MAX_INSTS - xs.len());
                    if n > 0 {
                        first = xs;
                        tail = &bb.insts[..n];
                        exit = format!("    if ({neg}{}) goto {};\n", fr.v(*cond), fl.lab(other));
                        break;
                    }
                }
            }
            if keys.len() < 3 || keys.iter().all(|k| *k == keys[0])
                || first.iter().chain(tail).any(|x| used.contains(&x.dst))
            {
                continue;
            }

            let mut out = String::new();
            let miss = format!("gf_miss{}", i.dst);
            guard(&mut out, fr.v(obj), &keys, strs, &miss);
            let mut index = 0;
            for (branch, part) in [("", first), (exit.as_str(), tail)] {
                out.push_str(branch);
                for x in part {
                    used.insert(x.dst);
                    if matches!(x.op, LOp::Opt(OOp::GetM(..))) {
                        let lhs = fr.v(x.dst);
                        let _ = writeln!(out, "    {lhs} = obj_->s[row_->slot[{index}]];");
                        // A layout only identifies slots. Values can change
                        // without a transition. A miss can replay the prefix
                        // because no observable action has taken place.
                        let _ = writeln!(out, "    if (__builtin_expect(!tsn2_isnum({lhs}), 0)) goto {miss};");
                        index += 1;
                    } else {
                        inst_c(&mut out, f, fr, strs, x, true, false);
                    }
                }
            }
            let last = tail.last().or_else(|| first.last()).unwrap().dst;
            let _ = writeln!(out, "    goto gf_done{last};\n  }}\n{miss}:;");
            groups.before.insert(i.dst, out);
            groups.after.insert(last);
        }
    }
    groups
}

// Each entry caches only immutable class metadata and inline slot numbers.
// Check a new layout without doing [[Get]], even for keys beyond a branch.
// Never cache a dictionary (changes in place), an overflow slot, an
// accessor, a watched binding, or a pointer to a JS value. The same guard
// works for plain and kinded instances and when the constructor is in a
// different translation unit.
fn guard(out: &mut String, obj: &str, keys: &[u32], strs: &Strings, miss: &str) {
    let n = keys.len();
    let names = keys.iter().map(|k| kname(&strs.list[*k as usize])).collect::<Vec<_>>().join(", ");
    let _ = writeln!(out, r#"  if (__builtin_expect(!tsn2_pend && tsn2_isobj({obj}), 1)) {{ /* tsn2_group_fields */
    typedef struct {{ const TsnHC2 *hc; uint32_t slot[{n}]; }} Row_;
    static Row_ rows_[2] TSN2_ICSEC;
    TsnObj2 *obj_ = tsn2_o({obj});
    const TsnHC2 *h_ = obj_->hc;
    if (!h_) goto {miss};
    Row_ *row_ = &rows_[0];
    if (__builtin_expect(h_ != row_->hc, 0)) {{
      row_ = &rows_[1];
      if (h_ != row_->hc) {{
        if (row_->hc || h_->kind != TSN2_K_PLAIN || (h_->oflags & TSN2_HC_DICT) || h_->nkeys > h_->cap) goto {miss};
        if (!rows_[0].hc) row_ = &rows_[0];
        const TsnStr2 *keys_[] = {{{names}}};
        for (unsigned j_ = 0; j_ < {n}; ++j_) {{
          int pos_ = tsn2_hc_find(h_, keys_[j_]);
          if (pos_ < 0 || (tsn2_hc_attr(h_, (uint32_t)pos_) & (TSN2_A_ACC | TSN2_A_WATCH))) goto {miss};
          row_->slot[j_] = (uint32_t)pos_;
        }}
        row_->hc = h_;
      }}
    }}"#);
}
