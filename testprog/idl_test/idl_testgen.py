#!/usr/bin/env python3
"""Generate property/round-trip tests for IDL-generated codecs.

For each <idl>, emit a Rust test file that includes the generated RPC module
(via the pure `libeasyrt` shim) and, per method/struct/enum, fuzz round-trips of the
pure encode->decode codecs:
  - narrow methods: args_<m>(rand) -> split_<m>() must equal the inputs
  - structs (<=32b): unpack_<S>(pack_<S>(s)) == s ; (>32b): _w variants
  - enums: unpack_E(pack_E(e)) == e (for each variant)
  - buffer: Buffer::from_bytes(x).as_slice() == x (bounded)

Run: python3 idl_testgen.py <idl> <rpc.rs> <out_test.rs>
Then compile all together and run with `rustc --test`.
"""
import sys
import re


def main():
    if len(sys.argv) != 4:
        raise SystemExit("usage: idl_testgen.py <idl> <rpc.rs> <out.rs>")
    idl, rpc_path, out = sys.argv[1], sys.argv[2], sys.argv[3]
    text = "\n".join(l.split("//", 1)[0] for l in open(idl).read().splitlines())

    structs = {}
    for sm in re.finditer(r"struct\s+(\w+)\s*\{([^}]*)\}", text, re.S):
        fields = []
        for f in sm.group(2).replace("\n", " ").split(","):
            f = f.strip()
            if f:
                fn, ft = f.split(":")
                fields.append((fn.strip(), ft.strip()))
        structs[sm.group(1)] = fields
    enums = {}
    for em in re.finditer(r"enum\s+(\w+)\s*\{([^}]*)\}", text, re.S):
        enums[em.group(1)] = [v.strip() for v in em.group(2).replace("\n", " ").split(",") if v.strip()]

    W = {"u8": 8, "u16": 16, "u32": 32, "u64": 64}

    def width(t):
        if t in W:
            return W[t]
        if t in enums:
            return 32
        if t in structs:
            return sum(width(ft) for _, ft in structs[t])
        return 0

    def val_expr(ft):
        if ft in W:
            return f"r.{ft}()"
        if ft in enums:
            vs = enums[ft]
            return f"{ft}::from_u32((r.u32() as usize % {len(vs)}) as u32).unwrap()"
        if ft in structs:
            inner = ", ".join(f"{fn}: {val_expr(t)}" for fn, t in structs[ft])
            return f"{ft} {{ {inner} }}"
        return "0"

    m = re.search(r"interface\s+(\w+)\s*\{(.*?)\}", text, re.S)
    methods = []
    for line in m.group(2).split(";"):
        line = line.strip()
        if not line or line == "stop":
            continue
        mm = re.match(r"(\w+)\s*\(([^)]*)\)\s*->\s*(\w+)", line)
        if not mm:
            continue
        params = []
        if mm.group(2).strip():
            for p in mm.group(2).split(","):
                pn, pt = p.split(":")
                params.append((pn.strip(), pt.strip()))
        methods.append((mm.group(1), params, mm.group(3)))

    o = []
    a = o.append
    a("// AUTO-GENERATED property/round-trip tests (idl_testgen.py).")
    a("#![allow(dead_code, unused_imports, unused_parens, unreachable_patterns)]")
    a(f'mod rpc {{ include!("{rpc_path}"); }}')
    a("use rpc::*;")
    a("")
    # deterministic PRNG (LCG) so tests are reproducible
    a("struct R(u64);")
    a("impl R { fn new()->R{R(0x9E3779B97F4A7C15)} fn n(&mut self)->u64{ self.0=self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); self.0 }")
    a(" fn u8(&mut self)->u8{(self.n()>>33) as u8} fn u16(&mut self)->u16{(self.n()>>32) as u16} fn u32(&mut self)->u32{(self.n()>>16) as u32} fn u64(&mut self)->u64{self.n()}}")
    a("")
    # struct round-trip tests
    for s, fields in structs.items():
        if width(s) <= 32:
            a("#[test]")
            a(f"fn rt_struct_{s}() {{ let mut r=R::new(); for _ in 0..10000 {{")
            init = ", ".join(f"{fn}: {val_expr(ft)}" for fn, ft in fields)
            a(f"    let v = {s} {{ {init} }};")
            a(f"    assert_eq!(unpack_{s}(pack_{s}(v)), v);")
            a("} }")
        else:
            a("#[test]")
            a(f"fn rt_struct_{s}_w() {{ let mut r=R::new(); for _ in 0..10000 {{")
            a(f"    let v = {s} {{ {', '.join(f'{fn}: {val_expr(ft)}' for fn, ft in fields)} }};")
            a(f"    let w = pack_{s}_w(v); assert_eq!(unpack_{s}_w(&w), v);")
            a("} }")
    # enum round-trip
    for e, vs in enums.items():
        a("#[test]")
        a(f"fn rt_enum_{e}() {{ for v in [{', '.join(f'{e}::{x}' for x in vs)}] {{ assert_eq!(unpack_{e}(pack_{e}(v)), v); }} }}")
    # narrow method arg round-trip
    for name, params, ret in methods:
        # Only narrow methods have args_/split_ (wide methods use CALLV helpers).
        if ret == "cap" or ret == "buffer":
            continue
        if any(pt not in W and pt not in structs and pt not in enums for _, pt in params):
            continue
        if any(pt == "cap" for _, pt in params):
            continue
        total = sum(width(pt) for _, pt in params)
        if total > 32:
            continue
        a("#[test]")
        a(f"fn rt_args_{name}() {{ let mut r=R::new(); for _ in 0..10000 {{")
        args = []
        for pn, pt in params:
            if pt in W:
                args.append(f"r.{pt}()")
            elif pt in enums:
                vs = enums[pt]
                args.append(f"{pt}::from_u32((r.u32() as usize % {len(vs)}) as u32).unwrap()")
            else:  # struct <=32b scalar fields
                fields = structs[pt]
                init = ", ".join(f"{fn}: r.{ft}()" for fn, ft in fields if ft in W)
                args.append(f"{pt} {{ {init} }}")
        a(f"    let t = ({', '.join(args)}{',' if len(args)==1 else ''});")
        a(f"    let packed = args_{name}({', '.join(f't.{i}' for i in range(len(args)))});")
        a(f"    let s = split_{name}(packed);")
        for i in range(len(args)):
            a(f"    assert_eq!(s.{i}, t.{i});")
        a("} }")
    # buffer round-trip
    a("#[test]")
    a("fn rt_buffer() { let mut r=R::new(); for _ in 0..10000 { let n=(r.u32() as usize)%57; let mut b=[0u8;56]; for i in 0..n{b[i]=r.u8()}; let buf=::libeasyrt::Buffer::from_bytes(&b[..n]); assert_eq!(buf.as_slice(), &b[..n]); } }")
    open(out, "w").write("\n".join(o) + "\n")
    print(f"[idl_testgen] {out}: {len(methods)} methods, {len(structs)} structs, {len(enums)} enums")


if __name__ == "__main__":
    main()