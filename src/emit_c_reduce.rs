//! A checked prefix of a numeric array reduction. The prefix contains no calls
//! into JS, allocations or observable stores. Failure commits only completed
//! iterations and enters the original header with the current index.
use super::*;

struct Reduction {
    array: LVal,
    index: LVal,
    state: LVal,
    field: u32,
    bias: Option<(u32, u32)>,
    slot: u32,
    key: u32,
    multiplier: i32,
    delta: String,
    predicate: Option<String>,
    latch: u32,
}

fn cmp(op: BinOp) -> Option<&'static str> {
    Some(match op {
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::StrictEq => "==",
        BinOp::StrictNe => "!=",
        _ => return None,
    })
}

fn unboxes(i: &LInst, value: LVal) -> bool {
    matches!(i.op, LOp::Opt(OOp::Unbox(LTy::F64, v)) | LOp::ToNumV(v) | LOp::ToNumMixV(v) if v == value)
}

// Match the entire arithmetic slice after the accumulator unbox through the
// BoxF64 consumed by the store. The caller checks slot identity, writable
// storage, disjoint reads, exits and non-escaping temporaries, and guards both
// F64 operands as integral i32 values *before* any conversion or state change.
//
// For |k| <= 2^22 - 2, both |acc*k| and |acc*k + delta| are bounded by
// (|k| + 1) * 2^31 <= 2^53 - 2^31. Thus binary64 computes the exact integers.
// Only the low 32 bits survive JS ToInt32. Signed zero has no significance
// here, provided the old field is never written back on a no-update path.
fn reduce_mul_add(insts: &[LInst], acc: LVal, delta: LVal, boxed: LVal) -> Option<i32> {
    use crate::lir_opt::OOp;
    if acc == delta || insts.iter().any(|i| !matches!(i.exc, LExc::None)) {
        return None;
    }
    let pair = |x, y, a, b| (x == a && y == b) || (x == b && y == a);
    let mut it = insts.iter().peekable();
    let (multiplier, base) = if let Some(LInst { op: LOp::ConstF64(_), .. }) = it.peek() {
        let c = it.next()?;
        let LOp::ConstF64(k) = c.op else { return None };
        if !(k.abs() <= 4_194_302.0 && k.fract() == 0.0) {
            return None;
        }
        let mul = it.next()?;
        let LOp::F64Bin(BinOp::Mul, x, y) = mul.op else { return None };
        if !pair(x, y, acc, c.dst) {
            return None;
        }
        (k as i32, mul.dst)
    } else {
        (1, acc)
    };
    let add = it.next()?;
    let LOp::F64Bin(BinOp::Add, x, y) = add.op else { return None };
    if !pair(x, y, base, delta) {
        return None;
    }

    // The verified | 0 identity may leave its two zero constants behind.
    if it.peek().is_some_and(|i| matches!(i.op, LOp::ConstF64(c) if c == 0.0)) {
        it.next()?;
    }
    let trunc = it.next()?;
    if !matches!(trunc.op, LOp::Opt(OOp::ToI32(LTy::F64, v)) if v == add.dst) {
        return None;
    }
    let mut result = trunc.dst;
    if it.peek().is_some_and(|i| matches!(i.op, LOp::Opt(OOp::ConstI32(0)))) {
        let zero = it.next()?.dst;
        if it.peek().is_some_and(|i| matches!(i.op, LOp::Opt(OOp::BitBin(BinOp::BitOr, x, y)) if pair(x, y, result, zero))) {
            result = it.next()?.dst;
        }
    }
    let back = it.next()?;
    if !matches!(back.op, LOp::Opt(OOp::Conv(LTy::I32, LTy::F64, v)) if v == result) {
        return None;
    }
    let out = it.next()?;
    (out.dst == boxed && matches!(out.op, LOp::BoxF64(v) if v == back.dst) && it.next().is_none()).then_some(multiplier)
}

// One loop-carried counter, plus any values passed through unchanged. All
// normal exits retest the original header. In particular nothing defined in
// the body other than the counter has to be reconstructed after a miss.
fn analyze(f: &LFunc, h: u32, body: &FxHashSet<u32>) -> Option<Reduction> {
    if !(3..=8).contains(&body.len()) {
        return None;
    }
    let head = &f.blocks[h as usize];
    let [len, test] = head.insts.as_slice() else { return None };
    let LOp::Opt(OOp::ArrLen(array)) = len.op else { return None };
    let LOp::Opt(OOp::IntCmp(BinOp::Lt, index, n)) = test.op else { return None };
    let LTerm::Branch(cond, start, yes, end, _) = &head.term else { return None };
    if *cond != test.dst || n != len.dst || !yes.is_empty() || body.contains(end) || !head.params.contains(&index) {
        return None;
    }
    let mut latch = None;
    for &b in body {
        if b == h { continue; }
        let block = &f.blocks[b as usize];
        if !block.params.is_empty() || block.insts.len() > 32 {
            return None;
        }
        if let LTerm::Jump(t, args) = &block.term && *t == h {
            if latch.is_some() || args.len() != head.params.len() { return None; }
            let [one, cv, add] = block.insts.as_slice() else { return None };
            if !matches!(one.op, LOp::ConstF64(1.0))
                || !matches!(cv.op, LOp::Opt(OOp::Conv(LTy::F64, LTy::I64, a)) if a == one.dst)
                || !matches!(add.op, LOp::Opt(OOp::IntBin(BinOp::Add, a, b)) if a == index && b == cv.dst)
                || head.params.iter().zip(args).any(|(&p, &v)| v != if p == index { add.dst } else { p })
            {
                return None;
            }
            latch = Some(b);
        }
    }
    let latch = latch?;
    let mut current = *start;
    let mut path = Vec::new();
    let mut insts = Vec::new();
    let mut filter = None;
    while current != latch {
        if !body.contains(&current) || current == h || path.contains(&current) {
            return None;
        }
        path.push(current);
        let b = &f.blocks[current as usize];
        insts.extend_from_slice(&b.insts);
        current = match &b.term {
            LTerm::Jump(t, a) if a.is_empty() => *t,
            LTerm::Branch(c, t, a, e, b) if filter.is_none() && a.is_empty() && b.is_empty() && (*t == latch || *e == latch) => {
                filter = Some((*c, *e == latch, insts.len()));
                if *t == latch { *e } else { *t }
            }
            _ => return None,
        };
    }
    if path.len() + 2 != body.len() { return None; }

    let read = insts.iter().rposition(|i| matches!(i.op, LOp::Opt(OOp::InstGet { .. })))?;
    let (prefix, update) = insts.split_at(read);
    let [get, acc, ops @ .., put] = update else { return None };
    let LOp::Opt(OOp::InstGet { o: state, slot, k: key, proven: true, .. }) = get.op else { return None };
    let LOp::Opt(OOp::InstSet { o, slot: j, k, v, proven: true, .. }) = put.op else { return None };
    if (state, slot, key) != (o, j, k) || !unboxes(acc, get.dst) || state == array
        || body.iter().any(|&b| f.blocks[b as usize].insts.iter().any(|i| i.dst == array || i.dst == state))
    {
        return None;
    }
    // A branch can only skip the complete update, never part of the read.
    let (reads, pred) = if let Some((c, update_if_true, cut)) = filter {
        let [xs @ .., rhs, cmp_inst] = prefix else { return None };
        if read != cut || cmp_inst.dst != c { return None; }
        let LOp::ConstF64(bound) = rhs.op else { return None };
        let LOp::F64Cmp(op, x, y) = cmp_inst.op else { return None };
        if y != rhs.dst || xs.last()?.dst != x { return None; }
        let neg = if update_if_true { "" } else { "!" };
        (xs, Some(format!("{neg}(delta_ {} {})", cmp(op)?, c_double(bound))))
    } else {
        (prefix, None)
    };

    let [item, value, rest @ ..] = reads else { return None };
    if !matches!(item.op, LOp::Opt(OOp::ArrGet(a, ix, false)) if a == array && ix == index) { return None; }
    let field = match value.op {
        LOp::Opt(OOp::GetM(_, obj, k) | OOp::InstGet { o: obj, k, .. }) if obj == item.dst => k,
        _ => return None,
    };
    let (delta, bias) = match rest {
        [x] if unboxes(x, value.dst) => ("value_".into(), None),
        [a, b, c, calc] => {
            // ToNumber can appear after the second read. Only actual numbers
            // pass our tests, so neither the reads nor conversions run JS.
            let (x, offset, y) = if unboxes(a, value.dst) { (a, b, c) } else { (c, a, b) };
            let LOp::Opt(OOp::InstGet { o, slot: s, k, proven: true, .. }) = offset.op else { return None };
            if state != o || s == slot || !unboxes(x, value.dst) || !unboxes(y, offset.dst) { return None; }
            let LOp::F64Bin(op, l, r) = calc.op else { return None };
            let sign = match op { BinOp::Add => "+", BinOp::Sub => "-", BinOp::Mul => "*", _ => return None };
            let expr = if l == x.dst && r == y.dst { format!("value_ {sign} bias_") }
                else if l == y.dst && r == x.dst { format!("bias_ {sign} value_") } else { return None };
            (expr, Some((s, k)))
        }
        _ => return None,
    };
    let multiplier = reduce_mul_add(ops, acc.dst, reads.last()?.dst, v)?;
    Some(Reduction { array, index, state, field, bias, slot, key, multiplier, delta, predicate: pred, latch })
}

// Cache two real layouts for this traversal, not the class originally
// allocated by the constructor. An initialization to undefined, for example,
// may have removed the number guarantee without changing any slot positions.
pub(super) fn emit(f: &LFunc, fr: &emit_gc::Frame, strs: &Strings, sw: &switch::Switches,
                   h: u32, body: &FxHashSet<u32>, mode: u8) -> Option<(String, u32)> {
    if dispatch::enabled() || body.iter().any(|&b| sw.has(b)) { return None; }
    let r = analyze(f, h, body)?;
    let name = |k: u32| {
        let s = strs.list.get(k as usize)?;
        (!crate::predict::is_index_key(s)).then(|| kname(s))
    };
    let slot = r.slot;
    let key = name(r.key)?;
    let field = name(r.field)?;
    let state = fr.v(r.state);
    let array = fr.v(r.array);
    let ix = fr.v(r.index);
    let k = r.multiplier;
    let delta = &r.delta;
    let mut out = format!(r#"p{h}:; {{ /* tsn2_reduce */
    if (tsn2_pend || !tsn2_isarr({array}) || !tsn2_isobj({state})) goto b{h};
    TsnArr2 *arr_ = TSN2_PARR({array});
    TsnObj2 *state_ = tsn2_o({state});
    const TsnHC2 *layout_ = state_->hc;
    if ((uint64_t){ix} >= arr_->len || !layout_ || layout_->kind != TSN2_K_PLAIN ||
        layout_->oflags || layout_->nkeys > layout_->cap || layout_->nkeys <= {slot} ||
        layout_->keys[{slot}] != {key} || tsn2_hc_attr(layout_, {slot}) ||
        !tsn2_isnum(state_->s[{slot}])) goto b{h};
    double acc_ = tsn2_d(state_->s[{slot}]);
"#);
    if let Some((pos, bias)) = r.bias {
        let bias = name(bias)?;
        let _ = writeln!(out, r#"    if (layout_->nkeys <= {pos} || layout_->keys[{pos}] != {bias} ||
        tsn2_hc_attr(layout_, {pos}) || !tsn2_isnum(state_->s[{pos}])) goto b{h};
    const double bias_ = tsn2_d(state_->s[{pos}]);"#);
    }
    if mode == 2 {
        let _ = writeln!(out, r#"    if (!(acc_ >= -2147483648. && acc_ <= 2147483647.) || (double)(int32_t)acc_ != acc_) goto b{h};
    uint32_t bits_ = (uint32_t)(int32_t)acc_;"#);
    }
    let _ = writeln!(out, r#"    const TsnHC2 *first_ = NULL, *second_ = NULL;
    uint32_t a_ = 0, b_ = 0;
    int changed_ = 0;
    for (; {ix} < (int64_t)arr_->len; ++{ix}) {{
      TsnV it_ = tsn2_arr_get(arr_, (uint32_t){ix});
      if (it_ == TSN2_HOLE || !tsn2_isobj(it_)) break;
      TsnObj2 *item_ = tsn2_o(it_);
      const TsnHC2 *cls_ = item_->hc;
      if (item_ == state_ || !cls_) break;
      uint32_t pos_;
      if (cls_ == first_) pos_ = a_;
      else if (cls_ == second_) pos_ = b_;
      else {{
        if (second_ || cls_->kind != TSN2_K_PLAIN || (cls_->oflags & TSN2_HC_DICT) ||
            cls_->nkeys > cls_->cap) break;
        pos_ = 0;
        while (pos_ < cls_->nkeys && cls_->keys[pos_] != {field}) ++pos_;
        if (pos_ == cls_->nkeys || (tsn2_hc_attr(cls_, pos_) & (TSN2_A_ACC | TSN2_A_WATCH))) break;
        if (!first_) {{ first_ = cls_; a_ = pos_; }} else {{ second_ = cls_; b_ = pos_; }}
      }}
      TsnV raw_ = item_->s[pos_];
      if (!tsn2_isnum(raw_)) break;
      double value_ = tsn2_d(raw_);
      double delta_ = {delta};"#);
    if let Some(predicate) = &r.predicate {
        let _ = writeln!(out, "      if (!({predicate})) continue;");
    }
    let result = if mode == 2 {
        let _ = writeln!(out, r#"      if (!(delta_ >= -2147483648. && delta_ <= 2147483647.) || (double)(int32_t)delta_ != delta_) break;
      bits_ = bits_ * UINT32_C({}) + (uint32_t)(int32_t)delta_;"#, k as u32);
        "bits_ < UINT32_C(2147483648) ? (double)bits_ : (double)bits_ - 4294967296."
    } else {
        let _ = writeln!(out, "      double product_ = acc_ * ({k}.0);\n      acc_ = (double)tsn2_toi32(product_ + delta_);");
        "acc_"
    };
    let _ = writeln!(out, r#"      changed_ = 1;
    }}
    if (changed_) state_->s[{slot}] = tsn2_numr({result});
    goto b{h};
  }}"#);
    Some((out, r.latch))
}
#[cfg(test)]
mod integer_reduce_tests {
    use super::*;
    use crate::lir_opt::OOp;

    fn updates(k: f64) -> Vec<LInst> {
        [
            LOp::ConstF64(k),
            LOp::F64Bin(BinOp::Mul, 0, 2),
            LOp::F64Bin(BinOp::Add, 3, 1),
            LOp::ConstF64(0.0),
            LOp::Opt(OOp::ToI32(LTy::F64, 4)),
            LOp::Opt(OOp::ConstI32(0)),
            LOp::Opt(OOp::Conv(LTy::I32, LTy::F64, 6)),
            LOp::BoxF64(8),
        ].into_iter().enumerate().map(|(n, op)| LInst {
            dst: n as u32 + 2, op, exc: LExc::None, src: u32::MAX,
        }).collect()
    }

    #[test]
    fn exact_mul_add_and_add_only() {
        for k in [-4_194_302, -1, 0, 1, 33, 4_194_302] {
            let mut u = updates(k as f64);
            assert_eq!(reduce_mul_add(&u, 0, 1, 9), Some(k));
            u[1].op = LOp::F64Bin(BinOp::Mul, 2, 0);
            u[2].op = LOp::F64Bin(BinOp::Add, 1, 3);
            assert_eq!(reduce_mul_add(&u, 0, 1, 9), Some(k));
        }
        let mut u = updates(7.);
        u[2].op = LOp::F64Bin(BinOp::Add, 1, 0);
        assert_eq!(reduce_mul_add(&u[2..], 0, 1, 9), Some(1));
        u.remove(5);
        u.remove(3);
        assert_eq!(reduce_mul_add(&u[2..], 0, 1, 9), Some(1));
    }

    #[test]
    fn reject_other_rounding_operands_and_effects() {
        for k in [-4_194_303., 4_194_303., 0.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(reduce_mul_add(&updates(k), 0, 1, 9), None);
        }
        let ok = updates(33.);
        assert_eq!(reduce_mul_add(&ok, 0, 0, 9), None);
        assert_eq!(reduce_mul_add(&ok, 0, 1, 8), None);
        for (index, op) in [
            (1, LOp::F64Bin(BinOp::Mul, 1, 2)),
            (2, LOp::F64Bin(BinOp::Sub, 3, 1)),
            (2, LOp::F64Bin(BinOp::Add, 3, 0)),
            (3, LOp::StoreCell(0, 1)),
            (4, LOp::Opt(OOp::Conv(LTy::F64, LTy::I32, 4))),
            (4, LOp::Opt(OOp::ToI32(LTy::F64, 3))),
            (5, LOp::Opt(OOp::ConstI32(1))),
            (6, LOp::Opt(OOp::Conv(LTy::I32, LTy::F64, 7))),
            (7, LOp::BoxF64(4)),
        ] {
            let mut bad = ok.clone();
            bad[index].op = op;
            assert_eq!(reduce_mul_add(&bad, 0, 1, 9), None);
        }
        let mut bad = ok;
        bad[3].exc = LExc::Ret;
        assert_eq!(reduce_mul_add(&bad, 0, 1, 9), None);
    }
}
