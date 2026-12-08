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
    m = re.search(r"interface\s+(\w+)\s*\{(.*?)\}", text, re.S)
    if not m:
        raise SystemExit("idlgen: no `interface NAME { ... }` found")
    name, body = m.group(1), m.group(2)
    methods = []
    for line in body.split(";"):
        line = line.strip()
        if not line or line.startswith("#") or line.startswith("//"):
            continue
        if line == "stop":
            methods.append({"name": "stop", "params": [], "ret": None, "stop": True})
            continue
        mm = re.match(r"(\w+)\s*\(([^)]*)\)\s*->\s*(u\d+)", line)
        if not mm:
            raise SystemExit(f"idlgen: bad method line: {line!r}")
        mname, plist, ret = mm.group(1), mm.group(2).strip(), mm.group(3)
        if ret not in W:
            raise SystemExit(f"idlgen: bad return type {ret}")
        params = []
        if plist:
            for p in plist.split(","):
                pn, pt = p.split(":")
                params.append((pn.strip(), pt.strip()))
                if pt.strip() not in W:
                    raise SystemExit(f"idlgen: bad param type {pt}")
        methods.append({"name": mname, "params": params, "ret": ret, "stop": False})
    # assign opcodes: stop -> 0, others -> 1..
    op = 1
    for mth in methods:
        if mth["stop"]:
            mth["op"] = 0
        else:
            mth["op"] = op
            op += 1
    return name, methods


def gen(name, methods):
    out = []
    a = out.append
    upper = name.upper()
    a(f"// AUTO-GENERATED from {name}.idl by idlgen — do not edit by hand.")
    a(f"// Shared RPC interface `{name}` (included by BOTH client and server).")
    a(f"// Self-contained: defines opcodes, arg codecs, Client/Server traits, dispatch.")
    a("")
    a(f"/// Interface version (bump on incompatible change; Cap'n-Proto-style).")
    a(f"pub const VERSION: u32 = 1;")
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
        total = sum(W[t] for _, t in params)
        if total > 32:
            raise SystemExit(f"idlgen: {mth['name']} params exceed 32 bits")
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        a(f"pub fn args_{mth['name']}({sig}) -> u32 {{")
        a("    let mut v: u32 = 0;")
        shift = total
        for pn, pt in params:
            w = W[pt]
            shift -= w
            mask = (1 << w) - 1
            if shift:
                a(f"    v |= (({pn} as u32) & 0x{mask:X}) << {shift};")
            else:
                a(f"    v |= ({pn} as u32) & 0x{mask:X};")
        a("    v")
        a("}")
        tup = ", ".join(t for _, t in params)
        trail = "," if len(params) == 1 else ""
        a(f"pub fn split_{mth['name']}(arg: u32) -> ({tup}{trail}) {{")
        shift = total
        parts = []
        for pn, pt in params:
            w = W[pt]
            shift -= w
            mask = (1 << w) - 1
            if shift:
                parts.append(f"((arg >> {shift}) & 0x{mask:X}) as {pt}")
            else:
                parts.append(f"(arg & 0x{mask:X}) as {pt}")
        a(f"    ({', '.join(parts)}{trail})")
        a("}")
        a("")
    a("/// Client: implement `rpc` (e.g. forward to a Session); methods are provided.")
    a("pub trait Client {")
    a("    fn rpc(&self, op: u32, arg: u32) -> u64;")
    for mth in methods:
        if mth["stop"]:
            a(f"    fn stop(&self) {{ let _ = self.rpc(Op::Stop.code(), 0); }}")
            continue
        params = mth["params"]
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        call_args = ", ".join(pn for pn, _ in params)
        a(f"    fn {mth['name']}(&self, {sig}) -> u64 {{ self.rpc(Op::{mth['name'].capitalize()}.code(), args_{mth['name']}({call_args})) }}")
    a("}")
    a("")
    a("/// Server: implement the typed handlers below.")
    a("pub trait Server {")
    for mth in methods:
        if mth["stop"]:
            a("    fn stop(&mut self) {}")
            continue
        params = mth["params"]
        sig = ", ".join(f"{pn}: {pt}" for pn, pt in params)
        a(f"    fn {mth['name']}(&mut self, {sig}) -> {mth['ret']};")
    a("}")
    a("")
    a("/// Dispatch one (op, arg) request to the server impl; None means stop.")
    a("pub fn dispatch<S: Server>(s: &mut S, op: u32, arg: u32) -> Option<u64> {")
    a("    match op {")
    for mth in methods:
        if mth["stop"]:
            a(f"        {mth['op']} => {{ s.stop(); None }},")
        else:
            call_args = ", ".join(pn for pn, _ in mth["params"])
            call = ", ".join(f"t.{i}" for i in range(len(mth["params"])))
            a(f"        {mth['op']} => {{ let t = split_{mth['name']}(arg); Some(s.{mth['name']}({call}) as u64) }},")
    a("        _ => Some(u64::MAX),")
    a("    }")
    a("}")
    return "\n".join(out) + "\n"


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: idlgen.py <in.idl> <out.rs>")
    text = open(sys.argv[1]).read()
    name, methods = parse(text)
    open(sys.argv[2], "w").write(gen(name, methods))
    print(f"[idlgen] {sys.argv[1]} -> {sys.argv[2]} ({len(methods)} methods)")


if __name__ == "__main__":
    main()