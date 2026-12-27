//! Bounded, pure numeric recurrences at direct call sites, before prediction.
//! No facts from a parameter's annotation or from other callers are needed.
//! The caller's rewritten MIR (including the arithmetic) keys its cached unit.
use super::hir::{BinOp, DeclId, FnKind, GenKind};
use super::inline::{inst, new_val};
use super::mir::{Block, BlockId, Const, Exc, Func, Inst, MTy, Op, Term, ValId};
use rustc_hash::FxHashMap;

const MAX_N: u32 = 96;
const MAX_LAG: u32 = 8;

#[derive(Clone, Copy, Debug)]
enum Step {
    Prior(u32),
    Combine(BinOp, usize, usize),
}

struct Plan {
    start: u32,
    width: u32,
    steps: Vec<Step>,
    result: usize,
    exact: Vec<i64>,
}

fn natural(op: &Op) -> Option<u32> {
    let Op::Const(Const::Num(x)) = *op else { return None };
    (!x.is_sign_negative() && x <= MAX_N as f64 && x.fract() == 0.).then_some(x as u32)
}

// Follow only empty forwarders. The budget also rejects cycles.
fn arm(f: &Func, mut b: BlockId) -> Option<(&[Inst], ValId)> {
    for _ in 0..f.blocks.len() {
        let block = f.blocks.get(b as usize)?;
        match &block.term {
            Term::Jump(t, args) if args.is_empty() && block.insts.is_empty() => b = *t,
            Term::Return(v) => return Some((&block.insts, *v)),
            _ => return None,
        }
    }
    None
}

fn prove(f: &Func) -> Option<Plan> {
    if f.nparams != 1 || f.ncaptures != 0 || f.rest || f.is_init || f.gk != GenKind::None
        || !matches!(f.kind, FnKind::Normal | FnKind::Arrow)
        || f.blocks.len() > 5 || f.tys.len() > 48 || f.blocks.iter().any(|b| !b.params.is_empty()
            || b.insts.iter().any(|i| matches!(i.exc, Exc::To(..))))
    {
        return None;
    }
    let entry = f.blocks.first()?;
    let [param, limit, cmp] = &entry.insts[..] else { return None };
    let Op::Param(0) = param.op else { return None };
    let Op::Bin(op, a, b) = cmp.op else { return None };
    let Term::Branch(c, t, yes, e, no) = &entry.term else { return None };
    if *c != cmp.dst || a != param.dst || b != limit.dst || !yes.is_empty() || !no.is_empty() {
        return None;
    }
    let bound = natural(&limit.op)?;
    // Only on the proven integer domain is !(n > bound) a lower base case.
    let (start, leaf, body) = match op {
        BinOp::Lt => (bound, t, e),
        BinOp::Le => (bound + 1, t, e),
        BinOp::Gt => (bound + 1, e, t),
        BinOp::Ge => (bound, e, t),
        _ => return None,
    };
    let ([], base) = arm(f, *leaf)? else { return None };
    if base != param.dst || !(1..=MAX_LAG).contains(&start) {
        return None;
    }
    // Check *every* executed instruction, even those not used by the return.
    // A numerical argument makes the comparison and each subtraction pure.
    // Positive lags <= start keep every child's argument in [0, n).
    let (body, ret) = arm(f, *body)?;
    let mut constants = FxHashMap::default();
    let mut offsets = FxHashMap::default();
    let mut results = FxHashMap::default();
    let mut steps = Vec::new();
    let mut width = 0;
    for i in body {
        let step = match &i.op {
            Op::Const(_) => {
                constants.insert(i.dst, natural(&i.op)?);
                continue;
            }
            Op::Bin(BinOp::Sub, v, k) if *v == param.dst => {
                let d = if *k == limit.dst { bound } else { *constants.get(k)? };
                if d == 0 || d > start { return None; }
                offsets.insert(i.dst, d);
                continue;
            }
            Op::CallDirect(d, args) if *d == f.id && args.len() == 1 => {
                let lag = *offsets.get(&args[0])?;
                width = width.max(lag);
                Step::Prior(lag)
            }
            Op::Bin(op @ (BinOp::Add | BinOp::Sub), l, r) =>
                Step::Combine(*op, *results.get(l)?, *results.get(r)?),
            _ => return None,
        };
        results.insert(i.dst, steps.len());
        steps.push(step);
    }
    if steps.iter().filter(|s| matches!(s, Step::Prior(_))).count() < 2 { return None; }
    let mut plan = Plan { start, width, steps, result: *results.get(&ret)?, exact: Vec::new() };
    plan.exact = plan.exact_prefix();
    Some(plan)
}

// Bound the value *after* its original evaluation. A Number mask forces a
// Number result or throws before the call, including with a BigInt operand.
// No evaluation (ToPrimitive, side effects, exception edges) is moved.
fn upper(defs: &[Option<&Op>], v: ValId, depth: u8) -> Option<u32> {
    let op = defs[v as usize]?;
    match *op {
        Op::Bin(BinOp::BitAnd, _, mask) => natural(defs[mask as usize]?),
        Op::Bin(BinOp::UShr, _, shift) => Some(u32::MAX >> (natural(defs[shift as usize]?)? & 31)),
        Op::Bin(BinOp::Add, x, y) if depth > 0 =>
            upper(defs, x, depth - 1)?.checked_add(upper(defs, y, depth - 1)?),
        _ => natural(op),
    }
}

impl Plan {
    // The same topological order serves both constant evaluation and MIR.
    // At i, prev[d-1] is f(i-d). Read the entire old window before shifting.
    fn next<T: Copy>(&self, prev: &[T], mut combine: impl FnMut(BinOp, T, T) -> T) -> T {
        let mut vals = Vec::with_capacity(self.steps.len());
        for step in &self.steps {
            vals.push(match *step {
                Step::Prior(d) => prev[d as usize - 1],
                Step::Combine(op, l, r) => combine(op, vals[l], vals[r]),
            });
        }
        vals[self.result]
    }

    // Certify every intermediate operation, not just the value returned.
    // Two safe integers always fit in i64 when added/subtracted. Keep only the
    // prefix where the entire expression is exact in binary64. These operations
    // on integers starting at +0 can never produce -0, infinity, or NaN.
    fn exact_prefix(&self) -> Vec<i64> {
        let mut table: Vec<_> = (0..i64::from(self.start)).collect();
        let mut prev: Vec<_> = table.iter().rev().take(self.width as usize).copied().collect();
        for _ in self.start..=MAX_N {
            let mut exact = true;
            let value = self.next(&prev, |op, x, y| {
                let v = match op {
                    BinOp::Add => x + y,
                    BinOp::Sub => x - y,
                    _ => unreachable!(),
                };
                exact &= v.abs() < (1_i64 << 53);
                if exact { v } else { 0 }
            });
            if !exact { break; }
            table.push(value);
            prev.rotate_right(1);
            prev[0] = value;
        }
        table
    }

    fn expand(&self, f: &mut Func, bi: usize, k: usize, arg: ValId) {
        let b = &mut f.blocks[bi];
        let tail = b.insts.split_off(k + 1);
        let call = b.insts.pop().unwrap();
        let term = std::mem::replace(&mut b.term, Term::Unreachable);
        let header = f.blocks.len() as BlockId;
        let exit = header + 1;
        let mut emit = |ops: &mut Vec<Inst>, op, ty| {
            let v = new_val(f, ty);
            ops.push(inst(v, op, call.src));
            v
        };
        let mut init = Vec::new();
        let mut seeds = Vec::new();
        for d in 0..=self.width {
            seeds.push(emit(&mut init, Op::Const(Const::Num((self.start - d) as f64)), MTy::F64));
        }
        let leaf = emit(&mut init, Op::Bin(BinOp::Lt, arg, seeds[0]), MTy::Bool);
        let one = emit(&mut init, Op::Const(Const::Num(1.)), MTy::F64);
        f.blocks[bi].insts.extend(init);
        f.blocks[bi].term = Term::Branch(leaf, exit, vec![arg], header, seeds);
        let params: Vec<_> = (0..=self.width).map(|_| new_val(f, MTy::F64)).collect();
        let mut ops = Vec::new();
        let mut emit = |op, ty| {
            let v = new_val(f, ty);
            ops.push(inst(v, op, call.src));
            v
        };
        let val = self.next(&params[1..], |op, a, b| emit(Op::Bin(op, a, b), MTy::F64));
        let done = emit(Op::Bin(BinOp::StrictEq, params[0], arg), MTy::Bool);
        let i = emit(Op::Bin(BinOp::Add, params[0], one), MTy::F64);
        let mut back = vec![i, val];
        back.extend_from_slice(&params[1..self.width as usize]);
        f.blocks.push(Block { params, insts: ops, term: Term::Branch(done, exit, vec![val], header, back) });
        f.blocks.push(Block { params: vec![call.dst], insts: tail, term });
    }
}

fn rewrite(f: &mut Func, plans: &FxHashMap<DeclId, Plan>) -> (usize, usize) {
    if f.gk != GenKind::None || !f.blocks.iter().flat_map(|b| &b.insts)
        .any(|i| matches!(i.op, Op::CallDirect(d, _) if d != f.id && plans.contains_key(&d))) {
        return (0, 0);
    }
    let mut defs = vec![None; f.tys.len()];
    for i in f.blocks.iter().flat_map(|b| &b.insts) { defs[i.dst as usize] = Some(&i.op); }
    let reachable = super::inline::reachable_blocks(f);
    let mut sites = vec![];
    let mut loops = 0;
    for (bi, b) in f.blocks.iter().enumerate() {
        if !reachable[bi] { continue; }
        for (k, i) in b.insts.iter().enumerate() {
            let Op::CallDirect(d, args) = &i.op else { continue };
            let Some(plan) = plans.get(d) else { continue };
            let [v] = args[..] else { continue };
            if *d == f.id || matches!(i.exc, Exc::To(..)) { continue; }
            let Some(hi) = upper(&defs, v, 4).filter(|&n| (n as usize) < plan.exact.len()) else { continue };
            let lit = defs[v as usize].and_then(natural);
            if lit.is_none() {
                // Both paths through two children can reach i-a-b. Bound code growth.
                if hi < plan.start + plan.width || loops >= 4 { continue; }
                loops += 1;
            }
            sites.push((bi, k, v, plan, lit));
        }
    }
    let folds = sites.len() - loops;
    // Split each block from the end so earlier instruction indices stay valid.
    for (bi, k, arg, plan, lit) in sites.into_iter().rev() {
        if let Some(n) = lit {
            let i = &mut f.blocks[bi].insts[k];
            i.op = Op::Const(Const::Num(plan.exact[n as usize] as f64));
            i.exc = Exc::None;
            f.tys[i.dst as usize] = MTy::F64;
        } else {
            plan.expand(f, bi, k, arg);
        }
    }
    (folds, loops)
}

pub fn run(funcs: &mut [Func], hints: &super::hints::Resolved) {
    let plans: FxHashMap<_, _> = funcs.iter()
        .filter(|f| !hints.by_func.contains_key(&f.id) && !hints.inner.contains_key(&f.id) && !super::inline::skipped(&f.name))
        .filter_map(|f| prove(f).map(|p| (f.id, p))).collect();
    if plans.is_empty() { return; }
    let mut counts = (0, 0);
    for f in funcs {
        let (folds, loops) = rewrite(f, &plans);
        counts.0 += folds;
        counts.1 += loops;
    }
    if std::env::var_os("TSN_V2_STATS").is_some() {
        eprintln!("v2 recurrence: {} constants, {} windows", counts.0, counts.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use BinOp::*;

    fn recurrence() -> Func {
        let block = |insts, term| Block { params: vec![], insts, term };
        let i = |v, op| inst(v, op, v);
        let id = DeclId(7);
        Func {
            id, name: "test".into(), nparams: 1, kind: FnKind::Normal, is_init: false,
            rest: false, inst_hint: 0, length: 1, ncaptures: 0, gk: GenKind::None, locs: vec![],
            tys: vec![MTy::V, MTy::F64, MTy::Bool, MTy::F64, MTy::F64, MTy::V, MTy::F64, MTy::V, MTy::V],
            blocks: vec![
                block(vec![i(0, Op::Param(0)), i(1, Op::Const(Const::Num(2.))), i(2, Op::Bin(Lt, 0, 1))],
                    Term::Branch(2, 1, vec![], 2, vec![])),
                block(vec![], Term::Return(0)),
                block(vec![], Term::Jump(3, vec![])),
                block(vec![
                    i(3, Op::Const(Const::Num(1.))), i(4, Op::Bin(Sub, 0, 3)),
                    i(5, Op::CallDirect(id, vec![4])), i(6, Op::Bin(Sub, 0, 1)),
                    i(7, Op::CallDirect(id, vec![6])), i(8, Op::Bin(Add, 5, 7)),
                ], Term::Return(8)),
            ],
        }
    }

    #[test]
    fn exact_domain_stops_before_rounding_even_when_the_final_result_is_small() {
        let mut f = recurrence();
        let p = prove(&f).unwrap();
        assert_eq!(p.exact[38], 39088169);
        assert_eq!(p.exact.len(), 79);
        f.blocks[3].insts[3].op = Op::Bin(Sub, 0, 3);
        // Keep a discarded intermediate larger than the returned value.
        f.blocks[3].insts.push(inst(9, Op::Bin(Add, 8, 8), 0));
        f.tys.push(MTy::V);
        let p = prove(&f).unwrap();
        assert_eq!(p.exact.last(), Some(&(1_i64 << 51)));
    }

    #[test]
    fn excludes_effects_handlers_cycles_and_bad_steps() {
        for op in [Op::Param(0), Op::LoadModVar(DeclId(3)), Op::StoreModVar(DeclId(3), 0),
            Op::CallDirect(DeclId(8), vec![0]), Op::This] {
            let mut f = recurrence();
            f.blocks[3].insts.push(inst(9, op, 0));
            f.tys.push(MTy::V);
            assert!(prove(&f).is_none());
        }
        for d in [0., -0., -1., 0.5, 3., f64::NAN, f64::INFINITY] {
            let mut f = recurrence();
            f.blocks[3].insts[0].op = Op::Const(Const::Num(d));
            assert!(prove(&f).is_none());
        }
        let mut f = recurrence();
        f.blocks[3].insts[2].exc = Exc::To(1, vec![]);
        assert!(prove(&f).is_none());
        f.blocks[3].insts[2].exc = Exc::Ret;
        f.blocks[2].term = Term::Jump(2, vec![]);
        assert!(prove(&f).is_none());
    }

    #[test]
    fn each_direct_call_has_its_own_proof() {
        let mut f = recurrence();
        let callee = f.id;
        let mut plans = FxHashMap::default();
        plans.insert(callee, prove(&f).unwrap());
        f.id = DeclId(42);
        f.blocks.truncate(1);
        let call = |v| Op::CallDirect(callee, vec![v]);
        f.blocks[0].insts = vec![
            inst(0, Op::Param(0), 0), inst(1, Op::Const(Const::Num(15.)), 0),
            inst(2, Op::Bin(BitAnd, 0, 1), 0), inst(3, call(2), 0), inst(4, call(1), 0),
            inst(5, call(0), 0), inst(6, call(2), 0), inst(7, Op::Const(Const::Num(-0.)), 0),
            inst(8, call(7), 0),
        ];
        f.blocks[0].term = Term::Return(8);
        assert_eq!(rewrite(&mut f, &plans), (1, 2));
        let ops: Vec<_> = f.blocks.iter().flat_map(|b| &b.insts).collect();
        assert!(ops.iter().any(|i| i.dst == 4 && matches!(i.op, Op::Const(Const::Num(610.)))));
        assert_eq!(ops.iter().filter(|i| matches!(i.op, Op::CallDirect(..))).count(), 2);
        for b in &f.blocks {
            for (to, args) in crate::mir::edges(b) {
                assert_eq!(f.blocks[to as usize].params.len(), args.len());
            }
        }
        assert!(super::super::inline::reachable_blocks(&f).iter().all(|&x| x));
    }
}
