//! Version small traversal loops by the callback that was actually passed.
//!
//! The solved call graph is a shortlist, never a proof. Test the SSA argument once
//! *after* argument evaluation. A match permits inlining only the call of that
//! exact parameter inside this copy. In particular, never replace the function
//! object, repeat an array read or assume that a callback table stays unchanged.
//! On a miss keep the original call (including an empty traversal of a non-function).
use super::*;

const MAX_TARGETS: usize = 4;
const MAX_SITE: usize = 320;
const MAX_TOTAL: usize = 2048;

pub(super) struct Plans {
    targets: FxHashMap<u32, Vec<u32>>,
    remaining: usize,
}

// One call, in a cycle, through the unmodified parameter. A phi, cell load,
// property read or even a different parameter is not interchangeable with it.
fn parameter(f: &Func) -> Option<(u32, ValId)> {
    if f.rest || f.ncaptures != 0 || f.gk != GenKind::None || f.is_init || size(f) > MAX_CALLEE {
        return None;
    }
    let mut call = None;
    for i in f.blocks.iter().flat_map(|b| &b.insts) {
        match i.op {
            Op::Call(v, ..) if call.is_none() => call = Some((v, i.dst)),
            Op::Call(..) | Op::CallDirect(..) | Op::CallMethod(..) => return None,
            _ => {}
        }
    }
    let (v, dst) = call?;
    let Op::Param(n) = op_of(f, v)? else { return None };
    Site::in_cycle(f, dst).then_some((*n, dst))
}

impl Plans {
    pub(super) fn new(funcs: &[Func], fidx: &FxHashMap<DeclId, u32>, calls: &FxHashMap<DeclId, Vec<DeclId>>, edges: &mut [Vec<u32>]) -> Self {
        let mut targets = FxHashMap::default();
        if !std::env::var("TSN_V2_LOOP_CALLBACKS").is_ok_and(|v| v == "0") {
            for (fi, f) in funcs.iter().enumerate() {
                let Some(ids) = calls.get(&f.id) else { continue };
                if !(2..=MAX_TARGETS).contains(&ids.len()) || parameter(f).is_none() {
                    continue;
                }
                let ts: Vec<u32> = ids.iter().filter_map(|id| fidx.get(id).copied()).collect();
                if ts.len() == ids.len() && ts.iter().all(|&t| {
                    let cb = &funcs[t as usize];
                    cb.ncaptures == 0 && !cb.rest && cb.gk == GenKind::None
                        && matches!(cb.kind, FnKind::Normal | FnKind::Arrow)
                }) {
                    // Include potential copies in the inliner's recursion check.
                    edges[fi].extend_from_slice(&ts);
                    targets.insert(fi as u32, ts);
                }
            }
        }
        Self { targets, remaining: MAX_TOTAL }
    }

    pub(super) fn expand(&mut self, g: &mut Func, fi: u32, site: &Site, funcs: &[Func], scc: &[usize],
                         stats: &CallStats, preds: &Predictions, prov: &mut Prov) -> usize {
        let Some(targets) = self.targets.get(&site.callee) else { return 0 };
        let helper = &funcs[site.callee as usize];
        let Some((n, dst)) = parameter(helper) else { return 0 };
        if !site.in_loop(g) || site.higher_order(g) {
            return 0;
        }
        let Some((bi, k)) = g.blocks.iter().enumerate().find_map(|(b, block)| block.insts.iter().position(|i| i.dst == site.dst).map(|k| (b, k))) else { return 0 };
        let call = &g.blocks[bi].insts[k];
        // The slow call must not be re-specialized in a later inlining
        // round. Only CallDirect is excluded from all subsequent rounds.
        let Op::CallDirect(_, args) = &call.op else { return 0 };
        let Some(&arg) = args.get(n as usize) else { return 0 };
        if g.tys[arg as usize] != MTy::V {
            return 0;
        }

        let mut cost = 0;
        for &t in targets {
            let cb = &funcs[t as usize];
            let inner = Site { dst, callee: t, cells: None, guard: None };
            if scc[t as usize] == scc[site.callee as usize] || scc[t as usize] == scc[fi as usize]
                || !is_acyclic(cb) || !inlinable(cb, &inner, helper, stats) || skipped(&cb.name) || keeps_clone(cb, preds)
            {
                return 0;
            }
            cost += size(helper) + size(cb) + 8;
        }
        if cost > MAX_SITE || cost > self.remaining || size(g) + cost > MAX_CALLER {
            return 0;
        }
        self.remaining -= cost;

        // All branches, including the original slow call, join at the same
        // continuation. Reuse inline_site's argument, this, source, exception
        // and allocation-site remapping for both levels of each copy.
        let block = &mut g.blocks[bi];
        let rest = block.insts.split_off(k + 1);
        let mut slow = block.insts.pop().unwrap();
        let term = std::mem::replace(&mut block.term, Term::Unreachable);
        let cont = g.blocks.len() as BlockId;
        g.blocks.push(Block { params: vec![site.dst], insts: rest, term });
        let mut test = bi;
        for &t in targets {
            let cb = &funcs[t as usize];
            let raw = new_val(g, MTy::V);
            let ok = new_val(g, MTy::Bool);
            let fast = g.blocks.len() as BlockId;
            let next = fast + 1;
            let block = &mut g.blocks[test];
            block.insts.push(inst(raw, Op::Native(format!("{FNIS}{:016x}", cb.id.0), vec![arg]), u32::MAX));
            block.insts.push(inst(ok, Op::Truthy(raw), u32::MAX));
            block.term = Term::Branch(ok, fast, vec![], next, vec![]);
            let r = new_val(g, MTy::V);
            g.blocks.push(Block { params: vec![], insts: vec![Inst { dst: r, ..slow.clone() }], term: Term::Jump(cont, vec![r]) });
            g.blocks.push(Block { params: vec![], insts: vec![], term: Term::Unreachable });
            test = next as usize;
            let start = g.blocks.len();
            let outer = Site { dst: r, callee: site.callee, cells: None, guard: None };
            assert!(inline_site(g, &outer, helper, fi, prov));
            let copied = g.blocks[start..].iter().flat_map(|b| &b.insts)
                .find(|i| matches!(i.op, Op::Call(v, ..) if v == arg)).expect("the single call of the copied parameter");
            let inner = Site { dst: copied.dst, callee: t, cells: None, guard: None };
            assert!(inline_site(g, &inner, cb, fi, prov));
        }
        let r = new_val(g, MTy::V);
        if let Some(origin) = prov.origin(fi, site.dst) {
            prov.map.insert((fi, r), origin);
        }
        slow.dst = r;
        g.blocks[test].insts.push(slow);
        g.blocks[test].term = Term::Jump(cont, vec![r]);
        targets.len()
    }
}
