#!/usr/bin/env python3
"""idlgen — generate shared Rust RPC code from a minimal interface definition.

Input:  <name>.idl   (grammar below)
Output: <name>_rpc.rs (a Rust module both client and server `include!`)

Grammar:
    interface NAME {
        mname(p: u8|u16|u32, ...) -> u8|u16|u32|u64;
        ...
        stop;                       # optional: server-exit op (opcode 0)
    }

Design:
  - Each method gets an opcode (stop=0 if present; others 1,2,...).
  - Parameters pack MSB-first into the 32-bit RPC argument (sum of widths <= 32).
  - The generated module has:
      pub enum Op { ... } with .code()
      pub fn args_<m>(...) -> u32        per method arg-packing
      pub fn split_<m>(arg) -> (..)      per method arg-unpacking
      pub trait Client { fn <m>(&self, ..) -> u64; ... }   // default impls via rpc
      pub trait Server { fn <m>(&mut self, ..) -> u64; ... }
      pub fn dispatch<S: Server>(s: &mut S, op: u32, arg: u32) -> Option<u64>
  Clients `impl` nothing (default methods call Session::rpc); servers implement
  Server and call `serve(.., |op,arg| dispatch(&mut self, op, arg))`.
"""
import re
import sys

W = {"u8": 8, "u16": 16, "u32": 32, "u64": 64}


def parse(text):
    # Strip // line comments so the grammar description block is ignored.
    text = "\n".join(line.split("//", 1)[0] for line in text.splitlines())
    # Parse struct definitions first (may appear before the interface block).
    structs = {}  # name -> [(field, type), ...]
    for sm in re.finditer(r"struct\s+(\w+)\s*\{([^}]*)\}", text, re.S):
        sname, sbody = sm.group(1), sm.group(2)
        fields = []
        for fld in sbody.replace("\n", " ").split(","):
            fld = fld.strip()
            if not fld:
                continue
            fn_, ft = fld.split(":")
            fields.append((fn_.strip(), ft.strip()))
        structs[sname] = fields
    m = re.search(r"interface\s+(\w+)\s*\{(.*?)\}", text, re.S)
    if not m:
        raise SystemExit("idlgen: no `interface NAME { ... }` found")
    name, body = m.group(1), m.group(2)

    def ty_width(t):
        if t in W:
            return W[t]
        if t in structs:
            return sum(ty_width(ft) for _, ft in structs[t])
        raise SystemExit(f"idlgen: unknown type {t}")

    def valid_ty(t):
        return t in W or t in structs

    methods = []
    for line in body.split(";"):
        line = line.strip()
        if not line or line.startswith("#") or line.startswith("//"):
            continue
        if line == "stop":
            methods.append({"name": "stop", "params": [], "ret": None, "stop": True})
            continue
        mm = re.match(r"(\w+)\s*\(([^)]*)\)\s*->\s*(\w+)(?:\s+throws\s+([\w,\s]+))?", line)
        if not mm:
            raise SystemExit(f"idlgen: bad method line: {line!r}")
        mname, plist, ret = mm.group(1), mm.group(2).strip(), mm.group(3)
        if not valid_ty(ret):
            raise SystemExit(f"idlgen: bad return type {ret}")
        throws = []
        if mm.group(4):
            throws = [t.strip() for t in mm.group(4).split(",") if t.strip()]
        params = []
        if plist:
            for p in plist.split(","):
                pn, pt = p.split(":")
                params.append((pn.strip(), pt.strip()))
                if not valid_ty(pt.strip()):
                    raise SystemExit(f"idlgen: bad param type {pt}")
        methods.append({"name": mname, "params": params, "ret": ret,
                        "stop": False, "throws": throws, "_tw": ty_width})
    # assign opcodes: stop -> 0, others -> 1..
    op = 1
    for mth in methods:
        if mth["stop"]:
            mth["op"] = 0
        else:
            mth["op"] = op
            op += 1
    methods_tw = [m for m in methods]
    for mth in methods_tw:
        mth.pop("_tw", None)
    return name, methods, structs


def gen(name, methods, structs):
    out = []
    a = out.append

    def tw(t):
        if t in W:
            return W[t]
        return sum(tw(ft) for _, ft in structs[t])

    a(f"// AUTO-GENERATED from {name}.idl by idlgen — do not edit by hand.")
    a(f"// Shared RPC interface `{name}` (included by BOTH client and server).")
    a("")
    a("/// Interface version (bump on incompatible change).")
    a("pub const VERSION: u32 = 1;")
    a("")
    # Struct definitions (typed) + pack/unpack into u32 (total <= 32 bits).
    for sname, fields in structs.items():
        total = sum(tw(ft) for _, ft in fields)
        if total > 32:
            raise SystemExit(f"idlgen: struct {sname} exceeds 32 bits")
        a("#[derive(Clone, Copy, PartialEq, Eq, Default)]")
        a(f"pub struct {sname} {{")
        for fn_, ft in fields:
            a(f"    pub {fn_}: {ft},")
        a("}")
        # pack
        a(f"pub fn pack_{sname}(s: {sname}) -> u32 {{")
        a("    let mut v: u32 = 0;")
        shift = total
        for fn_, ft in fields:
            w = tw(ft)
            shift -= w
            mask = (1 << w) - 1
            if shift:
                a(f"    v |= ((s.{fn_} as u32) & 0x{mask:X}) << {shift};")
            else:
                a(f"    v |= (s.{fn_} as u32) & 0x{mask:X};")
        a("    v")
        a("}")
        # unpack
        a(f"pub fn unpack_{sname}(arg: u32) -> {sname} {{")
        a(f"    let mut s = {sname}::default();")
        shift = total
        for fn_, ft in fields:
            w = tw(ft)
            shift -= w
            mask = (1 << w) - 1
            if shift:
                a(f"    s.{fn_} = ((arg >> {shift}) & 0x{mask:X}) as {ft};")
            else:
                a(f"    s.{fn_} = (arg & 0x{mask:X}) as {ft};")
        a("    s")
        a("}")
        a("")
    # Op enum
    a("#[derive(Clone, Copy, PartialEq, Eq)]")
    a("#[repr(u32)]")
    a("pub enum Op {")
    for mth in methods:
        a(f"    {mth['name'].capitalize()} = {mth['op']},")
    a("}")
    a("impl Op { pub fn code(self) -> u32 { self as u32 } }")
    a("")

    def is_struct(t):
        return t in structs

    # arg pack/split (structs packed via pack_<T>)
    for mth in methods:
        if mth["stop"]:
            continue
        params = mth["params"]
        total = sum(tw(t) for _, t in params)
        if total > 32:
            raise SystemExit(f"idlgen: {mth['name']} params exceed 32 bits")
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        a(f"pub fn args_{mth['name']}({sig}) -> u32 {{")
        a("    let mut v: u32 = 0;")
        shift = total
        for pn, pt in params:
            w = tw(pt)
            shift -= w
            mask = (1 << w) - 1
            expr = (f"pack_{pt}({pn})" if is_struct(pt) else f"({pn} as u32)")
            if shift:
                a(f"    v |= ({expr} & 0x{mask:X}) << {shift};")
            else:
                a(f"    v |= {expr} & 0x{mask:X};")
        a("    v")
        a("}")
        tup = ", ".join(t for _, t in params)
        trail = "," if len(params) == 1 else ""
        a(f"pub fn split_{mth['name']}(arg: u32) -> ({tup}{trail}) {{")
        shift = total
        parts = []
        for pn, pt in params:
            w = tw(pt)
            shift -= w
            mask = (1 << w) - 1
            raw = (f"((arg >> {shift}) & 0x{mask:X}) as u32" if shift else f"(arg & 0x{mask:X}) as u32")
            parts.append(f"unpack_{pt}({raw})" if is_struct(pt) else f"{raw} as {pt}")
        a(f"    ({', '.join(parts)}{trail})")
        a("}")
        a("")
    # Error enum
    errs = []
    for mth in methods:
        for e in mth.get("throws", []):
            if e not in errs:
                errs.append(e)
    if errs:
        a("#[derive(Clone, Copy, PartialEq, Eq)]")
        a("#[repr(u8)]")
        a("pub enum Error {")
        for i, e in enumerate(errs, start=1):
            a(f"    {e} = {i},")
        a("}")
    a("")
    # Client trait
    a("pub trait Client {")
    a("    fn rpc(&self, op: u32, arg: u32) -> u64;")
    for mth in methods:
        if mth["stop"]:
            a("    fn stop(&self) { let _ = self.rpc(Op::Stop.code(), 0); }")
            continue
        params = mth["params"]
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        call_args = ", ".join(pn for pn, _ in params)
        throws = mth.get("throws", [])
        if throws:
            a(f"    fn {mth['name']}(&self, {sig}) -> Result<{mth['ret']}, Error> {{")
            a(f"        let reply = self.rpc(Op::{mth['name'].capitalize()}.code(), args_{mth['name']}({call_args}));")
            a("        #[allow(unreachable_patterns)]")
            a("        match ::libeasy::reply_status(reply) {")
            a("            0 => Ok(self.decode_reply(reply)),")
            for i, e in enumerate(errs, start=1):
                a(f"            {i} => Err(Error::{e}),")
            a(f"            _ => Err(Error::{errs[0]}),")
            a("        }")
            a("    }")
        else:
            a(f"    fn {mth['name']}(&self, {sig}) -> {mth['ret']} {{ let r = self.rpc(Op::{mth['name'].capitalize()}.code(), args_{mth['name']}({call_args})); self.decode_reply(r) }}")
    a("}")
    a("")
    # decode_reply: turns a raw reply word into the method's return type. We attach
    # per-return-type decode via a helper trait-free function set.
    a("impl dyn Client { }")
    # Instead of a method, generate free decode helpers per return type used.
    ret_types = sorted(set(m["ret"] for m in methods if not m["stop"]))
    a("/// Decode a raw reply word into a return type (struct-aware).")
    a("pub trait Decode: Sized { fn decode(word: u64) -> Self; }")
    for rt in ret_types:
        if is_struct(rt):
            a(f"impl Decode for {rt} {{ fn decode(w: u64) -> Self {{ unpack_{rt}(w as u32) }} }}")
        else:
            a(f"impl Decode for {rt} {{ fn decode(w: u64) -> Self {{ w as {rt} }} }}")
    # Client::decode_reply default via Decode — but return type varies per method;
    # so we cannot use one decode_reply. Re-generate methods to inline Decode.
    # (Rebuild Client trait properly below.)
    # --- The block above is superseded; we clear and redo the Client trait cleanly.
    out.clear()
    a = out.append
    a(f"// AUTO-GENERATED from {name}.idl by idlgen — do not edit by hand.")
    a(f"// Shared RPC interface `{name}` (included by BOTH client and server).")
    a("")
    a("/// Interface version (bump on incompatible change).")
    a("pub const VERSION: u32 = 1;")
    a("")
    for sname, fields in structs.items():
        total = sum(tw(ft) for _, ft in fields)
        a("#[derive(Clone, Copy, PartialEq, Eq, Default)]")
        a(f"pub struct {sname} {{")
        for fn_, ft in fields:
            a(f"    pub {fn_}: {ft},")
        a("}")
        a(f"pub fn pack_{sname}(s: {sname}) -> u32 {{")
        a("    let mut v: u32 = 0;")
        shift = total
        for fn_, ft in fields:
            w = tw(ft); shift -= w; mask = (1 << w) - 1
            if shift:
                a(f"    v |= ((s.{fn_} as u32) & 0x{mask:X}) << {shift};")
            else:
                a(f"    v |= (s.{fn_} as u32) & 0x{mask:X};")
        a("    v")
        a("}")
        a(f"pub fn unpack_{sname}(arg: u32) -> {sname} {{")
        a(f"    let mut s = {sname}::default();")
        shift = total
        for fn_, ft in fields:
            w = tw(ft); shift -= w; mask = (1 << w) - 1
            if shift:
                a(f"    s.{fn_} = ((arg >> {shift}) & 0x{mask:X}) as {ft};")
            else:
                a(f"    s.{fn_} = (arg & 0x{mask:X}) as {ft};")
        a("    s")
        a("}")
        a("")
    a("#[derive(Clone, Copy, PartialEq, Eq)]")
    a("#[repr(u32)]")
    a("pub enum Op {")
    for mth in methods:
        a(f"    {mth['name'].capitalize()} = {mth['op']},")
    a("}")
    a("impl Op { pub fn code(self) -> u32 { self as u32 } }")
    a("")
    for mth in methods:
        if mth["stop"]:
            continue
        params = mth["params"]
        total = sum(tw(t) for _, t in params)
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        a(f"pub fn args_{mth['name']}({sig}) -> u32 {{")
        a("    let mut v: u32 = 0;")
        shift = total
        for pn, pt in params:
            w = tw(pt); shift -= w; mask = (1 << w) - 1
            expr = (f"pack_{pt}({pn})" if is_struct(pt) else f"({pn} as u32)")
            if shift:
                a(f"    v |= ({expr} & 0x{mask:X}) << {shift};")
            else:
                a(f"    v |= {expr} & 0x{mask:X};")
        a("    v")
        a("}")
        tup = ", ".join(t for _, t in params)
        trail = "," if len(params) == 1 else ""
        a(f"pub fn split_{mth['name']}(arg: u32) -> ({tup}{trail}) {{")
        shift = total
        parts = []
        for pn, pt in params:
            w = tw(pt); shift -= w; mask = (1 << w) - 1
            raw = (f"((arg >> {shift}) & 0x{mask:X}) as u32" if shift else f"(arg & 0x{mask:X}) as u32")
            parts.append(f"unpack_{pt}({raw})" if is_struct(pt) else f"{raw} as {pt}")
        a(f"    ({', '.join(parts)}{trail})")
        a("}")
        a("")
    if errs:
        a("#[derive(Clone, Copy, PartialEq, Eq)]")
        a("#[repr(u8)]")
        a("pub enum Error {")
        for i, e in enumerate(errs, start=1):
            a(f"    {e} = {i},")
        a("}")
        a("")
    # Decode helper per return type.
    def dec(rt, word_expr):
        return f"unpack_{rt}({word_expr} as u32)" if is_struct(rt) else f"{word_expr} as {rt}"
    a("pub trait Client {")
    a("    fn rpc(&self, op: u32, arg: u32) -> u64;")
    for mth in methods:
        if mth["stop"]:
            a("    fn stop(&self) { let _ = self.rpc(Op::Stop.code(), 0); }")
            continue
        params = mth["params"]
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        call_args = ", ".join(pn for pn, _ in params)
        throws = mth.get("throws", [])
        rt = mth["ret"]
        if throws:
            a(f"    fn {mth['name']}(&self, {sig}) -> Result<{rt}, Error> {{")
            a(f"        let reply = self.rpc(Op::{mth['name'].capitalize()}.code(), args_{mth['name']}({call_args}));")
            a("        #[allow(unreachable_patterns)]")
            a("        match ::libeasy::reply_status(reply) {")
            a(f"            0 => Ok({dec(rt, '::libeasy::reply_value(reply)')}),")
            for i, e in enumerate(errs, start=1):
                a(f"            {i} => Err(Error::{e}),")
            a(f"            _ => Err(Error::{errs[0]}),")
            a("        }")
            a("    }")
        else:
            a(f"    fn {mth['name']}(&self, {sig}) -> {rt} {{")
            a(f"        let reply = self.rpc(Op::{mth['name'].capitalize()}.code(), args_{mth['name']}({call_args}));")
            a(f"        {dec(rt, 'reply')}")
            a("    }")
    a("}")
    a("")
    a("pub trait Server {")
    for mth in methods:
        if mth["stop"]:
            a("    fn stop(&mut self) {}")
            continue
        params = mth["params"]
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        throws = mth.get("throws", [])
        if throws:
            a(f"    fn {mth['name']}(&mut self, {sig}) -> Result<{mth['ret']}, Error>;")
        else:
            a(f"    fn {mth['name']}(&mut self, {sig}) -> {mth['ret']};")
    a("}")
    a("")
    a("pub fn dispatch<S: Server>(s: &mut S, op: u32, arg: u32) -> Option<u64> {")
    a("    match op {")
    for mth in methods:
        if mth["stop"]:
            a(f"        {mth['op']} => {{ s.stop(); None }},")
            continue
        call = ", ".join(f"t.{i}" for i in range(len(mth["params"])))
        throws = mth.get("throws", [])
        rt = mth["ret"]
        enc = lambda v: f"pack_{rt}({v}) as u64" if is_struct(rt) else f"({v} as u64)"
        if throws:
            a(f"        {mth['op']} => {{ let t = split_{mth['name']}(arg); let r = s.{mth['name']}({call}); Some(match r {{ Ok(v) => ::libeasy::reply_ok({enc('v')}), Err(e) => ::libeasy::reply_err(e as u8) }}) }},")
        else:
            a(f"        {mth['op']} => {{ let t = split_{mth['name']}(arg); Some({enc('s.' + mth['name'] + '(' + call + ')')}) }},")
    a("        _ => Some(::libeasy::reply_err(255)),")
    a("    }")
    a("}")
    return "\n".join(out) + "\n"


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: idlgen.py <in.idl> <out.rs>")
    text = open(sys.argv[1]).read()
    name, methods, structs = parse(text)
    open(sys.argv[2], "w").write(gen(name, methods, structs))
    print(f"[idlgen] {sys.argv[1]} -> {sys.argv[2]} ({len(methods)} methods)")


if __name__ == "__main__":
    main()