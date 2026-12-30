// Split C only. A dispatch profile picks one *current* PIC probe to try.
// Neither slot offsets nor class or function addresses cross builds.
#ifndef TSN2_DISPATCH_H
#define TSN2_DISPATCH_H
static inline __attribute__((always_inline)) bool tsn2_dp_read(TsnV o, const TsnPIC2 *p, int kind, TsnV *out) {
  if (!p || !tsn2_isobj(o)) return false;
  const TsnPICE2 *e = &p->e[0];
  TsnObj2 *obj = tsn2_o(o);
  if (obj->hc != e->hc) return false;
  if (kind == 1 && e->off > 0) *out = *(TsnV *)(void *)((char *)obj + e->off);
  else if (kind == 2 && e->off < 0) *out = ((TsnV *)(uintptr_t)obj->s[-e->off - 1])[e->ep];
  else if (kind == 3 && !e->off && e->ep == tsn2_proto_epoch) *out = *e->p;
  else return false;
  return true;
}

#ifdef TSN2_DP_TRAIN
typedef struct TsnDp2 {
  struct TsnDp2 *next;
  uint64_t id, n, votes;
  const TsnHC2 *shape;
  TsnCode2 code;
  int kind;
} TsnDp2;
void tsn2_dp_observe(TsnDp2 *, uint64_t, TsnV, const TsnPIC2 *, int, TsnV);
// Training only. The generated list maps generic [[Call]] entries to stable
// declaration IDs even under PIE, stripping and a separate host linker.
typedef struct { TsnCode2 code; uint64_t id; } TsnDpEntry2;
extern const TsnDpEntry2 tsn2_dp_entries[];
#if TSN2_RT_UNIT
TSN2_VAR TsnDp2 *tsn2_dp_list;
void tsn2_dp_dump(void) {
  const char *path = getenv("TSN_V2_DISPATCH_OUT");
  if (!path || !*path) return;
  FILE *out = fopen(path, "w");
  if (!out) { perror("tsn dispatch profile"); return; }
  fputs("tsn-dispatch-v1\n", out);
  for (const TsnDp2 *s = tsn2_dp_list; s; s = s->next) {
    uint64_t target = 0;
    if (s->code && s->n >= 1024) {
      for (const TsnDpEntry2 *e = tsn2_dp_entries; e->code; e++) {
        if (s->code == e->code) { target = e->id; break; }
      }
    }
    if (s->code && !target) continue;  // no generated entry for this method
    fprintf(out, "%016llx %llu %llu %d %016llx\n", (unsigned long long)s->id,
            (unsigned long long)s->n, (unsigned long long)s->votes, s->kind, (unsigned long long)target);
  }
  if (fclose(out)) perror("tsn dispatch profile");
}

// Even a run that executes no eligible site replaces an old profile.
__attribute__((constructor)) TSN2_FN void tsn2_dp_init(void) { atexit(tsn2_dp_dump); }

// Observe the cache before the original operation. Never fill it, evaluate
// a getter or call JS here. Boyer-Moore cancellation bounds the count of
// the dominant (shape, successful probe kind, method code) from below.
void tsn2_dp_observe(TsnDp2 *s, uint64_t id, TsnV o, const TsnPIC2 *p, int op, TsnV f) {
  if (!s->n++) {
    s->id = id;
    s->next = tsn2_dp_list;
    tsn2_dp_list = s;
  }
  int kind = 4;  // already loaded method
  if (op != 2) {
    kind = !p ? 0 : p->e[0].off > 0 ? 1 : p->e[0].off < 0 ? 2 : 3;
    if (!tsn2_dp_read(o, p, kind, &f)) return;
  }
  if (op && !tsn2_isfn(f)) return;
  TsnCode2 code = op ? ((TsnFn2 *)tsn2_o(f))->code : NULL;
  const TsnHC2 *shape = tsn2_isobj(o) ? tsn2_o(o)->hc : NULL;
  if (!s->votes) { s->kind = kind; s->code = code; s->shape = shape; }
  if (kind == s->kind && code == s->code && shape == s->shape) s->votes++;
  else s->votes--;
}
#endif
#endif
#endif
