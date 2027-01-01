#![allow(clippy::collapsible_if, clippy::collapsible_else_if, clippy::too_many_arguments, clippy::type_complexity)]
// SPDX-License-Identifier: Apache-2.0
//! Multi-Backend GPU Acceleration Suite (`L1` / `L2` / `L3`):
//!
//! - **L2 (`apple-cross-core gpu-compile`) — Expanded C99 + Full Apple `arm64` Objective-C Subset**:
//!   Compiles C99 and Objective-C directly into 64-bit Apple Silicon (`arm64`) `MH_OBJECT` Mach-O `.o`
//!   files linkable via `ld64.lld` against `MacOSX.sdk` / `iPhoneOS.sdk` (`-lSystem -lobjc -framework Foundation`).
//!   Supported language surface:
//!     * Preprocessor: line continuations `\`, object-like & **function-like `#define F(a, b) ...` macros**,
//!       `#ifdef` / `#ifndef` / `#if` (`defined(...)`, boolean & integer math) / `#elif` / `#else` / `#endif`,
//!       and `#pragma once` / `#import` deduplicated local `"..."` header inlining.
//!     * Types & Layouts: `void`, signed & unsigned `8/16/32/64`-bit integers (`char`, `short`, `int`, `long`,
//!       `int8_t..uint64_t`, `size_t`, `BOOL`, `NSInteger`, `NSUInteger`), pointers `T*`, fixed-size arrays
//!       `T[N]` & `T[] = {...}`, `enum` / `typedef enum`, **`struct` / `typedef struct`** with exact Darwin
//!       AAPCS64 natural alignment (`.` and `->` member access, struct assignment & initializers), and `sizeof`.
//!     * Storage: stack locals/arrays/structs, **`__DATA,__data` global & `static` variables/arrays/structs**
//!       (including pointer-relocated global string initializers `const char *g = "hi";`), `__TEXT,__cstring`.
//!     * Control Flow & Operators: `if/else`, `while`, **`do/while`**, `for` (multi-decl & comma steps),
//!       **`switch / case / default`** (with C99 fallthrough & `break`), `continue`, `return`, ternary `?:`,
//!       short-circuit `&&`/`||`, bitwise/shift/relational/arithmetic (signed `SDIV`/`ASRV` & unsigned
//!       `UDIV`/`LSRV`), compound assignments, prefix/postfix `++`/`--`, casts, and **address-of `&lval`**.
//!     * **Full Apple `arm64` Non-Fragile Objective-C Class & Message ABI**:
//!       `@interface Cls : Super { ivars }`, **`@property` automatic `_ivar` + getter/setter synthesis**,
//!       `@implementation Cls` (`-` instance & `+` class methods), non-fragile `_OBJC_IVAR_$_Cls._ivar`
//!       lvalue access (`_ivar` & `self->_ivar`), Objective-C property dot-syntax (`self.prop = v`),
//!       **`[super init]` via `_objc_msgSendSuper2`**, `[Receiver sel:arg]`, `@"..."`, `@selector(...)`,
//!       and full Mach-O `__DATA,__objc_data` / `__objc_const` / `__objc_ivar` / `__objc_classlist` emission!
//!
//! - **L3 (`gpu-swift-scan`, `gpu-hybrid-compile`, `gpu-bench`)**:
//!   Swift `import` & macro-trigger topological wave planner + mixed GPU (C99/ObjC) + Clang (`Auto-Multi-PCH`
//!   C++20/ObjC++/FP) dual-lane compiler with automatic Fail-Open routing.

use crate::auto_pch::{run_plan_pch, CompileUnitSpec, PlanPchConfig};
use core_macho::gpu_runtime::{GpuBackendPref, GpuEngine};
use core_macho::macho::{
    PLATFORM_IOS, PLATFORM_IOSSIMULATOR, PLATFORM_MACCATALYST, PLATFORM_MACOS, PLATFORM_TVOS,
    PLATFORM_TVOSSIMULATOR, PLATFORM_WATCHOS, PLATFORM_WATCHOSSIMULATOR, PLATFORM_XROS,
    PLATFORM_XROSSIMULATOR,
};
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

// ============================================================================
// L2 Configuration & Report Types
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuCompileConfig {
    pub input: PathBuf,
    pub output: PathBuf,
    #[serde(default = "default_platform_str")]
    pub platform: String,
    #[serde(default = "default_deployment_target")]
    pub deployment_target: String,
    #[serde(default)]
    pub include_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub defines: Vec<String>,
    #[serde(default = "default_backend_str")]
    pub gpu_backend: String,
}

fn default_platform_str() -> String {
    "macos".to_string()
}

fn default_deployment_target() -> String {
    "15.0".to_string()
}

fn default_backend_str() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuCompileReport {
    pub ok: bool,
    pub input: String,
    pub output: String,
    pub backend_used: String,
    pub platform_id: u32,
    pub functions_compiled: usize,
    pub dead_static_functions_pruned: usize,
    pub objc_classes_registered: usize,
    pub globals_emitted: usize,
    pub ir_ops_encoded: usize,
    pub text_bytes: usize,
    pub objc_selectors_emitted: usize,
    pub cstrings_emitted: usize,
    pub relocations_emitted: usize,
    pub object_bytes: usize,
    pub elapsed_ms: f64,
}

// ============================================================================
// Stage 0: Fast Preprocessor (Object & Function-Like `#define`, `#if/#elif`, `#import`)
// ============================================================================

#[derive(Debug, Clone)]
enum MacroDef {
    Object(String),
    Func {
        params: Vec<String>,
        variadic_name: Option<String>,
        body: String,
    },
}

fn parse_define_arg(raw: &str) -> (String, String) {
    if let Some((k, v)) = raw.split_once('=') {
        (k.trim().to_string(), v.trim().to_string())
    } else {
        (raw.trim().to_string(), "1".to_string())
    }
}

fn fold_backslash_continuations(src: &str) -> String {
    if !src.contains('\\') {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        let trimmed_cr = line.strip_suffix('\r').unwrap_or(line);
        if let Some(prefix) = trimmed_cr.strip_suffix('\\') {
            out.push_str(prefix);
            out.push(' ');
        } else {
            out.push_str(trimmed_cr);
            out.push('\n');
        }
    }
    out
}

fn strip_trailing_line_comment(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut in_s = false;
    let mut in_c = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_s {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_s = false;
            }
        } else if in_c {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_c = false;
            }
        } else if b == b'"' {
            in_s = true;
        } else if b == b'\'' {
            in_c = true;
        } else if b == b'/' && i + 1 < bytes.len() && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*') {
            return &s[..i];
        }
        i += 1;
    }
    s
}

fn eval_pp_cond_expr(expr: &str, macros: &HashMap<String, MacroDef>) -> bool {
    // Handle `||`
    if let Some((lhs, rhs)) = split_top_level_binop(expr, "||") {
        return eval_pp_cond_expr(lhs, macros) || eval_pp_cond_expr(rhs, macros);
    }
    if let Some((lhs, rhs)) = split_top_level_binop(expr, "&&") {
        return eval_pp_cond_expr(lhs, macros) && eval_pp_cond_expr(rhs, macros);
    }
    let t = expr.trim();
    if let Some(rest) = t.strip_prefix('!') {
        return !eval_pp_cond_expr(rest, macros);
    }
    if let Some(inner) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        if has_matching_outer_parens(t) {
            return eval_pp_cond_expr(inner, macros);
        }
    }
    if let Some(rest) = t.strip_prefix("defined") {
        let r = rest.trim();
        let sym = if r.starts_with('(') && r.ends_with(')') {
            r[1..r.len() - 1].trim()
        } else {
            r.split_whitespace().next().unwrap_or("")
        };
        return macros.contains_key(sym);
    }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((l, r)) = split_top_level_binop(t, op) {
            let lv = eval_pp_int_atom(l, macros);
            let rv = eval_pp_int_atom(r, macros);
            return match op {
                "==" => lv == rv,
                "!=" => lv != rv,
                "<=" => lv <= rv,
                ">=" => lv >= rv,
                "<" => lv < rv,
                ">" => lv > rv,
                _ => false,
            };
        }
    }
    eval_pp_int_atom(t, macros) != 0
}

fn has_matching_outer_parens(s: &str) -> bool {
    let mut depth = 0i32;
    for (i, ch) in s.char_indices() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 && i + 1 < s.len() {
                return false;
            }
        }
    }
    depth == 0
}

fn split_top_level_binop<'a>(s: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    let bytes = s.as_bytes();
    let op_b = op.as_bytes();
    let mut depth = 0i32;
    let mut i = 0usize;
    while i + op_b.len() <= bytes.len() {
        if bytes[i] == b'(' {
            depth += 1;
        } else if bytes[i] == b')' {
            depth -= 1;
        } else if depth == 0 && &bytes[i..i + op_b.len()] == op_b {
            // Avoid matching `<` in `<=` or `=` in `==`
            if (op == "<" || op == ">") && i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                i += 2;
                continue;
            }
            return Some((&s[..i], &s[i + op_b.len()..]));
        }
        i += 1;
    }
    None
}

fn eval_pp_int_atom(raw: &str, macros: &HashMap<String, MacroDef>) -> i64 {
    let expanded = expand_macros_multi(raw.trim(), macros);
    let t = expanded
        .trim()
        .trim_end_matches(['u', 'U', 'l', 'L'].as_slice());
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).unwrap_or(0)
    } else {
        t.parse::<i64>().unwrap_or(0)
    }
}

struct PpCondFrame {
    parent_active: bool,
    branch_taken: bool,
    currently_active: bool,
}

fn seed_builtin_c99_macros(macros: &mut HashMap<String, MacroDef>) {
    for (k, v) in [
        ("NULL", "((void*)0)"),
        ("true", "1"),
        ("false", "0"),
        ("__bool_true_false_are_defined", "1"),
        ("noreturn", ""),
        ("_Noreturn", ""),
        ("INT8_MAX", "127"),
        ("INT16_MAX", "32767"),
        ("INT8_MIN", "(-128)"),
        ("INT16_MIN", "(-32768)"),
        ("INT32_MAX", "2147483647"),
        ("INT32_MIN", "(-2147483647 - 1)"),
        ("INT64_MAX", "9223372036854775807LL"),
        ("INT64_MIN", "(-9223372036854775807LL - 1LL)"),
        ("UINT64_MAX", "18446744073709551615ULL"),
        ("SCHAR_MAX", "127"),
        ("SCHAR_MIN", "(-128)"),
        ("UCHAR_MAX", "255U"),
        ("SHRT_MAX", "32767"),
        ("SHRT_MIN", "(-32768)"),
        ("USHRT_MAX", "65535U"),
        ("LLONG_MAX", "9223372036854775807LL"),
        ("LLONG_MIN", "(-9223372036854775807LL - 1LL)"),
        ("ULLONG_MAX", "18446744073709551615ULL"),
        ("UINT8_MAX", "255U"),
        ("UINT16_MAX", "65535U"),
        ("UINT32_MAX", "4294967295U"),
        ("SIZE_MAX", "18446744073709551615ULL"),
        ("CHAR_BIT", "8"),
        ("INT_MAX", "2147483647"),
        ("INT_MIN", "(-2147483647 - 1)"),
        ("UINT_MAX", "4294967295U"),
        ("LONG_MAX", "9223372036854775807L"),
        ("ULONG_MAX", "18446744073709551615UL"),
        ("PRId64", r#""lld""#),
        ("PRIi64", r#""lli""#),
        ("PRIu64", r#""llu""#),
        ("PRIx64", r#""llx""#),
        ("PRIX64", r#""llX""#),
        ("PRId32", r#""d""#),
        ("PRIu32", r#""u""#),
        ("PRIx32", r#""x""#),
        ("PRIX32", r#""X""#),
        ("PRIdMAX", r#""lld""#),
        ("PRIuMAX", r#""llu""#),
        ("PRIdPTR", r#""ld""#),
        ("PRIuPTR", r#""lu""#),
        ("PRIxPTR", r#""lx""#),
        ("__arm64__", "1"),
        ("__aarch64__", "1"),
        ("__APPLE__", "1"),
        ("__MACH__", "1"),
        ("__LITTLE_ENDIAN__", "1"),
        ("__LP64__", "1"),
        ("__STDC__", "1"),
        ("__STDC_VERSION__", "199901L"),
        ("__FILE__", r#""<gpu_cc>""#),
        ("__LINE__", "1"),
        ("EOF", "(-1)"),
        ("SEEK_SET", "0"),
        ("SEEK_CUR", "1"),
        ("SEEK_END", "2"),
        ("STDIN_FILENO", "0"),
        ("STDOUT_FILENO", "1"),
        ("STDERR_FILENO", "2"),
        ("stdin", "__stdinp"),
        ("stdout", "__stdoutp"),
        ("stderr", "__stderrp"),
        ("errno", "(*__error())"),
        ("va_end", "__ac_va_end"),
    ] {
        macros
            .entry(k.to_string())
            .or_insert_with(|| MacroDef::Object(v.to_string()));
    }
    macros
        .entry("assert".to_string())
        .or_insert_with(|| MacroDef::Func {
            params: vec!["__e".to_string()],
            variadic_name: None,
            body: "((void)0)".to_string(),
        });
    macros
        .entry("offsetof".to_string())
        .or_insert_with(|| MacroDef::Func {
            params: vec!["__T".to_string(), "__m".to_string()],
            variadic_name: None,
            body: "((size_t)&(((__T*)0)->__m))".to_string(),
        });
}

fn preprocess_fast(
    src: &str,
    src_dir: Option<&Path>,
    include_dirs: &[PathBuf],
    cli_defines: &[String],
) -> Result<String, String> {
    let mut macros: HashMap<String, MacroDef> = HashMap::new();
    seed_builtin_c99_macros(&mut macros);
    for (k, v) in [
        ("NULL", "0"),
        ("nil", "0"),
        ("Nil", "0"),
        ("YES", "1"),
        ("NO", "0"),
        ("TRUE", "1"),
        ("FALSE", "0"),
        ("true", "1"),
        ("false", "0"),
        ("__arm64__", "1"),
        ("__aarch64__", "1"),
        ("__APPLE__", "1"),
        ("__MACH__", "1"),
        ("__LP64__", "1"),
        ("__LITTLE_ENDIAN__", "1"),
        ("__STDC__", "1"),
        ("__STDC_VERSION__", "199901L"),
        ("__GNUC__", "4"),
        ("CHAR_BIT", "8"),
        ("INT8_MAX", "127"),
        ("INT16_MAX", "32767"),
        ("INT32_MAX", "2147483647"),
        ("INT_MAX", "2147483647"),
        ("INT_MIN", "(-2147483647 - 1)"),
        ("INT32_MIN", "(-2147483647 - 1)"),
        ("UINT8_MAX", "255U"),
        ("UINT16_MAX", "65535U"),
        ("UINT32_MAX", "4294967295U"),
        ("UINT_MAX", "4294967295U"),
        ("INT64_MAX", "9223372036854775807L"),
        ("LONG_MAX", "9223372036854775807L"),
        ("SSIZE_MAX", "9223372036854775807L"),
        ("UINT64_MAX", "18446744073709551615UL"),
        ("ULONG_MAX", "18446744073709551615UL"),
        ("SIZE_MAX", "18446744073709551615UL"),
        ("EOF", "(-1)"),
        ("EXIT_SUCCESS", "0"),
        ("EXIT_FAILURE", "1"),
        ("NS_ASSUME_NONNULL_BEGIN", ""),
        ("NS_ASSUME_NONNULL_END", ""),
        ("nullable", ""),
        ("nonnull", ""),
        ("_Nullable", ""),
        ("_Nonnull", ""),
        ("__nullable", ""),
        ("__nonnull", ""),
    ] {
        macros.insert(k.to_string(), MacroDef::Object(v.to_string()));
    }
    macros.insert(
        "assert".to_string(),
        MacroDef::Func {
            params: vec!["__cond".to_string()],
            variadic_name: None,
            body: "((void)0)".to_string(),
        },
    );
    for d in cli_defines {
        let (k, v) = parse_define_arg(d);
        if !k.is_empty() {
            macros.insert(k, MacroDef::Object(v));
        }
    }
    let mut included_once: HashSet<PathBuf> = HashSet::new();
    preprocess_inner(src, src_dir, include_dirs, &mut macros, &mut included_once, 0)
}

fn preprocess_inner(
    raw_src: &str,
    src_dir: Option<&Path>,
    include_dirs: &[PathBuf],
    macros: &mut HashMap<String, MacroDef>,
    included_once: &mut HashSet<PathBuf>,
    depth: usize,
) -> Result<String, String> {
    let folded = fold_backslash_continuations(raw_src);
    let mut out = String::with_capacity(folded.len() + 64);
    let mut cond_stack: Vec<PpCondFrame> = Vec::new();

    let all_lines: Vec<&str> = folded.lines().collect();
    let mut line_idx = 0usize;
    let mut in_block_comment = false;
    while line_idx < all_lines.len() {
        let raw_line = all_lines[line_idx];
        line_idx += 1;
        let trimmed = raw_line.trim_start();
        let active = cond_stack.last().is_none_or(|f| f.currently_active);

        if !in_block_comment {
            if let Some(rest_hash) = trimmed.strip_prefix('#') {
            let directive_line = strip_trailing_line_comment(rest_hash).trim();
            if let Some(sym) = directive_line.strip_prefix("ifdef ") {
                let name = sym.split_whitespace().next().unwrap_or("");
                let cond = active && macros.contains_key(name);
                cond_stack.push(PpCondFrame {
                    parent_active: active,
                    branch_taken: cond,
                    currently_active: cond,
                });
                out.push('\n');
                continue;
            }
            if let Some(sym) = directive_line.strip_prefix("ifndef ") {
                let name = sym.split_whitespace().next().unwrap_or("");
                let cond = active && !macros.contains_key(name);
                cond_stack.push(PpCondFrame {
                    parent_active: active,
                    branch_taken: cond,
                    currently_active: cond,
                });
                out.push('\n');
                continue;
            }
            if let Some(expr) = directive_line.strip_prefix("if ") {
                let cond = active && eval_pp_cond_expr(expr, macros);
                cond_stack.push(PpCondFrame {
                    parent_active: active,
                    branch_taken: cond,
                    currently_active: cond,
                });
                out.push('\n');
                continue;
            }
            if let Some(expr) = directive_line.strip_prefix("elif ") {
                if let Some(top) = cond_stack.last_mut() {
                    if !top.parent_active || top.branch_taken {
                        top.currently_active = false;
                    } else {
                        let cond = eval_pp_cond_expr(expr, macros);
                        top.currently_active = cond;
                        if cond {
                            top.branch_taken = true;
                        }
                    }
                }
                out.push('\n');
                continue;
            }
            if directive_line == "else" || directive_line.starts_with("else ") {
                if let Some(top) = cond_stack.last_mut() {
                    top.currently_active = top.parent_active && !top.branch_taken;
                    top.branch_taken = true;
                }
                out.push('\n');
                continue;
            }
            if directive_line.starts_with("endif") {
                let _ = cond_stack.pop();
                out.push('\n');
                continue;
            }
            if !active {
                out.push('\n');
                continue;
            }

            if let Some(def_rest) = directive_line.strip_prefix("define ") {
                let def_trim = def_rest.trim();
                let ident_end = def_trim
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(def_trim.len());
                if ident_end > 0 {
                    let name = &def_trim[..ident_end];
                    let after = &def_trim[ident_end..];
                    if let Some(after_lp) = after.strip_prefix('(') {
                        let Some(rp) = after_lp.find(')') else {
                            return Err(format!("Unterminated function-like macro `{name}(`"));
                        };
                        let param_str = &after_lp[..rp];
                        let mut params: Vec<String> = Vec::new();
                        let mut variadic_name: Option<String> = None;
                        for raw_p in param_str.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                            if raw_p == "..." {
                                variadic_name = Some("__VA_ARGS__".to_string());
                            } else if let Some(named_va) = raw_p.strip_suffix("...") {
                                let nm = named_va.trim();
                                variadic_name = Some(if nm.is_empty() {
                                    "__VA_ARGS__".to_string()
                                } else {
                                    nm.to_string()
                                });
                            } else {
                                params.push(raw_p.to_string());
                            }
                        }
                        let body = after_lp[rp + 1..].trim().to_string();
                        macros.insert(
                            name.to_string(),
                            MacroDef::Func {
                                params,
                                variadic_name,
                                body,
                            },
                        );
                    } else {
                        macros.insert(name.to_string(), MacroDef::Object(after.trim().to_string()));
                    }
                }
                out.push('\n');
                continue;
            }
            if let Some(undef_rest) = directive_line.strip_prefix("undef ") {
                let name = undef_rest.split_whitespace().next().unwrap_or("");
                macros.remove(name);
                out.push('\n');
                continue;
            }
            if directive_line.starts_with("error ") || directive_line == "error" {
                return Err(format!("Preprocessor #{directive_line} routed to Clang lane"));
            }
            let is_import = directive_line.starts_with("import ");
            if let Some(inc_rest) = directive_line
                .strip_prefix("include ")
                .or_else(|| directive_line.strip_prefix("import "))
            {
                let inc_trim = inc_rest.trim();
                if let Some(after_q) = inc_trim.strip_prefix('"') {
                    if depth >= 24 {
                        return Err("Header #include nesting depth >= 24 routed to Clang lane".to_string());
                    }
                    let Some(end_q) = after_q.find('"') else {
                        return Err(format!("Malformed quoted #include `{inc_trim}`"));
                    };
                    let rel = &after_q[..end_q];
                    let mut resolved: Option<PathBuf> = None;
                    if let Some(sd) = src_dir {
                        let cand = sd.join(rel);
                        if cand.is_file() {
                            resolved = Some(cand);
                        }
                    }
                    if resolved.is_none() {
                        for idir in include_dirs {
                            let cand = idir.join(rel);
                            if cand.is_file() {
                                resolved = Some(cand);
                                break;
                            }
                        }
                    }
                    let Some(hdr_path) = resolved else {
                        return Err(format!(
                            "Unresolved local header '{rel}' routed to Auto-Multi-PCH + Clang lane"
                        ));
                    };
                    let canon = fs::canonicalize(&hdr_path).unwrap_or_else(|_| hdr_path.clone());
                    if !included_once.contains(&canon) {
                        let hdr_txt = fs::read_to_string(&hdr_path).map_err(|e| {
                            format!("Failed reading header {}: {e}", hdr_path.display())
                        })?;
                        if is_import || hdr_txt.contains("#pragma once") {
                            included_once.insert(canon);
                        }
                        let inlined = preprocess_inner(
                            &hdr_txt,
                            hdr_path.parent(),
                            include_dirs,
                            macros,
                            included_once,
                            depth + 1,
                        )?;
                        out.push_str(&inlined);
                    }
                    out.push('\n');
                    continue;
                } else if let Some(after_lt) = inc_trim.strip_prefix('<') {
                    let Some(end_gt) = after_lt.find('>') else {
                        return Err(format!("Malformed angled #include `{inc_trim}`"));
                    };
                    let rel = after_lt[..end_gt].trim();
                    // 1) Check non-SDK project `-I` directories first (e.g. `<mylib/foo.h>` in CMake `-Iinclude`)
                    let mut project_hdr: Option<PathBuf> = None;
                    for idir in include_dirs {
                        if !is_system_sdk_include_dir(idir) {
                            let cand = idir.join(rel);
                            if cand.is_file() {
                                project_hdr = Some(cand);
                                break;
                            }
                        }
                    }
                    if let Some(hdr_path) = project_hdr {
                        if depth >= 24 {
                            return Err("Header #include nesting depth >= 24 routed to Clang lane".to_string());
                        }
                        let canon = fs::canonicalize(&hdr_path).unwrap_or_else(|_| hdr_path.clone());
                        if !included_once.contains(&canon) {
                            let hdr_txt = fs::read_to_string(&hdr_path).map_err(|e| {
                                format!("Failed reading project header {}: {e}", hdr_path.display())
                            })?;
                            if is_import || hdr_txt.contains("#pragma once") {
                                included_once.insert(canon);
                            }
                            let inlined = preprocess_inner(
                                &hdr_txt,
                                hdr_path.parent(),
                                include_dirs,
                                macros,
                                included_once,
                                depth + 1,
                            )?;
                            out.push_str(&inlined);
                        }
                        out.push('\n');
                        continue;
                    }
                    // 2) Pure-C99 standard header shim whitelist (`<stdint.h>`, `<string.h>`, `<stdlib.h>`, `<math.h>`, etc.)
                    if is_whitelisted_pure_c99_header(rel) {
                        out.push('\n');
                        continue;
                    }
                    // 3) Strict Fail-Open: any Apple framework/system/SIMD/varargs header MUST route to Clang + Auto-Multi-PCH!
                    return Err(format!(
                        "System/framework header <{rel}> routed to Auto-Multi-PCH + Clang lane"
                    ));
                } else {
                    return Err(format!(
                        "Computed macro #include `{inc_trim}` routed to Auto-Multi-PCH + Clang lane"
                    ));
                }
            }
                out.push('\n');
                continue;
            }
        }

        if !active {
            advance_block_comment_state(raw_line, &mut in_block_comment);
            out.push('\n');
            continue;
        }

        let started_in_comment = in_block_comment;
        advance_block_comment_state(raw_line, &mut in_block_comment);
        if started_in_comment || in_block_comment {
            out.push_str(raw_line);
            out.push('\n');
            continue;
        }

        let mut merged_line = raw_line.to_string();
        let mut joined_any = false;
        let mut guard = 0usize;
        while guard < 32
            && line_idx < all_lines.len()
            && has_unclosed_func_macro_call(&merged_line, macros)
        {
            let nxt = all_lines[line_idx];
            if nxt.trim_start().starts_with('#') {
                break;
            }
            advance_block_comment_state(nxt, &mut in_block_comment);
            merged_line.push('\n');
            merged_line.push_str(nxt);
            line_idx += 1;
            guard += 1;
            joined_any = true;
        }
        let _ = joined_any;
        out.push_str(&expand_macros_multi(&merged_line, macros));
        out.push('\n');
    }
    Ok(out)
}

fn is_system_sdk_include_dir(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.contains(".sdk/")
        || s.contains(".sdk\\")
        || s.ends_with(".sdk")
        || s.contains("System/Library/Frameworks")
        || s.contains("System\\Library\\Frameworks")
        || s == "/usr/include"
        || s.starts_with("/usr/include/")
        || s.starts_with("/usr/lib/llvm")
}

fn is_whitelisted_pure_c99_header(rel: &str) -> bool {
    matches!(
        rel,
        "stdint.h"
            | "stddef.h"
            | "stdbool.h"
            | "stdarg.h"
            | "stdnoreturn.h"
            | "limits.h"
            | "inttypes.h"
            | "string.h"
            | "strings.h"
            | "stdlib.h"
            | "ctype.h"
            | "math.h"
            | "float.h"
            | "assert.h"
            | "errno.h"
            | "time.h"
            | "sys/types.h"
            | "sys/stat.h"
            | "sys/time.h"
            | "sys/wait.h"
            | "libgen.h"
            | "unistd.h"
            | "fcntl.h"
            | "signal.h"
            | "locale.h"
            | "wchar.h"
            | "wctype.h"
            | "stdio.h"
    )
}

fn advance_block_comment_state(line: &str, in_block: &mut bool) {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_s = false;
    let mut in_c = false;
    while i < bytes.len() {
        if *in_block {
            if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                *in_block = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_s {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_s = false;
            }
            i += 1;
            continue;
        }
        if in_c {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if bytes[i] == b'\'' {
                in_c = false;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            *in_block = true;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            in_s = true;
        } else if bytes[i] == b'\'' {
            in_c = true;
        }
        i += 1;
    }
}

fn has_unclosed_func_macro_call(line: &str, macros: &HashMap<String, MacroDef>) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_s = false;
    let mut in_c = false;
    while i < bytes.len() {
        let b = bytes[i];
        if !in_s && !in_c {
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
        }
        if in_s {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_s = false;
            }
            i += 1;
            continue;
        }
        if in_c {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_c = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_s = true;
            i += 1;
            continue;
        }
        if b == b'\'' {
            in_c = true;
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let s = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &line[s..i];
            if matches!(macros.get(ident), Some(MacroDef::Func { .. })) {
                let mut ws = i;
                while ws < bytes.len() && bytes[ws].is_ascii_whitespace() {
                    ws += 1;
                }
                if ws < bytes.len() && bytes[ws] == b'(' && parse_macro_call_args(&line[ws..]).is_none() {
                    return true;
                }
            }
            continue;
        }
        i += 1;
    }
    false
}

fn expand_macros_multi(line: &str, macros: &HashMap<String, MacroDef>) -> String {
    let mut cur = line.to_string();
    for _ in 0..8 {
        let (nxt, changed) = expand_macros_once(&cur, macros);
        if !changed {
            return collapse_token_pasting(&nxt);
        }
        cur = nxt;
    }
    cur
}

fn expand_macros_once(line: &str, macros: &HashMap<String, MacroDef>) -> (String, bool) {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut changed = false;
    let mut i = 0;
    let mut in_str = false;
    let mut in_chr = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if in_chr {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_chr = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'\'' {
            in_chr = true;
            out.push('\'');
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            out.push_str(&line[i..]);
            break;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &line[start..i];
            match macros.get(ident) {
                Some(MacroDef::Object(rep)) => {
                    if rep != ident {
                        out.push_str(rep);
                        changed = true;
                    } else {
                        out.push_str(ident);
                    }
                }
                Some(MacroDef::Func {
                    params,
                    variadic_name,
                    body,
                }) => {
                    let mut ws = i;
                    while ws < bytes.len() && bytes[ws].is_ascii_whitespace() {
                        ws += 1;
                    }
                    if ws < bytes.len() && bytes[ws] == b'(' {
                        if let Some((args, after_rp)) = parse_macro_call_args(&line[ws..]) {
                            let empty_single = args.len() == 1 && args[0].trim().is_empty();
                            if let Some(va_nm) = variadic_name {
                                let actual_cnt = if empty_single && params.is_empty() { 0 } else { args.len() };
                                if actual_cnt >= params.len() {
                                    let mut bind = HashMap::new();
                                    for (p, a) in params.iter().zip(args.iter()) {
                                        bind.insert(p.as_str(), a.trim());
                                    }
                                    let va_joined = if actual_cnt > params.len() {
                                        args[params.len()..]
                                            .iter()
                                            .map(|s| s.trim())
                                            .collect::<Vec<_>>()
                                            .join(", ")
                                    } else {
                                        String::new()
                                    };
                                    bind.insert(va_nm.as_str(), va_joined.as_str());
                                    let mut adj_body = body.clone();
                                    if va_joined.is_empty() {
                                        adj_body = adj_body
                                            .replace(&format!(", ##{va_nm}"), "")
                                            .replace(&format!(",##{va_nm}"), "")
                                            .replace(&format!(", ## {va_nm}"), "");
                                    }
                                    out.push_str(&substitute_macro_params(&adj_body, &bind));
                                    i = ws + after_rp;
                                    changed = true;
                                    continue;
                                }
                            } else if args.len() == params.len() || (params.is_empty() && empty_single) {
                                let mut bind = HashMap::new();
                                for (p, a) in params.iter().zip(args.iter()) {
                                    bind.insert(p.as_str(), a.trim());
                                }
                                out.push_str(&substitute_macro_params(body, &bind));
                                i = ws + after_rp;
                                changed = true;
                                continue;
                            }
                        }
                    }
                    out.push_str(ident);
                }
                None => out.push_str(ident),
            }
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    (out, changed)
}

fn parse_macro_call_args(s: &str) -> Option<(Vec<String>, usize)> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut args = Vec::new();
    let mut depth = 0i32;
    let mut in_s = false;
    let mut cur_start = 1usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_s {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_s = false;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        } else if b == b'"' {
            in_s = true;
        } else if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                args.push(s[cur_start..i].to_string());
                return Some((args, i + 1));
            }
        } else if b == b',' && depth == 1 {
            args.push(s[cur_start..i].to_string());
            cur_start = i + 1;
        }
        i += 1;
    }
    None
}

fn stringify_macro_arg(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut s = String::with_capacity(trimmed.len() + 4);
    s.push('"');
    let mut prev_ws = false;
    let mut in_str = false;
    let bytes = trimmed.as_bytes();
    let mut k = 0usize;
    while k < bytes.len() {
        let ch = bytes[k];
        if in_str {
            if ch == b'\\' && k + 1 < bytes.len() {
                s.push_str("\\\\");
                if bytes[k + 1] == b'"' || bytes[k + 1] == b'\\' {
                    s.push('\\');
                }
                s.push(bytes[k + 1] as char);
                k += 2;
                continue;
            }
            if ch == b'"' {
                in_str = false;
                s.push_str("\\\"");
                k += 1;
                continue;
            }
            s.push(ch as char);
            k += 1;
            continue;
        }
        if ch == b'"' {
            in_str = true;
            prev_ws = false;
            s.push_str("\\\"");
            k += 1;
            continue;
        }
        if ch == b'\\' {
            prev_ws = false;
            s.push_str("\\\\");
            k += 1;
            continue;
        }
        if ch.is_ascii_whitespace() {
            if !prev_ws {
                s.push(' ');
                prev_ws = true;
            }
            k += 1;
            continue;
        }
        prev_ws = false;
        s.push(ch as char);
        k += 1;
    }
    s.push('"');
    s
}

fn collapse_token_pasting(input: &str) -> String {
    if !input.contains("##") {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_s = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_s {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_s = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_s = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'#' && i + 1 < bytes.len() && bytes[i + 1] == b'#' {
            while out.ends_with([' ', '\t']) {
                out.pop();
            }
            i += 2;
            while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    out
}

fn substitute_macro_params(body: &str, bind: &HashMap<&str, &str>) -> String {
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len() + 24);
    let mut i = 0usize;
    let mut in_s = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_s {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_s = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_s = true;
            out.push('"');
            i += 1;
            continue;
        }
        // Handle `##` token-pasting marker cleanly before `#param` stringification!
        if b == b'#' && i + 1 < bytes.len() && bytes[i + 1] == b'#' {
            out.push_str("##");
            i += 2;
            continue;
        }
        // Handle `#param` stringification!
        if b == b'#' {
            let mut j = i + 1;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            if j < bytes.len() && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_') {
                let s = j;
                j += 1;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                let id = &body[s..j];
                if let Some(&rep) = bind.get(id) {
                    out.push_str(&stringify_macro_arg(rep));
                    i = j;
                    continue;
                }
            }
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let s = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let id = &body[s..i];
            if let Some(&rep) = bind.get(id) {
                out.push_str(rep.trim());
            } else {
                out.push_str(id);
            }
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    collapse_token_pasting(&out)
}

// ============================================================================
// Stage 2: Flat Arena Tokenizer & `O(1)` Brace-Jump Structural Index (`pair_match[]`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    AtIdent(String),
    Int { val: i64, unsigned: bool },
    Float { bits_f64: u64, is_f32: bool },
    Str(Vec<u8>),
    ObjcStr(Vec<u8>),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Colon,
    Question,
    Dot,
    Ellipsis,
    Arrow,
    Tilde,
    Bang,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Assign,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Shl,
    Shr,
    AmpAmp,
    PipePipe,
    PlusPlus,
    MinusMinus,
}

fn unescape_c_bytes(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'\\' && i + 1 < raw.len() {
            let nxt = raw[i + 1];
            let decoded = match nxt {
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                b'0' => 0,
                b'\\' => b'\\',
                b'"' => b'"',
                b'\'' => b'\'',
                other => other,
            };
            out.push(decoded);
            i += 2;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

struct IndexedTokens {
    tokens: Vec<Tok>,
    pair_match: Vec<usize>,
}

fn tokenize_and_index(original: &[u8], masked: &[u8]) -> Result<IndexedTokens, String> {
    let mut tokens = Vec::with_capacity(masked.len() / 3 + 16);
    let mut i = 0usize;
    let n = masked.len();

    while i < n {
        let b = masked[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        if b == b'@' {
            if i + 1 < n && masked[i + 1] == b'"' {
                let open_q = i + 1;
                let Some(rel_close) = masked[open_q + 1..].iter().position(|&c| c == b'"') else {
                    return Err("Unterminated Objective-C @\"...\" string literal".to_string());
                };
                let close_q = open_q + 1 + rel_close;
                tokens.push(Tok::ObjcStr(unescape_c_bytes(&original[open_q + 1..close_q])));
                i = close_q + 1;
                continue;
            }
            let start = i + 1;
            let mut end = start;
            while end < n && (masked[end].is_ascii_alphanumeric() || masked[end] == b'_') {
                end += 1;
            }
            let kw = String::from_utf8_lossy(&masked[start..end]).into_owned();
            tokens.push(Tok::AtIdent(kw));
            i = end;
            continue;
        }

        if b == b'"' {
            let Some(rel_close) = masked[i + 1..].iter().position(|&c| c == b'"') else {
                return Err("Unterminated string literal".to_string());
            };
            let close_q = i + 1 + rel_close;
            let s = unescape_c_bytes(&original[i + 1..close_q]);
            if let Some(Tok::Str(prev)) = tokens.last_mut() {
                prev.extend_from_slice(&s);
            } else {
                tokens.push(Tok::Str(s));
            }
            i = close_q + 1;
            continue;
        }

        if b == b'\'' {
            let Some(rel_close) = masked[i + 1..].iter().position(|&c| c == b'\'') else {
                return Err("Unterminated character literal".to_string());
            };
            let close_q = i + 1 + rel_close;
            let decoded = unescape_c_bytes(&original[i + 1..close_q]);
            let ch_val = decoded.first().copied().unwrap_or(0) as i64;
            tokens.push(Tok::Int {
                val: ch_val,
                unsigned: false,
            });
            i = close_q + 1;
            continue;
        }

        if b.is_ascii_digit() {
            let start = i;
            let v: u64 = if b == b'0' && i + 1 < n && (masked[i + 1] == b'x' || masked[i + 1] == b'X') {
                i += 2;
                let hs = i;
                while i < n && masked[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let s = std::str::from_utf8(&masked[hs..i]).unwrap_or("0");
                u64::from_str_radix(s, 16)
                    .map_err(|e| format!("Invalid hex literal 0x{s}: {e}"))?
            } else if b == b'0' && i + 1 < n && (masked[i + 1] == b'b' || masked[i + 1] == b'B') {
                i += 2;
                let bs = i;
                while i < n && (masked[i] == b'0' || masked[i] == b'1') {
                    i += 1;
                }
                let s = std::str::from_utf8(&masked[bs..i]).unwrap_or("0");
                u64::from_str_radix(s, 2)
                    .map_err(|e| format!("Invalid binary literal 0b{s}: {e}"))?
            } else {
                while i < n && masked[i].is_ascii_digit() {
                    i += 1;
                }
                let mut is_fp = false;
                if i < n && masked[i] == b'.' {
                    is_fp = true;
                    i += 1;
                    while i < n && masked[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < n && (masked[i] == b'e' || masked[i] == b'E') {
                    is_fp = true;
                    i += 1;
                    if i < n && (masked[i] == b'+' || masked[i] == b'-') {
                        i += 1;
                    }
                    while i < n && masked[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if is_fp {
                    let s = std::str::from_utf8(&masked[start..i]).unwrap_or("0.0");
                    let fv = s
                        .parse::<f64>()
                        .map_err(|e| format!("Invalid floating-point literal {s}: {e}"))?;
                    let mut is_f32 = false;
                    if i < n && (masked[i] == b'f' || masked[i] == b'F') {
                        is_f32 = true;
                        i += 1;
                    } else if i < n && (masked[i] == b'l' || masked[i] == b'L') {
                        i += 1;
                    }
                    let bits = if is_f32 {
                        ((fv as f32) as f64).to_bits()
                    } else {
                        fv.to_bits()
                    };
                    tokens.push(Tok::Float {
                        bits_f64: bits,
                        is_f32,
                    });
                    continue;
                }
                let s = std::str::from_utf8(&masked[start..i]).unwrap_or("0");
                if s.len() > 1 && s.starts_with('0') && s.bytes().all(|c| (b'0'..=b'7').contains(&c)) {
                    u64::from_str_radix(&s[1..], 8)
                        .map_err(|e| format!("Invalid octal literal {s}: {e}"))?
                } else {
                    s.parse::<u64>()
                        .map_err(|e| format!("Invalid integer literal {s}: {e}"))?
                }
            };
            let mut is_unsigned = false;
            while i < n && matches!(masked[i], b'u' | b'U' | b'l' | b'L') {
                if masked[i] == b'u' || masked[i] == b'U' {
                    is_unsigned = true;
                }
                i += 1;
            }
            tokens.push(Tok::Int {
                val: v as i64,
                unsigned: is_unsigned,
            });
            continue;
        }

        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < n && (masked[i].is_ascii_alphanumeric() || masked[i] == b'_') {
                i += 1;
            }
            let ident = String::from_utf8_lossy(&masked[start..i]).into_owned();
            if matches!(ident.as_str(), "__asm__" | "asm") {
                return Err(format!(
                    "Construct `{ident}` routed to Clang/Auto-Multi-PCH lane"
                ));
            }
            tokens.push(Tok::Ident(ident));
            continue;
        }

        if i + 2 < n {
            match (b, masked[i + 1], masked[i + 2]) {
                (b'<', b'<', b'=') => {
                    tokens.push(Tok::ShlEq);
                    i += 3;
                    continue;
                }
                (b'>', b'>', b'=') => {
                    tokens.push(Tok::ShrEq);
                    i += 3;
                    continue;
                }
                (b'.', b'.', b'.') => {
                    tokens.push(Tok::Ellipsis);
                    i += 3;
                    continue;
                }
                _ => {}
            }
        }

        if i + 1 < n {
            let op2 = match (b, masked[i + 1]) {
                (b'=', b'=') => Some(Tok::EqEq),
                (b'!', b'=') => Some(Tok::NotEq),
                (b'<', b'=') => Some(Tok::Le),
                (b'>', b'=') => Some(Tok::Ge),
                (b'<', b'<') => Some(Tok::Shl),
                (b'>', b'>') => Some(Tok::Shr),
                (b'&', b'&') => Some(Tok::AmpAmp),
                (b'|', b'|') => Some(Tok::PipePipe),
                (b'+', b'+') => Some(Tok::PlusPlus),
                (b'-', b'-') => Some(Tok::MinusMinus),
                (b'+', b'=') => Some(Tok::PlusEq),
                (b'-', b'=') => Some(Tok::MinusEq),
                (b'*', b'=') => Some(Tok::StarEq),
                (b'/', b'=') => Some(Tok::SlashEq),
                (b'%', b'=') => Some(Tok::PercentEq),
                (b'&', b'=') => Some(Tok::AmpEq),
                (b'|', b'=') => Some(Tok::PipeEq),
                (b'^', b'=') => Some(Tok::CaretEq),
                (b'-', b'>') => Some(Tok::Arrow),
                (b':', b':') => {
                    return Err("C++ scope resolution `::` requires Clang++ lane".to_string())
                }
                _ => None,
            };
            if let Some(tok) = op2 {
                tokens.push(tok);
                i += 2;
                continue;
            }
        }

        let tok1 = match b {
            b'(' => Tok::LParen,
            b')' => Tok::RParen,
            b'{' => Tok::LBrace,
            b'}' => Tok::RBrace,
            b'[' => Tok::LBracket,
            b']' => Tok::RBracket,
            b';' => Tok::Semi,
            b',' => Tok::Comma,
            b':' => Tok::Colon,
            b'?' => Tok::Question,
            b'.' if i + 2 < n && masked[i + 1] == b'.' && masked[i + 2] == b'.' => {
                tokens.push(Tok::Ellipsis);
                i += 3;
                continue;
            }
            b'.' => Tok::Dot,
            b'~' => Tok::Tilde,
            b'!' => Tok::Bang,
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'/' => Tok::Slash,
            b'%' => Tok::Percent,
            b'&' => Tok::Amp,
            b'|' => Tok::Pipe,
            b'^' => Tok::Caret,
            b'=' => Tok::Assign,
            b'<' => Tok::Lt,
            b'>' => Tok::Gt,
            other => {
                return Err(format!(
                    "Unsupported token byte {:?} (0x{other:02x}) for GPU fast-lane",
                    other as char
                ))
            }
        };
        tokens.push(tok1);
        i += 1;
    }

    let tokens = filter_gnu_attributes_and_unsafe_tokens(tokens)?;
    let mut pair_match = vec![usize::MAX; tokens.len()];
    let mut stack: Vec<(usize, u8)> = Vec::new();
    for (idx, t) in tokens.iter().enumerate() {
        match t {
            Tok::LParen => stack.push((idx, b')')),
            Tok::LBrace => stack.push((idx, b'}')),
            Tok::LBracket => stack.push((idx, b']')),
            Tok::RParen | Tok::RBrace | Tok::RBracket => {
                let want = match t {
                    Tok::RParen => b')',
                    Tok::RBrace => b'}',
                    _ => b']',
                };
                let Some((open_idx, expected)) = stack.pop() else {
                    return Err(format!("Unmatched closing delimiter at token #{idx}"));
                };
                if expected != want {
                    return Err(format!(
                        "Mismatched delimiter at token #{idx} (expected {:?})",
                        expected as char
                    ));
                }
                pair_match[open_idx] = idx;
                pair_match[idx] = open_idx;
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err("Unclosed delimiter at end of translation unit".to_string());
    }

    Ok(IndexedTokens { tokens, pair_match })
}

fn filter_gnu_attributes_and_unsafe_tokens(raw: Vec<Tok>) -> Result<Vec<Tok>, String> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        if let Tok::Ident(kw) = &raw[i] {
            if matches!(
                kw.as_str(),
                "asm" | "__asm" | "__asm__" | "_Atomic" | "__thread" | "_Thread_local" | "_Generic"
            ) {
                return Err(format!(
                    "Special keyword `{kw}` routed to Auto-Multi-PCH + Clang lane"
                ));
            }
            let is_cpp_construct = match kw.as_str() {
                "template" => raw.get(i + 1) == Some(&Tok::Lt),
                "namespace" => {
                    raw.get(i + 1) == Some(&Tok::LBrace)
                        || (matches!(raw.get(i + 1), Some(Tok::Ident(_)))
                            && raw.get(i + 2) == Some(&Tok::LBrace))
                }
                "class" => {
                    matches!(raw.get(i + 1), Some(Tok::Ident(_)))
                        && matches!(raw.get(i + 2), Some(Tok::LBrace | Tok::Colon))
                }
                "virtual" => matches!(raw.get(i + 1), Some(Tok::Ident(_) | Tok::Tilde)),
                _ => false,
            };
            if is_cpp_construct {
                return Err(format!(
                    "C++ construct `{kw}` routed to Clang/Auto-Multi-PCH lane"
                ));
            }
            if (kw == "__attribute__" || kw == "__attribute")
                && raw.get(i + 1) == Some(&Tok::LParen)
            {
                let mut depth = 0i32;
                let mut j = i + 1;
                while j < raw.len() {
                    match &raw[j] {
                        Tok::LParen => depth += 1,
                        Tok::RParen => {
                            depth -= 1;
                            if depth == 0 {
                                j += 1;
                                break;
                            }
                        }
                        Tok::Ident(attr_id) => {
                            let norm = attr_id.trim_matches('_');
                            if matches!(
                                norm,
                                "packed"
                                    | "aligned"
                                    | "vector_size"
                                    | "ext_vector_type"
                                    | "section"
                                    | "used"
                                    | "constructor"
                                    | "destructor"
                                    | "cleanup"
                                    | "naked"
                                    | "weak_import"
                                    | "objc_runtime_name"
                            ) {
                                return Err(format!(
                                    "ABI/layout `__attribute__(({attr_id}))` routed to Clang lane"
                                ));
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                i = j;
                continue;
            }
        }
        out.push(raw[i].clone());
        i += 1;
    }
    Ok(out)
}

// ============================================================================
// Stage 3A: Rich C99 + Objective-C Type System, Struct Layout, Enum, Global & ObjC Metadata
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum CType {
    Void,
    Scalar { bytes: u8, signed: bool },
    Float { bytes: u8 },
    Ptr(Box<CType>),
    FnPtr {
        ret: Box<CType>,
        params: Vec<CType>,
        is_variadic: bool,
    },
    ObjcId(Option<String>),
    Array(Box<CType>, usize),
    Struct(String),
}

impl CType {
    const fn i8() -> Self {
        Self::Scalar { bytes: 1, signed: true }
    }
    const fn u8() -> Self {
        Self::Scalar { bytes: 1, signed: false }
    }
    const fn i16() -> Self {
        Self::Scalar { bytes: 2, signed: true }
    }
    const fn u16() -> Self {
        Self::Scalar { bytes: 2, signed: false }
    }
    const fn i32() -> Self {
        Self::Scalar { bytes: 4, signed: true }
    }
    const fn u32() -> Self {
        Self::Scalar { bytes: 4, signed: false }
    }
    const fn i64() -> Self {
        Self::Scalar { bytes: 8, signed: true }
    }
    const fn u64() -> Self {
        Self::Scalar { bytes: 8, signed: false }
    }
    const fn f32() -> Self {
        Self::Float { bytes: 4 }
    }
    const fn f64() -> Self {
        Self::Float { bytes: 8 }
    }
    fn char_ptr() -> Self {
        Self::Ptr(Box::new(Self::i8()))
    }

    const fn is_float(&self) -> bool {
        matches!(self, Self::Float { .. })
    }

    fn is_unsigned(&self) -> bool {
        matches!(
            self,
            Self::Scalar { signed: false, .. } | Self::Ptr(_) | Self::FnPtr { .. } | Self::ObjcId(_)
        )
    }

    fn size_of(&self, structs: &HashMap<String, StructDef>) -> usize {
        match self {
            Self::Void => 0,
            Self::Scalar { bytes, .. } | Self::Float { bytes } => *bytes as usize,
            Self::Ptr(_) | Self::FnPtr { .. } | Self::ObjcId(_) => 8,
            Self::Array(elem, len) => elem.size_of(structs) * (*len),
            Self::Struct(name) => structs.get(name).map_or(8, |s| s.size),
        }
    }

    fn align_of(&self, structs: &HashMap<String, StructDef>) -> usize {
        match self {
            Self::Void => 1,
            Self::Scalar { bytes, .. } | Self::Float { bytes } => (*bytes as usize).max(1),
            Self::Ptr(_) | Self::FnPtr { .. } | Self::ObjcId(_) => 8,
            Self::Array(elem, _) => elem.align_of(structs),
            Self::Struct(name) => structs.get(name).map_or(8, |s| s.align),
        }
    }

    fn objc_type_encoding(&self) -> &'static str {
        match self {
            Self::Void => "v",
            Self::Scalar { bytes: 1, signed: true } => "c",
            Self::Scalar { bytes: 1, signed: false } => "C",
            Self::Scalar { bytes: 2, signed: true } => "s",
            Self::Scalar { bytes: 2, signed: false } => "S",
            Self::Scalar { bytes: 4, signed: true } => "i",
            Self::Scalar { bytes: 4, signed: false } => "I",
            Self::Scalar { bytes: 8, signed: true } => "q",
            Self::Scalar { bytes: 8, signed: false } => "Q",
            Self::Float { bytes: 4 } => "f",
            Self::Float { bytes: 8 } => "d",
            Self::ObjcId(_) => "@",
            Self::Ptr(inner) if **inner == Self::i8() => "*",
            Self::Ptr(_) | Self::Array(_, _) => "^v",
            Self::Struct(_) => "{?=}",
            _ => "q",
        }
    }
}

#[derive(Debug, Clone)]
struct StructField {
    name: String,
    offset: usize,
    ty: CType,
}

#[derive(Debug, Clone)]
struct StructDef {
    #[allow(dead_code)]
    name: String,
    size: usize,
    align: usize,
    fields: Vec<StructField>,
}

impl StructDef {
    fn find_field(&self, fname: &str) -> Option<&StructField> {
        self.fields.iter().find(|f| f.name == fname)
    }
}

#[derive(Debug, Clone)]
struct TypeEnv {
    structs: HashMap<String, StructDef>,
    typedefs: HashMap<String, CType>,
    enums: HashMap<String, i64>,
    objc_classes: HashMap<String, ObjcClassSpec>,
    global_types: HashMap<String, CType>,
    anon_globals: std::cell::RefCell<Vec<(String, CType, Vec<u8>, Vec<(usize, GlobalRelocKind)>)>>,
}

#[derive(Debug, Clone)]
struct ObjcIvarSpec {
    name: String,
    ty: CType,
    offset: usize,
    size: usize,
    align_log2: u32,
}

#[derive(Debug, Clone)]
struct ObjcPropSpec {
    name: String,
    ivar_name: String,
    getter_sel: String,
    setter_sel: Option<String>,
    ty: CType,
}

#[derive(Debug, Clone)]
struct ObjcMethodSummary {
    selector: String,
    is_class_method: bool,
    ret_ty: CType,
    arg_tys: Vec<CType>,
    imp_sym: String,
}

#[derive(Debug, Clone)]
struct ObjcClassSpec {
    name: String,
    super_name: String,
    has_implementation: bool,
    ivars: Vec<ObjcIvarSpec>,
    props: Vec<ObjcPropSpec>,
    methods: Vec<ObjcMethodSummary>,
    instance_size: usize,
}

impl TypeEnv {
    fn new() -> Self {
        let mut objc_classes = HashMap::new();
        for sys_cls in [
            "NSObject",
            "NSString",
            "NSMutableString",
            "NSNumber",
            "NSArray",
            "NSMutableArray",
            "NSDictionary",
            "NSMutableDictionary",
            "NSData",
            "NSAutoreleasePool",
            "NSURL",
        ] {
            objc_classes.insert(
                sys_cls.to_string(),
                ObjcClassSpec {
                    name: sys_cls.to_string(),
                    super_name: "NSObject".to_string(),
                    has_implementation: false,
                    ivars: Vec::new(),
                    props: Vec::new(),
                    methods: Vec::new(),
                    instance_size: 8,
                },
            );
        }
        let mut structs = HashMap::new();
        structs.insert(
            "__sFILE".to_string(),
            StructDef {
                name: "__sFILE".to_string(),
                size: 8,
                align: 8,
                fields: Vec::new(),
            },
        );
        structs.insert(
            "stat".to_string(),
            StructDef {
                name: "stat".to_string(),
                size: 144,
                align: 8,
                fields: vec![
                    StructField { name: "st_dev".to_string(), offset: 0, ty: CType::i32() },
                    StructField { name: "st_mode".to_string(), offset: 4, ty: CType::u16() },
                    StructField { name: "st_nlink".to_string(), offset: 6, ty: CType::u16() },
                    StructField { name: "st_ino".to_string(), offset: 8, ty: CType::u64() },
                    StructField { name: "st_uid".to_string(), offset: 16, ty: CType::u32() },
                    StructField { name: "st_gid".to_string(), offset: 20, ty: CType::u32() },
                    StructField { name: "st_rdev".to_string(), offset: 24, ty: CType::i32() },
                    StructField { name: "st_mtime".to_string(), offset: 48, ty: CType::i64() },
                    StructField { name: "st_size".to_string(), offset: 96, ty: CType::i64() },
                    StructField { name: "st_blocks".to_string(), offset: 104, ty: CType::i64() },
                    StructField { name: "st_blksize".to_string(), offset: 112, ty: CType::i32() },
                ],
            },
        );
        structs.insert(
            "tm".to_string(),
            StructDef {
                name: "tm".to_string(),
                size: 56,
                align: 8,
                fields: vec![
                    StructField { name: "tm_sec".to_string(), offset: 0, ty: CType::i32() },
                    StructField { name: "tm_min".to_string(), offset: 4, ty: CType::i32() },
                    StructField { name: "tm_hour".to_string(), offset: 8, ty: CType::i32() },
                    StructField { name: "tm_mday".to_string(), offset: 12, ty: CType::i32() },
                    StructField { name: "tm_mon".to_string(), offset: 16, ty: CType::i32() },
                    StructField { name: "tm_year".to_string(), offset: 20, ty: CType::i32() },
                    StructField { name: "tm_wday".to_string(), offset: 24, ty: CType::i32() },
                    StructField { name: "tm_yday".to_string(), offset: 28, ty: CType::i32() },
                    StructField { name: "tm_isdst".to_string(), offset: 32, ty: CType::i32() },
                    StructField { name: "tm_gmtoff".to_string(), offset: 40, ty: CType::i64() },
                    StructField { name: "tm_zone".to_string(), offset: 48, ty: CType::char_ptr() },
                ],
            },
        );
        let mut typedefs = HashMap::new();
        typedefs.insert("FILE".to_string(), CType::Struct("__sFILE".to_string()));
        Self {
            structs,
            typedefs,
            enums: HashMap::new(),
            objc_classes,
            global_types: HashMap::new(),
            anon_globals: std::cell::RefCell::new(Vec::new()),
        }
    }

    fn is_type_start(&self, toks: &[Tok], pos: usize) -> bool {
        let Some(Tok::Ident(s)) = toks.get(pos) else {
            return false;
        };
        if matches!(s.as_str(), "id" | "Class" | "SEL" | "IMP" | "instancetype") {
            return match toks.get(pos + 1) {
                Some(Tok::Ident(_) | Tok::Star | Tok::RParen | Tok::Lt) => true,
                Some(Tok::LParen) => toks.get(pos + 2) == Some(&Tok::Star),
                _ => false,
            };
        }
        is_builtin_type_kw(s)
            || s == "struct"
            || s == "union"
            || s == "enum"
            || self.typedefs.contains_key(s)
            || self.objc_classes.contains_key(s)
    }

    fn resolve_objc_prop(&self, hinted_cls: Option<&str>, prop_name: &str) -> Option<&ObjcPropSpec> {
        if let Some(cn) = hinted_cls {
            let mut cur = Some(cn);
            while let Some(c) = cur {
                if let Some(spec) = self.objc_classes.get(c) {
                    if let Some(p) = spec.props.iter().find(|p| p.name == prop_name) {
                        return Some(p);
                    }
                    cur = if spec.super_name != c {
                        Some(spec.super_name.as_str())
                    } else {
                        None
                    };
                } else {
                    break;
                }
            }
        }
        for spec in self.objc_classes.values() {
            if let Some(p) = spec.props.iter().find(|p| p.name == prop_name) {
                return Some(p);
            }
        }
        None
    }
}

fn is_strict_c_reserved_kw(s: &str) -> bool {
    matches!(
        s,
        "void"
            | "char"
            | "short"
            | "int"
            | "long"
            | "signed"
            | "unsigned"
            | "float"
            | "double"
            | "const"
            | "volatile"
            | "restrict"
            | "__restrict"
            | "register"
            | "static"
            | "inline"
            | "__inline"
            | "__inline__"
            | "extern"
            | "_Bool"
            | "struct"
            | "union"
            | "enum"
            | "typedef"
    )
}

fn is_builtin_type_kw(s: &str) -> bool {
    matches!(
        s,
        "void"
            | "char"
            | "short"
            | "int"
            | "long"
            | "signed"
            | "unsigned"
            | "const"
            | "volatile"
            | "restrict"
            | "__restrict"
            | "register"
            | "static"
            | "inline"
            | "__inline"
            | "__inline__"
            | "extern"
            | "bool"
            | "_Bool"
            | "BOOL"
            | "size_t"
            | "ssize_t"
            | "intptr_t"
            | "uintptr_t"
            | "ptrdiff_t"
            | "int64_t"
            | "uint64_t"
            | "int32_t"
            | "uint32_t"
            | "int16_t"
            | "uint16_t"
            | "uint8_t"
            | "int8_t"
            | "int_fast8_t"
            | "uint_fast8_t"
            | "int_least8_t"
            | "uint_least8_t"
            | "int_fast16_t"
            | "uint_fast16_t"
            | "int_least16_t"
            | "uint_least16_t"
            | "int_fast32_t"
            | "uint_fast32_t"
            | "int_least32_t"
            | "uint_least32_t"
            | "int_fast64_t"
            | "uint_fast64_t"
            | "int_least64_t"
            | "uint_least64_t"
            | "NSInteger"
            | "NSUInteger"
            | "id"
            | "Class"
            | "SEL"
            | "IMP"
            | "instancetype"
            | "float"
            | "double"
            | "CGFloat"
            | "va_list"
            | "__builtin_va_list"
            | "wchar_t"
            | "intmax_t"
            | "uintmax_t"
            | "time_t"
            | "off_t"
            | "pid_t"
            | "mode_t"
            | "FILE"
    )
}

fn eval_const_expr(
    toks: &[Tok],
    pair_match: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    eval_const_bitor(toks, pair_match, pos, limit, tenv)
}

fn eval_const_bitor(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    let mut v = eval_const_bitxor(toks, pm, pos, limit, tenv)?;
    while *pos < limit && toks[*pos] == Tok::Pipe {
        *pos += 1;
        v |= eval_const_bitxor(toks, pm, pos, limit, tenv)?;
    }
    Ok(v)
}

fn eval_const_bitxor(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    let mut v = eval_const_bitand(toks, pm, pos, limit, tenv)?;
    while *pos < limit && toks[*pos] == Tok::Caret {
        *pos += 1;
        v ^= eval_const_bitand(toks, pm, pos, limit, tenv)?;
    }
    Ok(v)
}

fn eval_const_bitand(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    let mut v = eval_const_shift(toks, pm, pos, limit, tenv)?;
    while *pos < limit && toks[*pos] == Tok::Amp {
        *pos += 1;
        v &= eval_const_shift(toks, pm, pos, limit, tenv)?;
    }
    Ok(v)
}

fn eval_const_shift(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    let mut v = eval_const_add(toks, pm, pos, limit, tenv)?;
    while *pos < limit && matches!(toks[*pos], Tok::Shl | Tok::Shr) {
        let is_shl = toks[*pos] == Tok::Shl;
        *pos += 1;
        let r = eval_const_add(toks, pm, pos, limit, tenv)?;
        v = if is_shl {
            v.wrapping_shl(r as u32)
        } else {
            v.wrapping_shr(r as u32)
        };
    }
    Ok(v)
}

fn eval_const_add(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    let mut v = eval_const_mul(toks, pm, pos, limit, tenv)?;
    while *pos < limit && matches!(toks[*pos], Tok::Plus | Tok::Minus) {
        let is_add = toks[*pos] == Tok::Plus;
        *pos += 1;
        let r = eval_const_mul(toks, pm, pos, limit, tenv)?;
        v = if is_add {
            v.wrapping_add(r)
        } else {
            v.wrapping_sub(r)
        };
    }
    Ok(v)
}

fn eval_const_mul(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    let mut v = eval_const_unary(toks, pm, pos, limit, tenv)?;
    while *pos < limit && matches!(toks[*pos], Tok::Star | Tok::Slash | Tok::Percent) {
        let op = toks[*pos].clone();
        *pos += 1;
        let r = eval_const_unary(toks, pm, pos, limit, tenv)?;
        v = match op {
            Tok::Star => v.wrapping_mul(r),
            Tok::Slash if r != 0 => v.wrapping_div(r),
            Tok::Percent if r != 0 => v.wrapping_rem(r),
            _ => return Err("Division by zero in constant expression".to_string()),
        };
    }
    Ok(v)
}

fn eval_const_unary(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<i64, String> {
    if *pos >= limit {
        return Err("Unexpected end of constant expression".to_string());
    }
    match &toks[*pos] {
        Tok::Plus => {
            *pos += 1;
            eval_const_unary(toks, pm, pos, limit, tenv)
        }
        Tok::Minus => {
            *pos += 1;
            Ok(eval_const_unary(toks, pm, pos, limit, tenv)?.wrapping_neg())
        }
        Tok::Tilde => {
            *pos += 1;
            Ok(!eval_const_unary(toks, pm, pos, limit, tenv)?)
        }
        Tok::Bang => {
            *pos += 1;
            Ok(i64::from(eval_const_unary(toks, pm, pos, limit, tenv)? == 0))
        }
        Tok::Ident(kw) if kw == "sizeof" => {
            *pos += 1;
            if let Some(Tok::Str(sb)) = toks.get(*pos) {
                let n = (sb.len() + 1) as i64;
                *pos += 1;
                return Ok(n);
            }
            if toks.get(*pos) != Some(&Tok::LParen) {
                return Err("Expected '(' after sizeof in constant expression".to_string());
            }
            let rp = pm[*pos];
            let mut inner = *pos + 1;
            if inner + 1 == rp {
                if let Some(Tok::Str(sb)) = toks.get(inner) {
                    let n = (sb.len() + 1) as i64;
                    *pos = rp + 1;
                    return Ok(n);
                }
            }
            if tenv.is_type_start(toks, inner) {
                let mut tmp_env = tenv.clone();
                let (_, _, bty) = parse_base_type(toks, pm, &mut inner, rp, &mut tmp_env)?;
                let (_, fty, _) = parse_c99_declarator(bty, toks, pm, &mut inner, rp, &mut tmp_env)?;
                *pos = rp + 1;
                return Ok(fty.size_of(&tmp_env.structs) as i64);
            }
            if let Some(Tok::Ident(gnm)) = toks.get(inner) {
                if let Some(gty) = tenv.global_types.get(gnm) {
                    if inner + 1 == rp {
                        *pos = rp + 1;
                        return Ok(gty.size_of(&tenv.structs) as i64);
                    }
                    if toks.get(inner + 1) == Some(&Tok::LBracket) && pm[inner + 1] + 1 == rp {
                        if let CType::Array(elem, _) | CType::Ptr(elem) = gty {
                            *pos = rp + 1;
                            return Ok(elem.size_of(&tenv.structs) as i64);
                        }
                    }
                }
            }
            if toks.get(inner) == Some(&Tok::Star) {
                if let Some(Tok::Ident(gnm)) = toks.get(inner + 1) {
                    if inner + 2 == rp {
                        if let Some(CType::Array(elem, _) | CType::Ptr(elem)) = tenv.global_types.get(gnm) {
                            *pos = rp + 1;
                            return Ok(elem.size_of(&tenv.structs) as i64);
                        }
                    }
                }
            }
            let _ = eval_const_expr(toks, pm, &mut inner, rp, tenv)?;
            *pos = rp + 1;
            Ok(4)
        }
        Tok::LParen => {
            let rp = pm[*pos];
            let mut inner = *pos + 1;
            // Check cast `(int)expr`
            if tenv.is_type_start(toks, inner) {
                let _ = parse_base_type_and_ptrs(toks, pm, &mut inner, rp, tenv);
                if inner == rp {
                    *pos = rp + 1;
                    return eval_const_unary(toks, pm, pos, limit, tenv);
                }
            }
            let mut ip = *pos + 1;
            let v = eval_const_expr(toks, pm, &mut ip, rp, tenv)?;
            *pos = rp + 1;
            Ok(v)
        }
        Tok::Int { val, .. } => {
            let v = *val;
            *pos += 1;
            Ok(v)
        }
        Tok::Ident(name) => {
            if let Some(&ev) = tenv.enums.get(name) {
                *pos += 1;
                return Ok(ev);
            }
            Err(format!("Non-constant identifier `{name}` in constant expression"))
        }
        other => Err(format!("Unsupported token in constant expression: {other:?}")),
    }
}

/// Parse base type specifiers (`[static/const/...] Type`) and any leading `*` pointers.
fn parse_base_type(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &mut TypeEnv,
) -> Result<(bool, bool, CType), String> {
    let mut is_static = false;
    let mut is_extern = false;
    let mut is_unsigned = false;
    let mut is_signed_explicit = false;
    let mut has_void = false;
    let mut has_char = false;
    let mut has_short = false;
    let mut has_int = false;
    let mut long_cnt = 0usize;
    let mut resolved: Option<CType> = None;

    while *pos < limit {
        let Tok::Ident(s) = &toks[*pos] else {
            break;
        };
        match s.as_str() {
            "const" | "volatile" | "restrict" | "__restrict" | "register" | "inline"
            | "__inline" | "__inline__" => {
                *pos += 1;
            }
            "static" => {
                is_static = true;
                *pos += 1;
            }
            "extern" => {
                is_extern = true;
                *pos += 1;
            }
            "unsigned" => {
                is_unsigned = true;
                *pos += 1;
            }
            "signed" => {
                is_signed_explicit = true;
                *pos += 1;
            }
            "void" if resolved.is_none() && !has_char && !has_short && !has_int && long_cnt == 0 => {
                has_void = true;
                *pos += 1;
            }
            "char" => {
                has_char = true;
                *pos += 1;
            }
            "short" => {
                has_short = true;
                *pos += 1;
            }
            "int" => {
                has_int = true;
                *pos += 1;
            }
            "long" => {
                long_cnt += 1;
                *pos += 1;
            }
            "int8_t" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::i8());
                *pos += 1;
            }
            "uint8_t" | "uint_least8_t" | "bool" | "_Bool" | "BOOL" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::u8());
                *pos += 1;
            }
            "int16_t" | "int_least16_t" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::i16());
                *pos += 1;
            }
            "uint16_t" | "uint_least16_t" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::u16());
                *pos += 1;
            }
            "va_list" | "__builtin_va_list" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::char_ptr());
                *pos += 1;
            }
            "int32_t" | "int_fast32_t" | "int_least32_t" | "int_fast16_t" | "int_fast8_t" | "wchar_t" | "pid_t" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::i32());
                *pos += 1;
            }
            "uint32_t" | "uint_fast32_t" | "uint_least32_t" | "uint_fast16_t" | "uint_fast8_t" | "mode_t" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::u32());
                *pos += 1;
            }
            "int64_t" | "int_fast64_t" | "int_least64_t" | "intmax_t" | "ssize_t" | "intptr_t" | "ptrdiff_t" | "time_t" | "off_t" | "NSInteger" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::i64());
                *pos += 1;
            }
            "uint64_t" | "uint_fast64_t" | "uint_least64_t" | "uintmax_t" | "size_t" | "uintptr_t" | "NSUInteger" | "FILE" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::u64());
                *pos += 1;
            }
            "float" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::f32());
                *pos += 1;
            }
            "double" | "CGFloat" if resolved.is_none() && !has_void && !has_char && !has_short => {
                resolved = Some(CType::f64());
                *pos += 1;
            }
            "id" | "Class" | "SEL" | "IMP" | "instancetype" if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit => {
                resolved = Some(CType::ObjcId(None));
                *pos += 1;
            }
            "struct" | "union" => {
                let is_union = s == "union";
                *pos += 1;
                let mut tag_name = None;
                if let Some(Tok::Ident(tn)) = toks.get(*pos) {
                    tag_name = Some(tn.clone());
                    *pos += 1;
                }
                if toks.get(*pos) == Some(&Tok::LBrace) {
                    let close_b = pm[*pos];
                    let sname =
                        tag_name.unwrap_or_else(|| format!("__anon_record_{}", tenv.structs.len()));
                    let sdef =
                        parse_record_body(&sname, is_union, toks, pm, *pos + 1, close_b, tenv)?;
                    tenv.structs.insert(sname.clone(), sdef);
                    *pos = close_b + 1;
                    resolved = Some(CType::Struct(sname));
                } else if let Some(sname) = tag_name {
                    resolved = Some(CType::Struct(sname));
                } else {
                    return Err("Expected struct/union tag or `{ ... }` body".to_string());
                }
                break;
            }
            "enum" => {
                *pos += 1;
                if matches!(toks.get(*pos), Some(Tok::Ident(_))) {
                    // Always consume the enum tag name (`enum Foo { ... }`, `enum Foo;`, `enum Foo x`, `sizeof(enum Foo)`):
                    // in C, `enum` NEVER precedes a declarator identifier without either `{ ... }` or a tag name!
                    *pos += 1;
                }
                if toks.get(*pos) == Some(&Tok::LBrace) {
                    let close_b = pm[*pos];
                    parse_enum_body(toks, pm, *pos + 1, close_b, tenv)?;
                    *pos = close_b + 1;
                }
                resolved = Some(CType::i32());
                break;
            }
            other => {
                if resolved.is_none() && !has_void && !has_char && !has_short && !has_int && long_cnt == 0 && !is_unsigned && !is_signed_explicit {
                    if let Some(td) = tenv.typedefs.get(other).cloned() {
                        resolved = Some(td);
                        *pos += 1;
                        break;
                    }
                    if tenv.objc_classes.contains_key(other) {
                        // e.g. `NSString *s` -> base is `ObjcId(Some("NSString"))` (note `*` wraps or keeps ObjcId!)
                        resolved = Some(CType::ObjcId(Some(other.to_string())));
                        *pos += 1;
                        break;
                    }
                }
                break;
            }
        }
    }

    let ty = if let Some(r) = resolved {
        r
    } else if has_void {
        CType::Void
    } else if has_char {
        if is_unsigned { CType::u8() } else { CType::i8() }
    } else if has_short {
        if is_unsigned { CType::u16() } else { CType::i16() }
    } else if long_cnt > 0 {
        if is_unsigned { CType::u64() } else { CType::i64() }
    } else if has_int || is_unsigned || is_signed_explicit {
        if is_unsigned { CType::u32() } else { CType::i32() }
    } else {
        return Err("Expected C/ObjC type specifier".to_string());
    };
    Ok((is_static, is_extern, ty))
}

fn wrap_declarator_pointers(mut base: CType, toks: &[Tok], pos: &mut usize) -> CType {
    while toks.get(*pos) == Some(&Tok::Star) {
        *pos += 1;
        while matches!(toks.get(*pos), Some(Tok::Ident(q)) if matches!(q.as_str(), "const" | "volatile" | "restrict" | "__restrict"))
        {
            *pos += 1;
        }
        if let CType::ObjcId(Some(cls)) = &base {
            // `NSString *` IS an object pointer `ObjcId(Some("NSString"))`; `NSString **` is `Ptr(ObjcId)`!
            base = CType::ObjcId(Some(cls.clone()));
            // If another `*` follows, wrap into `Ptr`!
            while toks.get(*pos) == Some(&Tok::Star) {
                *pos += 1;
                base = CType::Ptr(Box::new(base));
            }
            return base;
        }
        base = CType::Ptr(Box::new(base));
    }
    base
}

/// Parse function-pointer parameter list `(T1 a, T2 b, ...)` using relative delimiter matching `pm_rel`.
fn parse_fnptr_sig_params(
    slice: &[Tok],
    tenv: &mut TypeEnv,
) -> Result<(Vec<CType>, bool), String> {
    if slice.is_empty() || (slice.len() == 1 && slice[0] == Tok::Ident("void".to_string())) {
        return Ok((Vec::new(), false));
    }
    let local_pm = build_local_pm(slice);
    let mut out = Vec::new();
    let mut is_var = false;
    let mut i = 0usize;
    while i < slice.len() {
        let mut comma = i;
        while comma < slice.len() && slice[comma] != Tok::Comma {
            match &slice[comma] {
                Tok::LParen | Tok::LBracket | Tok::LBrace => {
                    comma = local_pm[comma] + 1;
                }
                _ => comma += 1,
            }
        }
        let part = &slice[i..comma];
        if part.len() == 1 && part[0] == Tok::Ellipsis {
            is_var = true;
            break;
        }
        if !part.is_empty() {
            let mut lp = 0usize;
            let part_pm = build_local_pm(part);
            let (_, _, base) = parse_base_type(part, &part_pm, &mut lp, part.len(), tenv)?;
            let (_, mut pty, _) =
                parse_c99_declarator(base, part, &part_pm, &mut lp, part.len(), tenv)?;
            if let CType::Array(elem, _) = pty {
                pty = CType::Ptr(elem);
            }
            out.push(pty);
        }
        i = comma + 1;
    }
    Ok((out, is_var))
}

fn build_local_pm(slice: &[Tok]) -> Vec<usize> {
    let mut pm = vec![usize::MAX; slice.len()];
    let mut st: Vec<usize> = Vec::new();
    for (idx, t) in slice.iter().enumerate() {
        match t {
            Tok::LParen | Tok::LBracket | Tok::LBrace => st.push(idx),
            Tok::RParen | Tok::RBracket | Tok::RBrace => {
                if let Some(op) = st.pop() {
                    pm[op] = idx;
                    pm[idx] = op;
                }
            }
            _ => {}
        }
    }
    pm
}

/// Unified C99 Declarator Parser supporting:
/// - `T *x`, `T arr[N]`, `T arr[]` (`unsized_first = true`)
/// - `Ret (*fp)(Args...)`, `Ret (*const fp)(Args...)`, `Ret (*)(Args...)` (abstract cast/sizeof/param)
/// - `Ret (*arr[N])(Args...)`, `Ret (*const arr[])(Args...)` (arrays of function pointers!)
/// - `Ret fn_param(Args...)` (parameter decay to `FnPtr`)
fn parse_c99_declarator(
    base_ty: CType,
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &mut TypeEnv,
) -> Result<(Option<String>, CType, bool), String> {
    let mut ty = wrap_declarator_pointers(base_ty, toks, pos);

    // Check parenthesized function-pointer declarator: `( * [const] [name] [ [N] ]* ) ( Params... )`
    // OR function returning function pointer: `( * name ( OuterParams... ) ) ( InnerParams... )`!
    if *pos < limit && toks[*pos] == Tok::LParen && toks.get(*pos + 1) == Some(&Tok::Star) {
        let inner_rp = pm[*pos];
        if inner_rp + 1 < limit && toks.get(inner_rp + 1) == Some(&Tok::LParen) {
            let fn_params_lp = inner_rp + 1;
            let fn_params_rp = pm[fn_params_lp];
            let (fp_params, fp_var) =
                parse_fnptr_sig_params(&toks[fn_params_lp + 1..fn_params_rp], tenv)?;

            let mut ip = *pos + 2; // skip `(` and first `*`
            let mut extra_ptr_stars = 0usize;
            while ip < inner_rp {
                match &toks[ip] {
                    Tok::Star => {
                        extra_ptr_stars += 1;
                        ip += 1;
                    }
                    Tok::Ident(q)
                        if matches!(
                            q.as_str(),
                            "const" | "volatile" | "restrict" | "__restrict"
                        ) =>
                    {
                        ip += 1;
                    }
                    _ => break,
                }
            }
            let name = if let Some(Tok::Ident(nm)) = toks.get(ip) {
                ip += 1;
                Some(nm.clone())
            } else {
                None
            };

            let mut inner_dims = Vec::new();
            let mut unsized_first = false;
            while ip < inner_rp && toks[ip] == Tok::LBracket {
                let rb = pm[ip];
                if ip + 1 == rb {
                    unsized_first = true;
                } else {
                    let mut ep = ip + 1;
                    let n = eval_const_expr(toks, pm, &mut ep, rb, tenv)? as usize;
                    inner_dims.push(n);
                }
                ip = rb + 1;
            }

            let mut fp_ty = CType::FnPtr {
                ret: Box::new(ty),
                params: fp_params,
                is_variadic: fp_var,
            };
            for _ in 0..extra_ptr_stars {
                fp_ty = CType::Ptr(Box::new(fp_ty));
            }
            for &d in inner_dims.iter().rev() {
                fp_ty = CType::Array(Box::new(fp_ty), d);
            }

            // Note: if `ip < inner_rp && toks[ip] == Tok::LParen`, this is a function returning `fp_ty`:
            // e.g. `int (*get_op(int k))(int, int)`! Leave `*pos` right at `(` of `(int k)`?
            // Even cleaner: if `ip < inner_rp && toks[ip] == Tok::LParen`, caller in `parse_module` handles it when we inspect!
            if ip < inner_rp && toks[ip] == Tok::LParen {
                // Return special marker by leaving `*pos = ip`? Wait: `fn_params_rp + 1` is past the outer `)(int, int)`!
                // We handle `int (*fn(OuterParams))(InnerParams)` directly in `parse_module`!
            }
            *pos = fn_params_rp + 1;
            return Ok((name, fp_ty, unsized_first));
        }
    }

    let name = if *pos < limit {
        if let Tok::Ident(nm) = &toks[*pos] {
            if !is_strict_c_reserved_kw(nm) {
                *pos += 1;
                Some(nm.clone())
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let mut dims = Vec::new();
    let mut unsized_first = false;
    while *pos < limit && toks[*pos] == Tok::LBracket {
        let rb = pm[*pos];
        if *pos + 1 == rb {
            unsized_first = true;
        } else {
            let mut ep = *pos + 1;
            let len = eval_const_expr(toks, pm, &mut ep, rb, tenv)? as usize;
            dims.push(len);
        }
        *pos = rb + 1;
    }
    for &d in dims.iter().rev() {
        ty = CType::Array(Box::new(ty), d);
    }
    Ok((name, ty, unsized_first))
}

fn parse_base_type_and_ptrs(
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<(bool, CType), String> {
    let mut clone_env = tenv.clone();
    let (is_static, _, base) = parse_base_type(toks, pm, pos, limit, &mut clone_env)?;
    let (_, ty, _) = parse_c99_declarator(base, toks, pm, pos, limit, &mut clone_env)?;
    Ok((is_static, ty))
}

fn parse_enum_body(
    toks: &[Tok],
    pm: &[usize],
    mut pos: usize,
    end: usize,
    tenv: &mut TypeEnv,
) -> Result<(), String> {
    let mut next_val: i64 = 0;
    while pos < end {
        if toks[pos] == Tok::Comma {
            pos += 1;
            continue;
        }
        let Tok::Ident(ename) = &toks[pos] else {
            return Err("Expected enumerator identifier inside `enum { ... }`".to_string());
        };
        let name = ename.clone();
        pos += 1;
        if toks.get(pos) == Some(&Tok::Assign) {
            pos += 1;
            let mut v_end = pos;
            while v_end < end {
                match &toks[v_end] {
                    Tok::LParen | Tok::LBracket | Tok::LBrace => v_end = pm[v_end] + 1,
                    Tok::Comma => break,
                    _ => v_end += 1,
                }
            }
            next_val = eval_const_expr(toks, pm, &mut pos, v_end, tenv)?;
        }
        tenv.enums.insert(name, next_val);
        next_val = next_val.wrapping_add(1);
        if toks.get(pos) == Some(&Tok::Comma) {
            pos += 1;
        }
    }
    Ok(())
}

fn parse_record_body(
    sname: &str,
    is_union: bool,
    toks: &[Tok],
    pm: &[usize],
    mut pos: usize,
    end: usize,
    tenv: &mut TypeEnv,
) -> Result<StructDef, String> {
    let mut fields = Vec::new();
    let mut cur_off = 0usize;
    let mut max_size = 0usize;
    let mut max_align = 1usize;

    while pos < end {
        if toks[pos] == Tok::Semi {
            pos += 1;
            continue;
        }
        if matches!(toks.get(pos), Some(Tok::Ident(k)) if k == "_Static_assert" || k == "static_assert")
            && toks.get(pos + 1) == Some(&Tok::LParen)
        {
            pos = pm[pos + 1] + 1;
            if toks.get(pos) == Some(&Tok::Semi) {
                pos += 1;
            }
            continue;
        }
        let (_, _, base_ty) = parse_base_type(toks, pm, &mut pos, end, tenv)?;
        // Anonymous nested `struct { ... };` or `union { ... };` directly followed by `;`!
        if toks.get(pos) == Some(&Tok::Semi) {
            if let CType::Struct(anon_name) = &base_ty {
                if let Some(adef) = tenv.structs.get(anon_name).cloned() {
                    max_align = max_align.max(adef.align);
                    max_size = max_size.max(adef.size);
                    let base_off = if is_union {
                        0
                    } else {
                        let al = align_up(cur_off, adef.align);
                        cur_off = al + adef.size;
                        al
                    };
                    for af in adef.fields {
                        fields.push(StructField {
                            name: af.name,
                            offset: base_off + af.offset,
                            ty: af.ty,
                        });
                    }
                }
            }
            pos += 1;
            continue;
        }
        loop {
            let (fname_opt, mut fty, unsized_flex) =
                parse_c99_declarator(base_ty.clone(), toks, pm, &mut pos, end, tenv)?;
            let Some(fname) = fname_opt else {
                return Err(format!("Expected field name in `struct {sname}`"));
            };
            if toks.get(pos) == Some(&Tok::Colon) {
                return Err("Bitfield struct member routed to Clang lane".to_string());
            }
            if unsized_flex {
                fty = CType::Array(Box::new(fty), 0);
            }
            let f_align = fty.align_of(&tenv.structs).max(1);
            let f_size = fty.size_of(&tenv.structs);
            max_align = max_align.max(f_align);
            max_size = max_size.max(f_size);
            let field_off = if is_union {
                0
            } else {
                let aligned = align_up(cur_off, f_align);
                cur_off = aligned + f_size;
                aligned
            };
            fields.push(StructField {
                name: fname,
                offset: field_off,
                ty: fty,
            });

            if toks.get(pos) == Some(&Tok::Comma) {
                pos += 1;
                continue;
            }
            if toks.get(pos) == Some(&Tok::Semi) {
                pos += 1;
                break;
            }
            return Err(format!("Expected ';' after field in `struct {sname}`"));
        }
    }
    let raw_sz = if is_union { max_size } else { cur_off };
    let total_size = align_up(raw_sz, max_align).max(1);
    Ok(StructDef {
        name: sname.to_string(),
        size: total_size,
        align: max_align,
        fields,
    })
}

#[derive(Debug, Clone)]
struct ParamDecl {
    name: String,
    ty: CType,
}

#[derive(Debug, Clone)]
enum FuncBodySource {
    Tokens { start: usize, end: usize },
    SynthesizedGetter { ivar_name: String },
    SynthesizedSetter { ivar_name: String },
}

#[derive(Debug, Clone)]
struct ParsedFuncDecl {
    macho_sym: String,
    c_name: String,
    is_static: bool,
    is_objc_method: bool,
    is_variadic: bool,
    objc_class_ctx: Option<String>,
    ret_ty: CType,
    params: Vec<ParamDecl>,
    body: FuncBodySource,
}

#[derive(Debug, Clone)]
enum GlobalRelocKind {
    CString(Vec<u8>),
    GlobalSym(String),
}

#[derive(Debug, Clone)]
struct GlobalVarDef {
    macho_sym: String,
    c_name: String,
    is_static: bool,
    ty: CType,
    offset_in_data: usize,
    ptr_relocs: Vec<(usize, GlobalRelocKind)>, // (offset_within_var, target)
}

fn parse_param_list_ext(
    toks: &[Tok],
    _pm: &[usize],
    tenv: &mut TypeEnv,
) -> Result<(Vec<ParamDecl>, bool), String> {
    if toks.is_empty() || (toks.len() == 1 && toks[0] == Tok::Ident("void".to_string())) {
        return Ok((Vec::new(), false));
    }
    let mut params = Vec::new();
    let mut is_variadic = false;
    let mut i = 0usize;
    let mut anon_idx = 0usize;
    while i < toks.len() {
        let mut comma = i;
        while comma < toks.len() {
            match &toks[comma] {
                Tok::LParen | Tok::LBracket | Tok::LBrace => comma = pm_rel(toks, comma) + 1,
                Tok::Comma => break,
                _ => comma += 1,
            }
        }
        let part = &toks[i..comma];
        if part.len() == 1 && (part[0] == Tok::Ellipsis || part[0] == Tok::Ident("...".to_string()))
        {
            is_variadic = true;
            break;
        }
        let mut lp = 0usize;
        let part_pm = build_local_pm(part);
        let (_, _, base) = parse_base_type(part, &part_pm, &mut lp, part.len(), tenv)?;
        let (pname_opt, mut pty, unsized_arr) =
            parse_c99_declarator(base, part, &part_pm, &mut lp, part.len(), tenv)?;
        // Handle raw function-type parameter decay: `int cmp(const void *, const void *)` -> `FnPtr`!
        if lp < part.len() && part[lp] == Tok::LParen {
            let rp = part_pm[lp];
            let (fp_ps, fp_v) = parse_fnptr_sig_params(&part[lp + 1..rp], tenv)?;
            pty = CType::FnPtr {
                ret: Box::new(pty),
                params: fp_ps,
                is_variadic: fp_v,
            };
        } else if unsized_arr {
            pty = CType::Ptr(Box::new(pty));
        } else if let CType::Array(elem, _) = pty {
            pty = CType::Ptr(elem);
        }
        let pname = pname_opt.unwrap_or_else(|| {
            let s = format!("__anon_param_{anon_idx}");
            anon_idx += 1;
            s
        });
        params.push(ParamDecl {
            name: pname,
            ty: pty,
        });
        i = comma + 1;
    }
    if params.len() > 16 {
        return Err("Functions with > 16 parameters routed to Clang lane".to_string());
    }
    Ok((params, is_variadic))
}

fn pm_rel(slice: &[Tok], open: usize) -> usize {
    let mut d = 0i32;
    for (idx, t) in slice.iter().enumerate().skip(open) {
        match t {
            Tok::LParen | Tok::LBracket | Tok::LBrace => d += 1,
            Tok::RParen | Tok::RBracket | Tok::RBrace => {
                d -= 1;
                if d == 0 {
                    return idx;
                }
            }
            _ => {}
        }
    }
    slice.len() - 1
}

fn capitalize_first(s: &str) -> String {
    let mut chs = s.chars();
    match chs.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chs.as_str(),
        None => String::new(),
    }
}

fn build_objc_methtype(ret_ty: &CType, user_args: &[CType]) -> String {
    // Frame offsets: self @ 0, _cmd @ 8, user args @ 16, 24, ...
    let total = 16 + user_args.len() * 8;
    let mut s = format!("{}{total}@0:8", ret_ty.objc_type_encoding());
    for (idx, a) in user_args.iter().enumerate() {
        s.push_str(a.objc_type_encoding());
        s.push_str(&(16 + idx * 8).to_string());
    }
    s
}

#[derive(Debug, Clone)]
struct FnProtoSig {
    ret_ty: CType,
    param_tys: Vec<CType>,
    is_variadic: bool,
}

struct ParsedModule {
    tenv: TypeEnv,
    globals: Vec<GlobalVarDef>,
    extern_globals: HashSet<String>,
    extern_global_types: HashMap<String, CType>,
    fn_protos: HashMap<String, FnProtoSig>,
    data_section_bytes: Vec<u8>,
    funcs: Vec<ParsedFuncDecl>,
    pruned_static_funcs: usize,
}

fn parse_objc_ivar_block(
    spec: &mut ObjcClassSpec,
    toks: &[Tok],
    pm: &[usize],
    mut pos: usize,
    end: usize,
    structs: &HashMap<String, StructDef>,
    tenv_ro: &TypeEnv,
) -> Result<(), String> {
    let mut env_tmp = tenv_ro.clone();
    while pos < end {
        if matches!(toks[pos], Tok::Semi | Tok::AtIdent(_)) {
            pos += 1;
            continue;
        }
        let (_, _, base) = parse_base_type(toks, pm, &mut pos, end, &mut env_tmp)?;
        loop {
            let mut ity = wrap_declarator_pointers(base.clone(), toks, &mut pos);
            let Some(Tok::Ident(iname)) = toks.get(pos).cloned() else {
                return Err(format!("Expected ivar name in `{}`", spec.name));
            };
            pos += 1;
            let mut dims = Vec::new();
            while pos < end && toks[pos] == Tok::LBracket {
                let rb = pm[pos];
                let mut ep = pos + 1;
                let len = eval_const_expr(toks, pm, &mut ep, rb, &env_tmp)? as usize;
                dims.push(len);
                pos = rb + 1;
            }
            for &d in dims.iter().rev() {
                ity = CType::Array(Box::new(ity), d);
            }
            if !spec.ivars.iter().any(|iv| iv.name == iname) {
                let al = ity.align_of(structs).clamp(1, 8);
                let sz = ity.size_of(structs).max(1);
                let off = align_up(spec.instance_size, al);
                spec.ivars.push(ObjcIvarSpec {
                    name: iname,
                    ty: ity,
                    offset: off,
                    size: sz,
                    align_log2: al.trailing_zeros(),
                });
                spec.instance_size = off + sz;
            }
            if toks.get(pos) == Some(&Tok::Comma) {
                pos += 1;
                continue;
            }
            if toks.get(pos) == Some(&Tok::Semi) {
                pos += 1;
                break;
            }
            return Err(format!("Expected ';' after ivar in `{}`", spec.name));
        }
    }
    spec.instance_size = align_up(spec.instance_size, 8);
    Ok(())
}

fn parse_module(idx: &IndexedTokens) -> Result<ParsedModule, String> {
    let toks = &idx.tokens;
    let pm = &idx.pair_match;
    let n = toks.len();
    let mut i = 0usize;
    let mut tenv = TypeEnv::new();
    let mut globals: Vec<GlobalVarDef> = Vec::new();
    let mut extern_globals: HashSet<String> = HashSet::new();
    let mut extern_global_types: HashMap<String, CType> = HashMap::new();
    for std_stream in ["__stdinp", "__stdoutp", "__stderrp"] {
        extern_globals.insert(std_stream.to_string());
        extern_global_types.insert(std_stream.to_string(), CType::Ptr(Box::new(CType::Void)));
    }
    let mut fn_protos: HashMap<String, FnProtoSig> = seed_standard_c99_fn_protos();
    let mut data_bytes: Vec<u8> = Vec::new();
    let mut funcs: Vec<ParsedFuncDecl> = Vec::new();

    while i < n {
        match &toks[i] {
            Tok::Semi | Tok::RBrace => {
                i += 1;
                continue;
            }
            // `@class Foo, Bar;`
            Tok::AtIdent(kw) if kw == "class" => {
                i += 1;
                while i < n && toks[i] != Tok::Semi {
                    if let Tok::Ident(cn) = &toks[i] {
                        tenv.objc_classes
                            .entry(cn.clone())
                            .or_insert_with(|| ObjcClassSpec {
                                name: cn.clone(),
                                super_name: "NSObject".to_string(),
                                has_implementation: false,
                                ivars: Vec::new(),
                                props: Vec::new(),
                                methods: Vec::new(),
                                instance_size: 8,
                            });
                    }
                    i += 1;
                }
                if i < n {
                    i += 1;
                }
                continue;
            }
            // `@protocol ... @end`
            Tok::AtIdent(kw) if kw == "protocol" => {
                while i < n && toks[i] != Tok::AtIdent("end".to_string()) && toks[i] != Tok::Semi {
                    i += 1;
                }
                if i < n {
                    i += 1;
                }
                continue;
            }
            // `@interface Cls [: Super] [(Category)] [{ ivars }] ... @property ... @end`
            Tok::AtIdent(kw) if kw == "interface" => {
                let Some(Tok::Ident(cls_name)) = toks.get(i + 1).cloned() else {
                    return Err("Expected class name after @interface".to_string());
                };
                i += 2;
                let mut super_name = "NSObject".to_string();
                if toks.get(i) == Some(&Tok::Colon) {
                    if let Some(Tok::Ident(sn)) = toks.get(i + 1) {
                        super_name = sn.clone();
                    }
                    i += 2;
                }
                // Optional category `(Private)` or protocol list `<...>`
                if toks.get(i) == Some(&Tok::LParen) {
                    i = pm[i] + 1;
                }
                if toks.get(i) == Some(&Tok::Lt) {
                    while i < n && toks[i] != Tok::Gt {
                        i += 1;
                    }
                    if i < n {
                        i += 1;
                    }
                }
                let mut spec = tenv.objc_classes.remove(&cls_name).unwrap_or(ObjcClassSpec {
                    name: cls_name.clone(),
                    super_name: super_name.clone(),
                    has_implementation: false,
                    ivars: Vec::new(),
                    props: Vec::new(),
                    methods: Vec::new(),
                    instance_size: 8,
                });
                spec.super_name = super_name;
                // Re-insert placeholder so self-referential `Cls *` works inside ivars/properties!
                tenv.objc_classes.insert(cls_name.clone(), spec.clone());

                if toks.get(i) == Some(&Tok::LBrace) {
                    let cb = pm[i];
                    let structs_snap = tenv.structs.clone();
                    let tenv_snap = tenv.clone();
                    parse_objc_ivar_block(&mut spec, toks, pm, i + 1, cb, &structs_snap, &tenv_snap)?;
                    i = cb + 1;
                }

                while i < n && toks[i] != Tok::AtIdent("end".to_string()) {
                    if toks[i] == Tok::AtIdent("property".to_string()) {
                        i += 1;
                        let mut is_readonly = false;
                        if toks.get(i) == Some(&Tok::LParen) {
                            let rp = pm[i];
                            for t in &toks[i + 1..rp] {
                                if t == &Tok::Ident("readonly".to_string()) {
                                    is_readonly = true;
                                }
                            }
                            i = rp + 1;
                        }
                        let mut semi = i;
                        while semi < n && toks[semi] != Tok::Semi {
                            semi += 1;
                        }
                        let (_, _, base) = parse_base_type(toks, pm, &mut i, semi, &mut tenv)?;
                        let pty = wrap_declarator_pointers(base, toks, &mut i);
                        let Some(Tok::Ident(pname)) = toks.get(i).cloned() else {
                            return Err("Expected property name after @property".to_string());
                        };
                        let ivar_name = format!("_{pname}");
                        let setter_sel = if is_readonly {
                            None
                        } else {
                            Some(format!("set{}:", capitalize_first(&pname)))
                        };
                        spec.props.push(ObjcPropSpec {
                            name: pname.clone(),
                            ivar_name,
                            getter_sel: pname,
                            setter_sel,
                            ty: pty,
                        });
                        i = semi + 1;
                    } else {
                        i += 1;
                    }
                }
                if i < n {
                    i += 1;
                }
                tenv.objc_classes.insert(cls_name, spec);
                continue;
            }
            // `@implementation Cls [: Super] [{ ivars }] ... @end`
            Tok::AtIdent(kw) if kw == "implementation" => {
                let Some(Tok::Ident(cls_name)) = toks.get(i + 1).cloned() else {
                    return Err("Expected class name after @implementation".to_string());
                };
                i += 2;
                let mut super_name_opt = None;
                if toks.get(i) == Some(&Tok::Colon) {
                    if let Some(Tok::Ident(sn)) = toks.get(i + 1) {
                        super_name_opt = Some(sn.clone());
                    }
                    i += 2;
                }
                let mut spec = tenv.objc_classes.remove(&cls_name).unwrap_or(ObjcClassSpec {
                    name: cls_name.clone(),
                    super_name: super_name_opt.clone().unwrap_or_else(|| "NSObject".to_string()),
                    has_implementation: true,
                    ivars: Vec::new(),
                    props: Vec::new(),
                    methods: Vec::new(),
                    instance_size: 8,
                });
                if let Some(sn) = super_name_opt {
                    spec.super_name = sn;
                }
                spec.has_implementation = true;
                tenv.objc_classes.insert(cls_name.clone(), spec.clone());

                if toks.get(i) == Some(&Tok::LBrace) {
                    let cb = pm[i];
                    let structs_snap = tenv.structs.clone();
                    let tenv_snap = tenv.clone();
                    parse_objc_ivar_block(&mut spec, toks, pm, i + 1, cb, &structs_snap, &tenv_snap)?;
                    i = cb + 1;
                }

                // Auto-synthesize backing ivars `_prop` for all declared `@property` entries!
                for prop in &spec.props.clone() {
                    if !spec.ivars.iter().any(|iv| iv.name == prop.ivar_name) {
                        let al = prop.ty.align_of(&tenv.structs).clamp(1, 8);
                        let sz = prop.ty.size_of(&tenv.structs).max(1);
                        let off = align_up(spec.instance_size, al);
                        spec.ivars.push(ObjcIvarSpec {
                            name: prop.ivar_name.clone(),
                            ty: prop.ty.clone(),
                            offset: off,
                            size: sz,
                            align_log2: al.trailing_zeros(),
                        });
                        spec.instance_size = align_up(off + sz, 8);
                    }
                }

                let mut defined_sels: HashSet<String> = HashSet::new();
                while i < n && toks[i] != Tok::AtIdent("end".to_string()) {
                    if toks[i] == Tok::AtIdent("synthesize".to_string()) {
                        while i < n && toks[i] != Tok::Semi {
                            i += 1;
                        }
                        if i < n {
                            i += 1;
                        }
                        continue;
                    }
                    if matches!(toks[i], Tok::Minus | Tok::Plus) {
                        let is_class_m = toks[i] == Tok::Plus;
                        i += 1;
                        let mut ret_ty = CType::ObjcId(None);
                        if toks.get(i) == Some(&Tok::LParen) {
                            let rp = pm[i];
                            let mut tp = i + 1;
                            let (_, rt) = parse_base_type_and_ptrs(toks, pm, &mut tp, rp, &tenv)?;
                            ret_ty = rt;
                            i = rp + 1;
                        }
                        let mut selector = String::new();
                        let mut user_arg_tys = Vec::new();
                        let mut params = vec![
                            ParamDecl {
                                name: "self".to_string(),
                                ty: CType::ObjcId(Some(cls_name.clone())),
                            },
                            ParamDecl {
                                name: "_cmd".to_string(),
                                ty: CType::ObjcId(None),
                            },
                        ];
                        while i < n && toks[i] != Tok::LBrace && toks[i] != Tok::Semi {
                            let Some(Tok::Ident(part)) = toks.get(i).cloned() else {
                                return Err("Malformed Objective-C method selector".to_string());
                            };
                            i += 1;
                            selector.push_str(&part);
                            if toks.get(i) == Some(&Tok::Colon) {
                                selector.push(':');
                                i += 1;
                                let mut arg_ty = CType::ObjcId(None);
                                if toks.get(i) == Some(&Tok::LParen) {
                                    let rp = pm[i];
                                    let mut tp = i + 1;
                                    let (_, at) =
                                        parse_base_type_and_ptrs(toks, pm, &mut tp, rp, &tenv)?;
                                    arg_ty = at;
                                    i = rp + 1;
                                }
                                let Some(Tok::Ident(aname)) = toks.get(i).cloned() else {
                                    return Err("Expected ObjC method parameter name".to_string());
                                };
                                user_arg_tys.push(arg_ty.clone());
                                params.push(ParamDecl {
                                    name: aname,
                                    ty: arg_ty,
                                });
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        if params.len() > 8 {
                            return Err("ObjC method > 6 user args routed to Clang lane".to_string());
                        }
                        if toks.get(i) == Some(&Tok::LBrace) {
                            let cb = pm[i];
                            let prefix = if is_class_m { '+' } else { '-' };
                            let imp_sym = format!("{prefix}[{cls_name} {selector}]");
                            defined_sels.insert(format!("{prefix}{selector}"));
                            spec.methods.push(ObjcMethodSummary {
                                selector: selector.clone(),
                                is_class_method: is_class_m,
                                ret_ty: ret_ty.clone(),
                                arg_tys: user_arg_tys,
                                imp_sym: imp_sym.clone(),
                            });
                            funcs.push(ParsedFuncDecl {
                                macho_sym: imp_sym.clone(),
                                c_name: imp_sym,
                                is_static: true, // Local IMP symbol referenced via `__objc_const` method_list_t!
                                is_objc_method: true,
                                is_variadic: false,
                                objc_class_ctx: if is_class_m { None } else { Some(cls_name.clone()) },
                                ret_ty,
                                params,
                                body: FuncBodySource::Tokens {
                                    start: i + 1,
                                    end: cb,
                                },
                            });
                            i = cb + 1;
                        } else if toks.get(i) == Some(&Tok::Semi) {
                            i += 1;
                        }
                    } else {
                        i += 1;
                    }
                }
                if i < n {
                    i += 1;
                }

                // Synthesize missing `@property` getters & setters!
                for prop in &spec.props.clone() {
                    let gkey = format!("-{}", prop.getter_sel);
                    if !defined_sels.contains(&gkey) {
                        let imp_sym = format!("-[{cls_name} {}]", prop.getter_sel);
                        spec.methods.push(ObjcMethodSummary {
                            selector: prop.getter_sel.clone(),
                            is_class_method: false,
                            ret_ty: prop.ty.clone(),
                            arg_tys: Vec::new(),
                            imp_sym: imp_sym.clone(),
                        });
                        funcs.push(ParsedFuncDecl {
                            macho_sym: imp_sym.clone(),
                            c_name: imp_sym,
                            is_static: true,
                            is_objc_method: true,
                            is_variadic: false,
                            objc_class_ctx: Some(cls_name.clone()),
                            ret_ty: prop.ty.clone(),
                            params: vec![
                                ParamDecl {
                                    name: "self".to_string(),
                                    ty: CType::ObjcId(Some(cls_name.clone())),
                                },
                                ParamDecl {
                                    name: "_cmd".to_string(),
                                    ty: CType::ObjcId(None),
                                },
                            ],
                            body: FuncBodySource::SynthesizedGetter {
                                ivar_name: prop.ivar_name.clone(),
                            },
                        });
                    }
                    if let Some(ssel) = &prop.setter_sel {
                        let skey = format!("-{ssel}");
                        if !defined_sels.contains(&skey) {
                            let imp_sym = format!("-[{cls_name} {ssel}]");
                            spec.methods.push(ObjcMethodSummary {
                                selector: ssel.clone(),
                                is_class_method: false,
                                ret_ty: CType::Void,
                                arg_tys: vec![prop.ty.clone()],
                                imp_sym: imp_sym.clone(),
                            });
                            funcs.push(ParsedFuncDecl {
                                macho_sym: imp_sym.clone(),
                                c_name: imp_sym,
                                is_static: true,
                                is_objc_method: true,
                                is_variadic: false,
                                objc_class_ctx: Some(cls_name.clone()),
                                ret_ty: CType::Void,
                                params: vec![
                                    ParamDecl {
                                        name: "self".to_string(),
                                        ty: CType::ObjcId(Some(cls_name.clone())),
                                    },
                                    ParamDecl {
                                        name: "_cmd".to_string(),
                                        ty: CType::ObjcId(None),
                                    },
                                    ParamDecl {
                                        name: "__val".to_string(),
                                        ty: prop.ty.clone(),
                                    },
                                ],
                                body: FuncBodySource::SynthesizedSetter {
                                    ivar_name: prop.ivar_name.clone(),
                                },
                            });
                        }
                    }
                }
                tenv.objc_classes.insert(cls_name, spec);
                continue;
            }
            // `_Static_assert(expr, "msg");`
            Tok::Ident(kw)
                if (kw == "_Static_assert" || kw == "static_assert")
                    && toks.get(i + 1) == Some(&Tok::LParen) =>
            {
                i = pm[i + 1] + 1;
                if toks.get(i) == Some(&Tok::Semi) {
                    i += 1;
                }
                continue;
            }
            // `typedef ...;`
            Tok::Ident(kw) if kw == "typedef" => {
                i += 1;
                let (_, _, base) = parse_base_type(toks, pm, &mut i, n, &mut tenv)?;
                loop {
                    let (alias_opt, mut ty, _) =
                        parse_c99_declarator(base.clone(), toks, pm, &mut i, n, &mut tenv)?;
                    let Some(alias) = alias_opt else {
                        return Err("Expected alias identifier in `typedef`".to_string());
                    };
                    // Raw function typedef `typedef int FnType(int, int);` -> treat as `FnPtr` for convenience
                    if toks.get(i) == Some(&Tok::LParen) {
                        let rp = pm[i];
                        let (fp_ps, fp_v) = parse_fnptr_sig_params(&toks[i + 1..rp], &mut tenv)?;
                        ty = CType::FnPtr {
                            ret: Box::new(ty),
                            params: fp_ps,
                            is_variadic: fp_v,
                        };
                        i = rp + 1;
                    }
                    tenv.typedefs.insert(alias, ty);
                    if toks.get(i) == Some(&Tok::Comma) {
                        i += 1;
                        continue;
                    }
                    if toks.get(i) == Some(&Tok::Semi) {
                        i += 1;
                        break;
                    }
                    return Err("Expected ';' at end of `typedef`".to_string());
                }
                continue;
            }
            // `extern "C" {` or `extern "C"`
            Tok::Ident(kw) if kw == "extern" && matches!(toks.get(i + 1), Some(Tok::Str(_))) => {
                if toks.get(i + 2) == Some(&Tok::LBrace) {
                    i += 3;
                } else {
                    i += 2;
                }
                continue;
            }
            _ => {}
        }

        // Top-level `struct Tag { ... };`, `enum [Tag] { ... };`, function, or global variable!
        let (is_static, is_extern, base_ty) = parse_base_type(toks, pm, &mut i, n, &mut tenv)?;
        if toks.get(i) == Some(&Tok::Semi) {
            // Standalone `struct Foo { ... };` or `enum { ... };`
            i += 1;
            continue;
        }

        // Check inside-out function returning function pointer: `Ret (*fn_name(OuterParams))(InnerParams)`!
        if toks.get(i) == Some(&Tok::LParen) && toks.get(i + 1) == Some(&Tok::Star) {
            let inner_rp = pm[i];
            if let (Some(Tok::Ident(fn_nm)), Some(&Tok::LParen)) =
                (toks.get(i + 2).cloned(), toks.get(i + 3))
            {
                let outer_params_rp = pm[i + 3];
                if outer_params_rp + 1 == inner_rp && toks.get(inner_rp + 1) == Some(&Tok::LParen) {
                    let ret_fp_params_lp = inner_rp + 1;
                    let ret_fp_params_rp = pm[ret_fp_params_lp];
                    let ret_base = wrap_declarator_pointers(base_ty.clone(), toks, &mut { 0usize });
                    let _ = ret_base;
                    let (ret_fp_ps, ret_fp_v) = parse_fnptr_sig_params(
                        &toks[ret_fp_params_lp + 1..ret_fp_params_rp],
                        &mut tenv,
                    )?;
                    let ret_fp_ty = CType::FnPtr {
                        ret: Box::new(base_ty.clone()),
                        params: ret_fp_ps,
                        is_variadic: ret_fp_v,
                    };
                    let after_all = ret_fp_params_rp + 1;
                    let outer_slice = &toks[i + 4..outer_params_rp];
                    if toks.get(after_all) == Some(&Tok::Semi) {
                        let (ptys, is_var) = parse_fnptr_sig_params(outer_slice, &mut tenv)?;
                        fn_protos.insert(
                            fn_nm,
                            FnProtoSig {
                                ret_ty: ret_fp_ty,
                                param_tys: ptys,
                                is_variadic: is_var,
                                
                            },
                        );
                        i = after_all + 1;
                        continue;
                    }
                    if toks.get(after_all) == Some(&Tok::LBrace) {
                        let (params, is_var) = parse_param_list_ext(outer_slice, pm, &mut tenv)?;
                        let cb = pm[after_all];
                        funcs.push(ParsedFuncDecl {
                            macho_sym: format!("_{fn_nm}"),
                            c_name: fn_nm,
                            is_static,
                            is_objc_method: false,
                            is_variadic: is_var,
                            objc_class_ctx: None,
                            ret_ty: ret_fp_ty,
                            params,
                            body: FuncBodySource::Tokens {
                                start: after_all + 1,
                                end: cb,
                            },
                        });
                        i = cb + 1;
                        continue;
                    }
                }
            }
        }

        let (decl_name_opt, first_ty, first_unsized) =
            parse_c99_declarator(base_ty.clone(), toks, pm, &mut i, n, &mut tenv)?;
        let Some(decl_name) = decl_name_opt else {
            return Err("Complex top-level declarator routed to Clang lane".to_string());
        };

        // Function prototype or definition `name(...)`
        if !first_unsized && !matches!(first_ty, CType::Array(_, _)) && toks.get(i) == Some(&Tok::LParen) {
            let rp = pm[i];
            let after_rp = rp + 1;
            if toks.get(after_rp) == Some(&Tok::Semi) {
                let p_slice = &toks[i + 1..rp];
                let (ptys, is_var) =
                    parse_fnptr_sig_params(p_slice, &mut tenv).unwrap_or_else(|_| {
                        (
                            Vec::new(),
                            p_slice.contains(&Tok::Ellipsis),
                        )
                    });
                let _has_byval = matches!(first_ty, CType::Struct(_))
                    || ptys.iter().any(|t| matches!(t, CType::Struct(_)));
                fn_protos.insert(
                    decl_name,
                    FnProtoSig {
                        ret_ty: first_ty,
                        param_tys: ptys,
                        is_variadic: is_var,
                        
                    },
                );
                i = after_rp + 1;
                continue;
            }
            if toks.get(after_rp) == Some(&Tok::LBrace) {
                let (params, is_var) = parse_param_list_ext(&toks[i + 1..rp], pm, &mut tenv)?;
                let cb = pm[after_rp];
                funcs.push(ParsedFuncDecl {
                    macho_sym: format!("_{decl_name}"),
                    c_name: decl_name,
                    is_static,
                    is_objc_method: false,
                    is_variadic: is_var,
                    objc_class_ctx: None,
                    ret_ty: first_ty,
                    params,
                    body: FuncBodySource::Tokens {
                        start: after_rp + 1,
                        end: cb,
                    },
                });
                i = cb + 1;
                continue;
            }
            return Err(format!("Unsupported function trailer after `{decl_name}(...)`"));
        }

        // Otherwise: Global / static / extern variable declaration(s)!
        let mut cur_name = decl_name;
        let mut cur_ty = first_ty;
        let mut cur_unsized = first_unsized;
        loop {
            let unsized_first = cur_unsized;

            if is_extern && toks.get(i) != Some(&Tok::Assign) {
                let mut ext_ty = cur_ty.clone();
                if unsized_first {
                    ext_ty = CType::Array(Box::new(ext_ty), 0);
                }
                extern_global_types.insert(cur_name.clone(), ext_ty);
                if !globals.iter().any(|g| g.c_name == cur_name) {
                    extern_globals.insert(cur_name.clone());
                }
            } else {
                extern_globals.remove(&cur_name);
                let (init_bytes, ptr_relocs) = if toks.get(i) == Some(&Tok::Assign) {
                    i += 1;
                    let init_end = find_top_init_end(toks, pm, i, n);
                    let (ib, rels, resolved_ty) = encode_global_initializer(
                        &cur_ty,
                        unsized_first,
                        toks,
                        pm,
                        &mut i,
                        init_end,
                        &tenv,
                    )?;
                    cur_ty = resolved_ty;
                    (ib, rels)
                } else {
                    if unsized_first {
                        return Err(format!("Unsized array `{cur_name}[]` without initializer"));
                    }
                    (vec![0u8; cur_ty.size_of(&tenv.structs).max(1)], Vec::new())
                };

                let g_align = cur_ty.align_of(&tenv.structs).clamp(1, 8);
                while data_bytes.len() % g_align != 0 {
                    data_bytes.push(0);
                }
                for (ag_sym, ag_ty, ag_bytes, ag_rels) in tenv.anon_globals.borrow_mut().drain(..) {
                    let ag_align = ag_ty.align_of(&tenv.structs).clamp(1, 8);
                    while data_bytes.len() % ag_align != 0 {
                        data_bytes.push(0);
                    }
                    let ag_off = data_bytes.len();
                    data_bytes.extend_from_slice(&ag_bytes);
                    globals.push(GlobalVarDef {
                        macho_sym: format!("_{ag_sym}"),
                        c_name: ag_sym,
                        is_static: true,
                        ty: ag_ty,
                        offset_in_data: ag_off,
                        ptr_relocs: ag_rels,
                    });
                }
                let g_align2 = cur_ty.align_of(&tenv.structs).clamp(1, 8);
                while data_bytes.len() % g_align2 != 0 {
                    data_bytes.push(0);
                }
                let off_in_data = data_bytes.len();
                data_bytes.extend_from_slice(&init_bytes);
                tenv.global_types.insert(cur_name.clone(), cur_ty.clone());
                globals.push(GlobalVarDef {
                    macho_sym: format!("_{cur_name}"),
                    c_name: cur_name,
                    is_static,
                    ty: cur_ty,
                    offset_in_data: off_in_data,
                    ptr_relocs,
                });
            }

            if toks.get(i) == Some(&Tok::Comma) {
                i += 1;
                let (nxt_opt, nxt_ty, nxt_uns) =
                    parse_c99_declarator(base_ty.clone(), toks, pm, &mut i, n, &mut tenv)?;
                let Some(nxt_name) = nxt_opt else {
                    return Err("Expected variable name after ',' in global declaration".to_string());
                };
                cur_name = nxt_name;
                cur_ty = nxt_ty;
                cur_unsized = nxt_uns;
                continue;
            }
            if toks.get(i) == Some(&Tok::Semi) {
                i += 1;
                break;
            }
            return Err("Expected ',' or ';' after global variable declaration".to_string());
        }
    }

    // `gpucc`-style Dead-Static Function BFS Pruning (keeping all ObjC methods & exported functions live!)
    let mut name_to_idx: HashMap<String, usize> = HashMap::new();
    for (f_idx, f) in funcs.iter().enumerate() {
        name_to_idx.insert(f.c_name.clone(), f_idx);
    }
    let mut reachable = vec![false; funcs.len()];
    let mut queue = VecDeque::new();
    for (f_idx, f) in funcs.iter().enumerate() {
        if !f.is_static || f.is_objc_method {
            reachable[f_idx] = true;
            queue.push_back(f_idx);
        }
    }
    // Seed any `static` function referenced in global function-pointer tables / initializers!
    for g in &globals {
        for (_, rk) in &g.ptr_relocs {
            if let GlobalRelocKind::GlobalSym(sym) = rk {
                let raw_nm = sym.strip_prefix('_').unwrap_or(sym);
                if let Some(&t_idx) = name_to_idx.get(raw_nm) {
                    if !reachable[t_idx] {
                        reachable[t_idx] = true;
                        queue.push_back(t_idx);
                    }
                }
            }
        }
    }
    while let Some(cur_idx) = queue.pop_front() {
        if let FuncBodySource::Tokens { start, end } = funcs[cur_idx].body {
            for tok in &toks[start..end] {
                if let Tok::Ident(callee) = tok {
                    // Mark reachable both for direct calls `callee(...)` AND function-pointer decay `fp = callee` / `tbl = { callee }`!
                    if let Some(&t_idx) = name_to_idx.get(callee) {
                        if !reachable[t_idx] {
                            reachable[t_idx] = true;
                            queue.push_back(t_idx);
                        }
                    }
                }
            }
        }
    }
    let before_cnt = funcs.len();
    let live_funcs: Vec<ParsedFuncDecl> = funcs
        .into_iter()
        .enumerate()
        .filter_map(|(k, f)| if reachable[k] { Some(f) } else { None })
        .collect();

    Ok(ParsedModule {
        tenv,
        globals,
        extern_globals,
        extern_global_types,
        fn_protos,
        data_section_bytes: data_bytes,
        pruned_static_funcs: before_cnt - live_funcs.len(),
        funcs: live_funcs,
    })
}

fn seed_standard_c99_fn_protos() -> HashMap<String, FnProtoSig> {
    let mut m = HashMap::new();
    let void_p = CType::Ptr(Box::new(CType::Void));
    let char_p = CType::Ptr(Box::new(CType::i8()));
    let mut add = |names: &[&str], ret: CType, params: Vec<CType>, variadic: bool| {
        for &n in names {
            m.insert(
                n.to_string(),
                FnProtoSig {
                    ret_ty: ret.clone(),
                    param_tys: params.clone(),
                    is_variadic: variadic,
                    
                },
            );
        }
    };

    // Exact Darwin arm64 variadic ABI signatures (fixed args in X0..X7, variadic `...` args on 8B-aligned stack)!
    add(&["printf", "scanf", "warnx"], CType::i32(), vec![char_p.clone()], true);
    add(&["NSLog"], CType::Void, vec![CType::ObjcId(Some("NSString".to_string()))], true);
    add(&["fprintf", "fscanf"], CType::i32(), vec![void_p.clone(), char_p.clone()], true);
    add(&["sprintf", "sscanf"], CType::i32(), vec![char_p.clone(), char_p.clone()], true);
    add(&["asprintf"], CType::i32(), vec![CType::Ptr(Box::new(char_p.clone())), char_p.clone()], true);
    add(&["dprintf", "syslog"], CType::i32(), vec![CType::i32(), char_p.clone()], true);
    add(&["snprintf"], CType::i32(), vec![char_p.clone(), CType::u64(), char_p.clone()], true);
    add(&["open"], CType::i32(), vec![char_p.clone(), CType::i32()], true);
    add(&["fcntl"], CType::i32(), vec![CType::i32(), CType::i32()], true);
    add(&["ioctl"], CType::i32(), vec![CType::i32(), CType::u64()], true);
    add(&["err", "errx"], CType::Void, vec![CType::i32(), char_p.clone()], true);
    add(&["warn"], CType::Void, vec![char_p.clone()], true);

    // `<stdlib.h>` & `<string.h>` & `<strings.h>`
    add(&["malloc"], void_p.clone(), vec![CType::u64()], false);
    add(&["calloc"], void_p.clone(), vec![CType::u64(), CType::u64()], false);
    add(&["realloc"], void_p.clone(), vec![void_p.clone(), CType::u64()], false);
    add(&["free"], CType::Void, vec![void_p.clone()], false);
    add(&["memcpy", "memmove"], void_p.clone(), vec![void_p.clone(), void_p.clone(), CType::u64()], false);
    add(&["memset"], void_p.clone(), vec![void_p.clone(), CType::i32(), CType::u64()], false);
    add(&["memchr"], void_p, vec![CType::Ptr(Box::new(CType::Void)), CType::i32(), CType::u64()], false);
    add(&["memcmp"], CType::i32(), vec![char_p.clone(), char_p.clone(), CType::u64()], false);
    add(&["strlen"], CType::u64(), vec![char_p.clone()], false);
    add(&["strnlen"], CType::u64(), vec![char_p.clone(), CType::u64()], false);
    add(&["strcmp", "strcasecmp"], CType::i32(), vec![char_p.clone(), char_p.clone()], false);
    add(&["strncmp", "strncasecmp"], CType::i32(), vec![char_p.clone(), char_p.clone(), CType::u64()], false);
    add(&["strcpy", "strcat", "strstr", "strpbrk"], char_p.clone(), vec![char_p.clone(), char_p.clone()], false);
    add(&["strncpy", "strncat"], char_p.clone(), vec![char_p.clone(), char_p.clone(), CType::u64()], false);
    add(&["strchr", "strrchr"], char_p.clone(), vec![char_p.clone(), CType::i32()], false);
    add(&["strdup"], char_p.clone(), vec![char_p.clone()], false);
    add(&["strndup"], char_p.clone(), vec![char_p.clone(), CType::u64()], false);
    add(&["strerror"], char_p.clone(), vec![CType::i32()], false);
    add(&["getenv"], char_p.clone(), vec![char_p.clone()], false);
    add(&["atoi"], CType::i32(), vec![char_p.clone()], false);
    add(&["atol", "atoll"], CType::i64(), vec![char_p.clone()], false);
    add(&["atof"], CType::f64(), vec![char_p], false);
    add(&["abs"], CType::i32(), vec![CType::i32()], false);
    add(&["labs", "llabs"], CType::i64(), vec![CType::i64()], false);
    add(&["exit", "_exit"], CType::Void, vec![CType::i32()], false);
    add(&["abort"], CType::Void, vec![], false);
    add(&["perror"], CType::Void, vec![CType::char_ptr()], false);
    add(&["__error"], CType::Ptr(Box::new(CType::i32())), vec![], false);
    add(&["dirname", "basename"], CType::char_ptr(), vec![CType::char_ptr()], false);
    add(&["realpath"], CType::char_ptr(), vec![CType::char_ptr(), CType::char_ptr()], false);
    add(&["fopen", "freopen"], CType::Ptr(Box::new(CType::Void)), vec![CType::char_ptr(), CType::char_ptr()], false);
    add(&["fdopen"], CType::Ptr(Box::new(CType::Void)), vec![CType::i32(), CType::char_ptr()], false);
    add(&["fclose", "fflush", "feof", "ferror", "fileno"], CType::i32(), vec![CType::Ptr(Box::new(CType::Void))], false);
    add(&["fread", "fwrite"], CType::u64(), vec![CType::Ptr(Box::new(CType::Void)), CType::u64(), CType::u64(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["fputs"], CType::i32(), vec![CType::char_ptr(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["fputc"], CType::i32(), vec![CType::i32(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["fgets"], CType::char_ptr(), vec![CType::char_ptr(), CType::i32(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["fgetc"], CType::i32(), vec![CType::Ptr(Box::new(CType::Void))], false);
    add(&["fseek"], CType::i32(), vec![CType::Ptr(Box::new(CType::Void)), CType::i64(), CType::i32()], false);
    add(&["ftell"], CType::i64(), vec![CType::Ptr(Box::new(CType::Void))], false);
    add(&["qsort"], CType::Void, vec![CType::Ptr(Box::new(CType::Void)), CType::u64(), CType::u64(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["bsearch"], CType::Ptr(Box::new(CType::Void)), vec![CType::Ptr(Box::new(CType::Void)), CType::Ptr(Box::new(CType::Void)), CType::u64(), CType::u64(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["close", "isatty"], CType::i32(), vec![CType::i32()], false);
    add(&["read", "write"], CType::i64(), vec![CType::i32(), CType::Ptr(Box::new(CType::Void)), CType::u64()], false);
    add(&["access"], CType::i32(), vec![CType::char_ptr(), CType::i32()], false);
    add(&["unlink"], CType::i32(), vec![CType::char_ptr()], false);
    add(&["stat", "lstat"], CType::i32(), vec![CType::char_ptr(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["fstat"], CType::i32(), vec![CType::i32(), CType::Ptr(Box::new(CType::Void))], false);
    add(&["mkdir"], CType::i32(), vec![CType::char_ptr(), CType::u32()], false);
    add(&["time"], CType::i64(), vec![CType::Ptr(Box::new(CType::i64()))], false);
    add(&["localtime", "gmtime"], CType::Ptr(Box::new(CType::Struct("tm".to_string()))), vec![CType::Ptr(Box::new(CType::i64()))], false);
    add(&["mktime"], CType::i64(), vec![CType::Ptr(Box::new(CType::Struct("tm".to_string())))], false);
    add(&["strftime"], CType::u64(), vec![CType::char_ptr(), CType::u64(), CType::char_ptr(), CType::Ptr(Box::new(CType::Struct("tm".to_string())))], false);
    add(&["isdigit", "isalpha", "isalnum", "isspace", "isxdigit", "isupper", "islower", "isprint", "tolower", "toupper"], CType::i32(), vec![CType::i32()], false);
    add(&["strtol", "strtoll"], CType::i64(), vec![CType::char_ptr(), CType::Ptr(Box::new(CType::char_ptr())), CType::i32()], false);
    add(&["strtoul", "strtoull"], CType::u64(), vec![CType::char_ptr(), CType::Ptr(Box::new(CType::char_ptr())), CType::i32()], false);
    add(&["abort"], CType::Void, Vec::new(), false);

    // `<ctype.h>`
    add(
        &[
            "isalnum", "isalpha", "isascii", "isblank", "iscntrl", "isdigit",
            "isgraph", "islower", "isprint", "ispunct", "isspace", "isupper",
            "isxdigit", "tolower", "toupper", "putchar",
        ],
        CType::i32(),
        vec![CType::i32()],
        false,
    );

    // `<math.h>` (`double` -> `d0` & `float` -> `s0`)
    add(
        &[
            "fabs", "sqrt", "cbrt", "sin", "cos", "tan", "asin", "acos", "atan",
            "sinh", "cosh", "tanh", "exp", "exp2", "log", "log2", "log10",
            "floor", "ceil", "trunc", "round",
        ],
        CType::f64(),
        vec![CType::f64()],
        false,
    );
    add(
        &["pow", "atan2", "hypot", "fmod", "remainder", "fmin", "fmax", "copysign"],
        CType::f64(),
        vec![CType::f64(), CType::f64()],
        false,
    );
    add(
        &[
            "fabsf", "sqrtf", "cbrtf", "sinf", "cosf", "tanf", "asinf", "acosf", "atanf",
            "sinhf", "coshf", "tanhf", "expf", "exp2f", "logf", "log2f", "log10f",
            "floorf", "ceilf", "truncf", "roundf",
        ],
        CType::f32(),
        vec![CType::f32()],
        false,
    );
    add(
        &["powf", "atan2f", "hypotf", "fmodf", "fminf", "fmaxf", "copysignf"],
        CType::f32(),
        vec![CType::f32(), CType::f32()],
        false,
    );
    m
}

fn find_top_init_end(toks: &[Tok], pm: &[usize], mut p: usize, limit: usize) -> usize {
    while p < limit {
        match &toks[p] {
            Tok::LParen | Tok::LBracket | Tok::LBrace => p = pm[p] + 1,
            Tok::Comma | Tok::Semi => return p,
            _ => p += 1,
        }
    }
    limit
}

fn write_scalar_le(buf: &mut [u8], ty: &CType, val: i64) {
    match ty.size_of(&HashMap::new()) {
        1 => buf[0] = val as u8,
        2 => buf[..2].copy_from_slice(&(val as i16).to_le_bytes()),
        4 => buf[..4].copy_from_slice(&(val as i32).to_le_bytes()),
        _ => buf[..8].copy_from_slice(&val.to_le_bytes()),
    }
}

fn encode_global_initializer(
    ty: &CType,
    unsized_array: bool,
    toks: &[Tok],
    pm: &[usize],
    pos: &mut usize,
    limit: usize,
    tenv: &TypeEnv,
) -> Result<(Vec<u8>, Vec<(usize, GlobalRelocKind)>, CType), String> {
    // String literal initializing `char[]` or `const char *`
    if let Some(Tok::Str(sbytes)) = toks.get(*pos).cloned() {
        if unsized_array {
            *pos += 1;
            let mut b = sbytes.clone();
            b.push(0);
            let len = b.len();
            return Ok((b, Vec::new(), CType::Array(Box::new(CType::i8()), len)));
        }
        if let CType::Array(elem, len) = ty {
            if **elem == CType::i8() || **elem == CType::u8() {
                *pos += 1;
                let mut b = vec![0u8; *len];
                let copy_n = sbytes.len().min(*len);
                b[..copy_n].copy_from_slice(&sbytes[..copy_n]);
                return Ok((b, Vec::new(), ty.clone()));
            }
        }
        if matches!(ty, CType::Ptr(_)) {
            *pos += 1;
            return Ok((
                vec![0u8; 8],
                vec![(0, GlobalRelocKind::CString(sbytes))],
                ty.clone(),
            ));
        }
    }

    // `&sym` or bare `func_or_global_sym` pointer / function-pointer initializer!
    if matches!(ty, CType::Ptr(_) | CType::FnPtr { .. }) {
        // Unwrap optional leading cast `((void*)0)` or `(FnType)my_fn`
        let mut probe = *pos;
        while probe < limit && toks[probe] == Tok::LParen {
            let rp = pm[probe];
            if rp + 1 < limit && tenv.is_type_start(toks, probe + 1) {
                probe = rp + 1;
            } else if rp + 1 == limit {
                // Outer parens `(expr)`
                let mut inner_p = probe + 1;
                let res =
                    encode_global_initializer(ty, false, toks, pm, &mut inner_p, rp, tenv)?;
                *pos = limit;
                return Ok(res);
            } else {
                break;
            }
        }
        if toks.get(probe) == Some(&Tok::Str(Vec::new())) || matches!(toks.get(probe), Some(Tok::Str(_))) {
            if let Some(Tok::Str(sb)) = toks.get(probe).cloned() {
                *pos = probe + 1;
                return Ok((
                    vec![0u8; 8],
                    vec![(0, GlobalRelocKind::CString(sb))],
                    ty.clone(),
                ));
            }
        }
        if toks.get(probe) == Some(&Tok::Amp) {
            if let Some(Tok::Ident(gname)) = toks.get(probe + 1).cloned() {
                if probe + 2 == limit {
                    *pos = limit;
                    return Ok((
                        vec![0u8; 8],
                        vec![(0, GlobalRelocKind::GlobalSym(format!("_{gname}")))],
                        ty.clone(),
                    ));
                }
            }
            if toks.get(probe + 1) == Some(&Tok::LParen) {
                let crp = pm[probe + 1];
                if crp + 1 < limit
                    && toks.get(crp + 1) == Some(&Tok::LBrace)
                    && pm[crp + 1] + 1 == limit
                    && tenv.is_type_start(toks, probe + 2)
                {
                    let mut ctp = probe + 2;
                    let mut tmp_env = tenv.clone();
                    let (_, _, cb_ty) = parse_base_type(toks, pm, &mut ctp, crp, &mut tmp_env)?;
                    let (_, comp_ty, comp_unsized) =
                        parse_c99_declarator(cb_ty, toks, pm, &mut ctp, crp, &mut tmp_env)?;
                    if ctp == crp {
                        let mut brace_p = crp + 1;
                        let (ag_bytes, ag_rels, resolved_comp_ty) = encode_global_initializer(
                            &comp_ty,
                            comp_unsized,
                            toks,
                            pm,
                            &mut brace_p,
                            limit,
                            tenv,
                        )?;
                        let mut ag_vec = tenv.anon_globals.borrow_mut();
                        let ag_id = ag_vec.len() + tenv.global_types.len() * 1024;
                        let ag_sym = format!("__gcomp_{ag_id}");
                        ag_vec.push((ag_sym.clone(), resolved_comp_ty, ag_bytes, ag_rels));
                        drop(ag_vec);
                        *pos = limit;
                        return Ok((
                            vec![0u8; 8],
                            vec![(0, GlobalRelocKind::GlobalSym(format!("_{ag_sym}")))],
                            ty.clone(),
                        ));
                    }
                }
            }
        }
        if let Some(Tok::Ident(gname)) = toks.get(probe).cloned() {
            if probe + 1 == limit && !tenv.enums.contains_key(&gname) {
                *pos = limit;
                return Ok((
                    vec![0u8; 8],
                    vec![(0, GlobalRelocKind::GlobalSym(format!("_{gname}")))],
                    ty.clone(),
                ));
            }
        }
    }

    // Brace-enclosed `{ ... }` array or struct initializer (supporting designated `[IDX] = val` & `.field = val`!)
    if toks.get(*pos) == Some(&Tok::LBrace) {
        let cb = pm[*pos];
        let mut ip = *pos + 1;
        *pos = cb + 1;

        if unsized_array {
            let esz = ty.size_of(&tenv.structs).max(1);
            let mut elems_buf: Vec<u8> = Vec::new();
            let mut rels_map: BTreeMap<usize, GlobalRelocKind> = BTreeMap::new();
            let mut cur_idx = 0usize;
            let mut max_len = 0usize;
            while ip < cb {
                if toks[ip] == Tok::Comma {
                    ip += 1;
                    continue;
                }
                if toks[ip] == Tok::LBracket {
                    let rb = pm[ip];
                    let mut ep = ip + 1;
                    cur_idx = eval_const_expr(toks, pm, &mut ep, rb, tenv)? as usize;
                    ip = rb + 1;
                    if toks.get(ip) == Some(&Tok::Assign) {
                        ip += 1;
                    }
                }
                let e_end = find_top_init_end(toks, pm, ip, cb);
                let (eb, er, _) =
                    encode_global_initializer(ty, false, toks, pm, &mut ip, e_end, tenv)?;
                let needed_len = cur_idx + 1;
                if needed_len > max_len {
                    max_len = needed_len;
                    elems_buf.resize(max_len * esz, 0);
                }
                let base_off = cur_idx * esz;
                elems_buf[base_off..base_off + eb.len().min(esz)]
                    .copy_from_slice(&eb[..eb.len().min(esz)]);
                for r_clear in base_off..base_off + esz {
                    rels_map.remove(&r_clear);
                }
                for (ro, rk) in er {
                    rels_map.insert(base_off + ro, rk);
                }
                cur_idx += 1;
                if toks.get(ip) == Some(&Tok::Comma) {
                    ip += 1;
                }
            }
            if max_len == 0 {
                max_len = 1;
                elems_buf.resize(esz, 0);
            }
            return Ok((
                elems_buf,
                rels_map.into_iter().collect(),
                CType::Array(Box::new(ty.clone()), max_len),
            ));
        }

        match ty {
            CType::Array(elem_ty, len) => {
                let esz = elem_ty.size_of(&tenv.structs).max(1);
                let mut buf = vec![0u8; esz * (*len)];
                let mut rels_map: BTreeMap<usize, GlobalRelocKind> = BTreeMap::new();
                let mut idx = 0usize;
                while ip < cb {
                    if toks[ip] == Tok::Comma {
                        ip += 1;
                        continue;
                    }
                    if toks[ip] == Tok::LBracket {
                        let rb = pm[ip];
                        let mut ep = ip + 1;
                        idx = eval_const_expr(toks, pm, &mut ep, rb, tenv)? as usize;
                        ip = rb + 1;
                        if toks.get(ip) == Some(&Tok::Assign) {
                            ip += 1;
                        }
                    }
                    let e_end = find_top_init_end(toks, pm, ip, cb);
                    let (eb, er, _) =
                        encode_global_initializer(elem_ty, false, toks, pm, &mut ip, e_end, tenv)?;
                    if idx < *len {
                        let base_off = idx * esz;
                        let copy_n = eb.len().min(esz);
                        buf[base_off..base_off + copy_n].copy_from_slice(&eb[..copy_n]);
                        for r_clear in base_off..base_off + esz {
                            rels_map.remove(&r_clear);
                        }
                        for (ro, rk) in er {
                            rels_map.insert(base_off + ro, rk);
                        }
                    }
                    idx += 1;
                    if toks.get(ip) == Some(&Tok::Comma) {
                        ip += 1;
                    }
                }
                return Ok((buf, rels_map.into_iter().collect(), ty.clone()));
            }
            CType::Struct(sname) => {
                let Some(sdef) = tenv.structs.get(sname).cloned() else {
                    return Err(format!("Unknown struct `{sname}` in global initializer"));
                };
                let mut buf = vec![0u8; sdef.size];
                let mut rels = Vec::new();
                let mut f_idx = 0usize;
                while ip < cb {
                    if toks[ip] == Tok::Comma {
                        ip += 1;
                        continue;
                    }
                    let field_owned: StructField = if toks[ip] == Tok::Dot {
                        let mut cur_sdef = sdef.clone();
                        let mut acc_off = 0usize;
                        let mut last_ty = CType::Void;
                        let mut first_done = false;
                        while toks.get(ip) == Some(&Tok::Dot) {
                            let Some(Tok::Ident(fnm)) = toks.get(ip + 1).cloned() else {
                                return Err("Expected field name after '.' in designated initializer".to_string());
                            };
                            let Some((pos_f, fd)) =
                                cur_sdef.fields.iter().enumerate().find(|(_, f)| f.name == fnm)
                            else {
                                return Err(format!("Unknown field `.{fnm}` in `struct {}`", cur_sdef.name));
                            };
                            if !first_done {
                                f_idx = pos_f + 1;
                                first_done = true;
                            }
                            acc_off += fd.offset;
                            last_ty = fd.ty.clone();
                            ip += 2;
                            if toks.get(ip) == Some(&Tok::Dot) {
                                let CType::Struct(sub_sn) = &last_ty else {
                                    return Err("Chained `.a.b` designator on non-struct/union member".to_string());
                                };
                                cur_sdef = tenv
                                    .structs
                                    .get(sub_sn)
                                    .cloned()
                                    .ok_or_else(|| format!("Unknown sub-struct `{sub_sn}`"))?;
                            }
                        }
                        if toks.get(ip) != Some(&Tok::Assign) {
                            return Err("Expected '=' after `.field` in designated initializer".to_string());
                        }
                        ip += 1;
                        StructField {
                            name: String::new(),
                            offset: acc_off,
                            ty: last_ty,
                        }
                    } else {
                        let Some(fd) = sdef.fields.get(f_idx) else {
                            break;
                        };
                        f_idx += 1;
                        fd.clone()
                    };
                    let field = &field_owned;
                    let e_end = find_top_init_end(toks, pm, ip, cb);
                    let (fb, fr, _) =
                        encode_global_initializer(&field.ty, false, toks, pm, &mut ip, e_end, tenv)?;
                    buf[field.offset..field.offset + fb.len()].copy_from_slice(&fb);
                    for (ro, rk) in fr {
                        rels.push((field.offset + ro, rk));
                    }
                    if toks.get(ip) == Some(&Tok::Comma) {
                        ip += 1;
                    }
                }
                return Ok((buf, rels, ty.clone()));
            }
            _ => {}
        }
    }

    // Floating-point global initializer (`[+/-] 3.14` or integer literal promoted to float/double)
    if let CType::Float { bytes } = ty {
        let mut sign = 1.0f64;
        if toks.get(*pos) == Some(&Tok::Minus) {
            sign = -1.0;
            *pos += 1;
        } else if toks.get(*pos) == Some(&Tok::Plus) {
            *pos += 1;
        }
        let fv = match toks.get(*pos) {
            Some(Tok::Float { bits_f64, .. }) => {
                *pos += 1;
                f64::from_bits(*bits_f64) * sign
            }
            _ => (eval_const_expr(toks, pm, pos, limit, tenv)? as f64) * sign,
        };
        let buf = if *bytes == 4 {
            (fv as f32).to_le_bytes().to_vec()
        } else {
            fv.to_le_bytes().to_vec()
        };
        return Ok((buf, Vec::new(), ty.clone()));
    }

    // Scalar constant expression
    let val = eval_const_expr(toks, pm, pos, limit, tenv)?;
    let sz = ty.size_of(&tenv.structs).max(1);
    let mut buf = vec![0u8; sz];
    write_scalar_le(&mut buf, ty, val);
    Ok((buf, Vec::new(), ty.clone()))
}

// ============================================================================
// Stage 3B: Unified Lvalue + Expression & Statement Compiler → 51-Opcode `Arm64IrOp`
// ============================================================================

#[derive(Debug, Clone, Copy)]
enum RelocTarget {
    CallSym(usize),
    CString(usize),
    ObjcSelRef(usize),
    GlobalData(usize),
    ObjcIvarOffset(usize), // index into `ivar_symbols`
    ObjcSuperRef(usize),   // index into `superref_classes`
}

#[derive(Debug, Clone, Copy)]
struct PendingTextReloc {
    ir_index: usize,
    is_page21: bool,
    is_branch26: bool,
    is_got_load: bool,
    target: RelocTarget,
}

#[derive(Debug, Clone)]
struct LocalVar {
    sp_offset: u32,
    ty: CType,
}

struct BreakContinueCtx {
    is_loop: bool,
    continue_ops: Vec<usize>,
    break_ops: Vec<usize>,
    continue_pc: Option<usize>,
}

// Arm64IrOp opcodes matching 51-opcode `gpu_aarch64_encode`
const OP_STP_FP_LR_PRE: u32 = 1;
const OP_LDP_FP_LR_POST: u32 = 2;
const OP_MOV_FP_SP: u32 = 3;
const OP_SUB_SP_IMM: u32 = 4;
const OP_ADD_SP_IMM: u32 = 5;
const OP_RET: u32 = 6;
const OP_MOVZ_X: u32 = 7;
const OP_MOVK_X: u32 = 8;
const OP_ADD_X: u32 = 10;
const OP_SUB_X: u32 = 11;
const OP_MUL_X: u32 = 12;
const OP_SDIV_X: u32 = 13;
const OP_MSUB_X: u32 = 14;
const OP_AND_X: u32 = 15;
const OP_ORR_X: u32 = 16;
const OP_EOR_X: u32 = 17;
const OP_LSLV_X: u32 = 18;
const OP_ASRV_X: u32 = 19;
const OP_CMP_X: u32 = 20;
const OP_CSET_X: u32 = 21;
const OP_B_IMM26: u32 = 24;
const OP_CBZ_X: u32 = 25;
const OP_CBNZ_X: u32 = 26;
const OP_BL_SYM: u32 = 27;
const OP_ADRP_X: u32 = 28;
const OP_ADD_PAGEOFF12: u32 = 29;
const OP_LDR_PAGEOFF12: u32 = 30;
const OP_ADD_X_IMM12: u32 = 31;
const OP_STR_SP_UOFF: u32 = 32;
const OP_LDR_SP_UOFF: u32 = 33;
const OP_LDR_X_MEM: u32 = 34;
const OP_STR_X_MEM: u32 = 35;
const OP_LDRSB_X_MEM: u32 = 36;
const OP_STRB_W_MEM: u32 = 37;
const OP_SXTW_X: u32 = 38;
const OP_UDIV_X: u32 = 39;
const OP_LSRV_X: u32 = 40;
const OP_UXTW_X: u32 = 41;
const OP_LDRB_U_MEM: u32 = 42;
const OP_LDRSH_X_MEM: u32 = 43;
const OP_LDRH_U_MEM: u32 = 44;
const OP_STRH_W_MEM: u32 = 45;
const OP_LDRSW_X_MEM: u32 = 46;
const OP_LDRW_U_MEM: u32 = 47;
const OP_STRW_MEM: u32 = 48;
const OP_LDRSW_PAGEOFF12: u32 = 49;
const OP_ADD_SP_TO_REG: u32 = 50;
const OP_BLR_REG: u32 = 51;
const OP_FMOV_D_X: u32 = 52;
const OP_FMOV_X_D: u32 = 53;
const OP_FMOV_S_W: u32 = 54;
const OP_FMOV_W_S: u32 = 55;
const OP_FCVT_D_S: u32 = 56;
const OP_FCVT_S_D: u32 = 57;
const OP_SCVTF_D_X: u32 = 58;
const OP_UCVTF_D_X: u32 = 59;
const OP_FCVTZS_X_D: u32 = 60;
const OP_FADD_D: u32 = 61;
const OP_FSUB_D: u32 = 62;
const OP_FMUL_D: u32 = 63;
const OP_FDIV_D: u32 = 64;
const OP_FCMP_D: u32 = 65;
const OP_FNEG_D: u32 = 66;
#[allow(dead_code)]
const OP_MOV_REG_X: u32 = 67;

// Condition codes for `CSET_X`
const COND_EQ: u32 = 0;
const COND_NE: u32 = 1;
const COND_HS: u32 = 2; // unsigned >=
const COND_LO: u32 = 3; // unsigned <
const COND_HI: u32 = 8; // unsigned >
const COND_LS: u32 = 9; // unsigned <=
const COND_GE: u32 = 10; // signed >=
const COND_LT: u32 = 11; // signed <
const COND_GT: u32 = 12; // signed >
const COND_LE: u32 = 13; // signed <=

#[inline]
fn pack_regs(rd: u32, rn: u32, rm: u32, cond: u32) -> u32 {
    (rd & 0x1F) | ((rn & 0x1F) << 8) | ((rm & 0x1F) << 16) | ((cond & 0xF) << 24)
}

#[derive(Debug, Clone)]
enum LValLoc {
    /// Address materialized into `x0`.
    MemoryAddr(CType),
    /// Objective-C dot-syntax property on an object expression whose pointer is saved at `recv_slot`.
    ObjcProp {
        recv_slot: u32,
        getter_sel: String,
        setter_sel: Option<String>,
        ty: CType,
    },
}

struct ModuleEmitter<'a> {
    toks: &'a [Tok],
    pair_match: &'a [usize],
    tenv: TypeEnv,
    globals: Vec<GlobalVarDef>,
    data_bytes: Vec<u8>,
    extern_globals: HashSet<String>,
    extern_global_types: HashMap<String, CType>,
    defined_tu_funcs: HashSet<String>,
    global_name_map: HashMap<String, usize>,
    func_ret_map: HashMap<String, CType>,
    fn_protos: HashMap<String, FnProtoSig>,
    ir: Vec<[u32; 4]>,
    text_relocs: Vec<PendingTextReloc>,
    func_offsets: Vec<(String, bool, usize)>,
    call_syms: Vec<String>,
    call_sym_map: HashMap<String, usize>,
    cstrings: Vec<Vec<u8>>,
    cstring_map: HashMap<Vec<u8>, usize>,
    objc_selectors: Vec<String>,
    objc_sel_map: HashMap<String, usize>,
    ivar_syms: Vec<String>,
    ivar_sym_map: HashMap<String, usize>,
    superref_classes: Vec<String>,
    superref_map: HashMap<String, usize>,
}

impl<'a> ModuleEmitter<'a> {
    fn new(idx: &'a IndexedTokens, pmod: &'a ParsedModule) -> Self {
        let mut gmap = HashMap::new();
        for (gi, g) in pmod.globals.iter().enumerate() {
            gmap.insert(g.c_name.clone(), gi);
        }
        let mut fmap = HashMap::new();
        let mut protos = pmod.fn_protos.clone();
        for (pname, psig) in &pmod.fn_protos {
            fmap.insert(pname.clone(), psig.ret_ty.clone());
        }
        let mut def_funcs = HashSet::new();
        for f in &pmod.funcs {
            if !f.is_objc_method {
                def_funcs.insert(f.c_name.clone());
                fmap.insert(f.c_name.clone(), f.ret_ty.clone());
                let _has_bv = matches!(f.ret_ty, CType::Struct(_))
                    || f.params.iter().any(|p| matches!(p.ty, CType::Struct(_)));
                protos.insert(
                    f.c_name.clone(),
                    FnProtoSig {
                        ret_ty: f.ret_ty.clone(),
                        param_tys: f.params.iter().map(|p| p.ty.clone()).collect(),
                        is_variadic: f.is_variadic,
                    },
                );
            }
        }
        Self {
            toks: &idx.tokens,
            pair_match: &idx.pair_match,
            tenv: pmod.tenv.clone(),
            globals: pmod.globals.clone(),
            data_bytes: pmod.data_section_bytes.clone(),
            extern_globals: pmod.extern_globals.clone(),
            extern_global_types: pmod.extern_global_types.clone(),
            defined_tu_funcs: def_funcs,
            global_name_map: gmap,
            func_ret_map: fmap,
            fn_protos: protos,
            ir: Vec::with_capacity(pmod.funcs.len() * 48),
            text_relocs: Vec::new(),
            func_offsets: Vec::with_capacity(pmod.funcs.len()),
            call_syms: Vec::new(),
            call_sym_map: HashMap::new(),
            cstrings: Vec::new(),
            cstring_map: HashMap::new(),
            objc_selectors: Vec::new(),
            objc_sel_map: HashMap::new(),
            ivar_syms: Vec::new(),
            ivar_sym_map: HashMap::new(),
            superref_classes: Vec::new(),
            superref_map: HashMap::new(),
        }
    }

    fn extern_global_types_lookup(&self, name: &str) -> Option<CType> {
        self.extern_global_types.get(name).cloned()
    }

    fn try_load_function_address(&mut self, name: &str) -> Option<CType> {
        if self.defined_tu_funcs.contains(name) {
            self.emit_load_tu_func_addr(0, &format!("_{name}"));
            if let Some(psig) = self.fn_protos.get(name) {
                return Some(CType::FnPtr {
                    ret: Box::new(psig.ret_ty.clone()),
                    params: psig.param_tys.clone(),
                    is_variadic: psig.is_variadic,
                });
            }
            return Some(CType::FnPtr {
                ret: Box::new(CType::i64()),
                params: Vec::new(),
                is_variadic: false,
            });
        }
        if let Some(psig) = self.fn_protos.get(name).cloned() {
            self.emit_load_got_sym(0, &format!("_{name}"));
            return Some(CType::FnPtr {
                ret: Box::new(psig.ret_ty),
                params: psig.param_tys,
                is_variadic: psig.is_variadic,
            });
        }
        None
    }

    fn intern_call_sym(&mut self, macho_sym: &str) -> usize {
        if let Some(&idx) = self.call_sym_map.get(macho_sym) {
            return idx;
        }
        let idx = self.call_syms.len();
        self.call_syms.push(macho_sym.to_string());
        self.call_sym_map.insert(macho_sym.to_string(), idx);
        idx
    }

    fn intern_cstring(&mut self, raw: &[u8]) -> usize {
        if let Some(&idx) = self.cstring_map.get(raw) {
            return idx;
        }
        let idx = self.cstrings.len();
        self.cstrings.push(raw.to_vec());
        self.cstring_map.insert(raw.to_vec(), idx);
        idx
    }

    fn intern_selector(&mut self, sel: &str) -> usize {
        if let Some(&idx) = self.objc_sel_map.get(sel) {
            return idx;
        }
        let idx = self.objc_selectors.len();
        self.objc_selectors.push(sel.to_string());
        self.objc_sel_map.insert(sel.to_string(), idx);
        idx
    }

    fn intern_ivar_sym(&mut self, cls: &str, ivar: &str) -> usize {
        let sym = format!("_OBJC_IVAR_$_{cls}.{ivar}");
        if let Some(&idx) = self.ivar_sym_map.get(&sym) {
            return idx;
        }
        let idx = self.ivar_syms.len();
        self.ivar_syms.push(sym.clone());
        self.ivar_sym_map.insert(sym, idx);
        idx
    }

    fn intern_superref(&mut self, cls: &str) -> usize {
        if let Some(&idx) = self.superref_map.get(cls) {
            return idx;
        }
        let idx = self.superref_classes.len();
        self.superref_classes.push(cls.to_string());
        self.superref_map.insert(cls.to_string(), idx);
        idx
    }

    fn emit_imm64(&mut self, rd: u32, val: i64) {
        let u = val as u64;
        self.ir
            .push([OP_MOVZ_X, pack_regs(rd, 0, 0, 0), (u & 0xFFFF) as u32, 0]);
        for hw in 1..4u32 {
            let chunk = (u >> (hw * 16)) & 0xFFFF;
            if chunk != 0 {
                self.ir
                    .push([OP_MOVK_X, pack_regs(rd, 0, 0, 0), chunk as u32, hw]);
            }
        }
    }

    fn emit_add_offset_to_reg(&mut self, rd: u32, rn: u32, off: usize) {
        if off == 0 && rd == rn {
            return;
        }
        if off <= 4095 {
            self.ir
                .push([OP_ADD_X_IMM12, pack_regs(rd, rn, 0, 0), off as u32, 0]);
        } else {
            self.emit_imm64(11, off as i64);
            self.ir.push([OP_ADD_X, pack_regs(rd, rn, 11, 0), 0, 0]);
        }
    }

    fn emit_sp_addr(&mut self, rd: u32, sp_off: u32) {
        if sp_off <= 4095 {
            self.ir
                .push([OP_ADD_SP_TO_REG, pack_regs(rd, 0, 0, 0), sp_off, 0]);
        } else {
            self.ir
                .push([OP_ADD_SP_TO_REG, pack_regs(rd, 0, 0, 0), 0, 0]);
            self.emit_imm64(11, sp_off as i64);
            self.ir.push([OP_ADD_X, pack_regs(rd, rd, 11, 0), 0, 0]);
        }
    }

    fn emit_load_cstring_addr(&mut self, rd: u32, cstr_idx: usize) {
        let p_adrp = self.ir.len();
        self.ir.push([OP_ADRP_X, pack_regs(rd, 0, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_adrp,
            is_page21: true,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::CString(cstr_idx),
        });
        let p_add = self.ir.len();
        self.ir
            .push([OP_ADD_PAGEOFF12, pack_regs(rd, rd, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_add,
            is_page21: false,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::CString(cstr_idx),
        });
    }

    fn emit_load_global_addr(&mut self, rd: u32, g_idx: usize) {
        let p_adrp = self.ir.len();
        self.ir.push([OP_ADRP_X, pack_regs(rd, 0, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_adrp,
            is_page21: true,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::GlobalData(g_idx),
        });
        let p_add = self.ir.len();
        self.ir
            .push([OP_ADD_PAGEOFF12, pack_regs(rd, rd, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_add,
            is_page21: false,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::GlobalData(g_idx),
        });
    }

    fn emit_load_selref(&mut self, rd: u32, sel_idx: usize) {
        let p_adrp = self.ir.len();
        self.ir.push([OP_ADRP_X, pack_regs(rd, 0, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_adrp,
            is_page21: true,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::ObjcSelRef(sel_idx),
        });
        let p_ldr = self.ir.len();
        self.ir
            .push([OP_LDR_PAGEOFF12, pack_regs(rd, rd, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_ldr,
            is_page21: false,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::ObjcSelRef(sel_idx),
        });
    }

    fn emit_load_ivar_offset(&mut self, rd: u32, ivar_sym_idx: usize) {
        let p_adrp = self.ir.len();
        self.ir.push([OP_ADRP_X, pack_regs(rd, 0, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_adrp,
            is_page21: true,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::ObjcIvarOffset(ivar_sym_idx),
        });
        let p_ldrsw = self.ir.len();
        self.ir
            .push([OP_LDRSW_PAGEOFF12, pack_regs(rd, rd, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_ldrsw,
            is_page21: false,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::ObjcIvarOffset(ivar_sym_idx),
        });
    }

    fn emit_load_superref_class(&mut self, rd: u32, sref_idx: usize) {
        let p_adrp = self.ir.len();
        self.ir.push([OP_ADRP_X, pack_regs(rd, 0, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_adrp,
            is_page21: true,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::ObjcSuperRef(sref_idx),
        });
        let p_ldr = self.ir.len();
        self.ir
            .push([OP_LDR_PAGEOFF12, pack_regs(rd, rd, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_ldr,
            is_page21: false,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::ObjcSuperRef(sref_idx),
        });
    }

    fn emit_bl(&mut self, macho_sym: &str) {
        let sym_idx = self.intern_call_sym(macho_sym);
        let p_bl = self.ir.len();
        self.ir.push([OP_BL_SYM, 0, 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_bl,
            is_page21: false,
            is_branch26: true,
            is_got_load: false,
            target: RelocTarget::CallSym(sym_idx),
        });
    }

    /// Load address of an external symbol (function or extern global variable) via Darwin `__got`:
    /// `ADRP Xd, _sym@GOTPAGE` (`ARM64_RELOC_GOT_LOAD_PAGE21=5`) + `LDR Xd, [Xd, _sym@GOTPAGEOFF]` (`GOT_LOAD_PAGEOFF12=6`).
    fn emit_load_got_sym(&mut self, rd: u32, macho_sym: &str) {
        let sym_idx = self.intern_call_sym(macho_sym);
        let p_adrp = self.ir.len();
        self.ir.push([OP_ADRP_X, pack_regs(rd, 0, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_adrp,
            is_page21: true,
            is_branch26: false,
            is_got_load: true,
            target: RelocTarget::CallSym(sym_idx),
        });
        let p_ldr = self.ir.len();
        self.ir
            .push([OP_LDR_PAGEOFF12, pack_regs(rd, rd, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_ldr,
            is_page21: false,
            is_branch26: false,
            is_got_load: true,
            target: RelocTarget::CallSym(sym_idx),
        });
    }

    /// Load address of a TU-local defined function via `PAGE21` + `PAGEOFF12` (`ADRP` + `ADD`).
    fn emit_load_tu_func_addr(&mut self, rd: u32, macho_sym: &str) {
        let sym_idx = self.intern_call_sym(macho_sym);
        let p_adrp = self.ir.len();
        self.ir.push([OP_ADRP_X, pack_regs(rd, 0, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_adrp,
            is_page21: true,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::CallSym(sym_idx),
        });
        let p_add = self.ir.len();
        self.ir
            .push([OP_ADD_PAGEOFF12, pack_regs(rd, rd, 0, 0), 0, 0]);
        self.text_relocs.push(PendingTextReloc {
            ir_index: p_add,
            is_page21: false,
            is_branch26: false,
            is_got_load: false,
            target: RelocTarget::CallSym(sym_idx),
        });
    }

    fn emit_adjust_sp(&mut self, is_sub: bool, mut bytes: u32) {
        let op = if is_sub { OP_SUB_SP_IMM } else { OP_ADD_SP_IMM };
        while bytes > 4080 {
            self.ir.push([op, 0, 4080, 0]);
            bytes -= 4080;
        }
        if bytes > 0 {
            self.ir.push([op, 0, bytes, 0]);
        }
    }

    /// Unified Direct (`BL _sym`) & Indirect (`BLR X16` from `indirect_fn_slot`) Apple Darwin `arm64` Call Emitter!
    /// Handles:
    /// - Spill-safe nested indirect calls (`BLR X16`, opcode 51, never touching `X0..X8` or Darwin-reserved `X18`!)
    /// - Mixed GPR (`X0..X7`) & FPR (`D0..D7` / `S0..S7`) arguments
    /// - Overflow stack arguments (`> 8` args) & Apple Darwin `arm64` variadic stack arguments (`[SP, #0], [SP, #8], ...`)
    /// - AAPCS64 by-value struct arguments (`<=8B` 1 GPR, `9..=16B` 2 GPRs, `>16B` hidden copy pointer)
    /// - AAPCS64 by-value struct returns (`<=8B` `X0`, `9..=16B` `(X0, X1)`, `>16B` `X8` `sret` pointer!)
    fn emit_unified_call(
        &mut self,
        direct_macho_sym: Option<&str>,
        indirect_fn_slot: Option<u32>,
        ret_ty: &CType,
        param_tys: &[CType],
        is_variadic: bool,
        arg_ranges: &[(usize, usize)],
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        enum ArgPlan {
            Gpr(u32, u32),          // (reg_idx, temp_slot)
            GprPair(u32, u32, u32), // (reg_idx, slot_lo, slot_hi)
            Fpr64(u32, u32),        // (d_idx, temp_slot)
            Fpr32(u32, u32),        // (s_idx, temp_slot)
            Stack64(u32, u32),      // (out_sp_off, temp_slot)
            Stack128(u32, u32, u32),
        }

        let mut plans: Vec<ArgPlan> = Vec::with_capacity(arg_ranges.len());
        let mut temp_slots_alloced = 0usize;
        let mut gpr_k: u32 = 0;
        let mut fpr_k: u32 = 0;
        let mut stack_byte_off: u32 = 0;

        for (arg_idx, &(as_idx, ae_idx)) in arg_ranges.iter().enumerate() {
            let mut ap = as_idx;
            let mut aty = self.compile_assign(&mut ap, ae_idx, fctx)?;
            let in_variadic_tail = is_variadic && arg_idx >= param_tys.len();

            if let Some(expected_pty) = param_tys.get(arg_idx) {
                if !matches!(expected_pty, CType::Struct(_))
                    && (expected_pty.is_float() != aty.is_float()
                        || (*expected_pty == CType::f32() && aty == CType::f64())
                        || matches!(expected_pty, CType::Scalar { bytes: 4, .. }))
                {
                    self.emit_coerce_reg(0, &aty, expected_pty);
                    aty = expected_pty.clone();
                }
            } else if in_variadic_tail && aty == CType::f32() {
                // C99 default argument promotion: `float` promotes to `double` in `...`!
                aty = CType::f64();
            }

            if let CType::Struct(sname) = &aty {
                let sz = self.tenv.structs.get(sname).map_or(8, |s| s.size);
                if sz <= 8 {
                    let sl = fctx.alloc_temp_slot()?;
                    temp_slots_alloced += 1;
                    self.emit_sp_addr(13, sl);
                    self.emit_zero_mem_at_x13(8);
                    self.emit_sp_addr(9, sl);
                    self.emit_store_to_addr(0, 9, &aty);
                    if !in_variadic_tail && gpr_k < 8 {
                        plans.push(ArgPlan::Gpr(gpr_k, sl));
                        gpr_k += 1;
                    } else {
                        plans.push(ArgPlan::Stack64(stack_byte_off, sl));
                        stack_byte_off += 8;
                    }
                } else if sz <= 16 {
                    let copy_sl = fctx.alloc_bytes(16, 8)?;
                    self.emit_sp_addr(13, copy_sl);
                    self.emit_zero_mem_at_x13(16);
                    self.emit_sp_addr(9, copy_sl);
                    self.emit_store_to_addr(0, 9, &aty);
                    if !in_variadic_tail && gpr_k <= 6 {
                        plans.push(ArgPlan::GprPair(gpr_k, copy_sl, copy_sl + 8));
                        gpr_k += 2;
                    } else {
                        if !in_variadic_tail && gpr_k == 7 {
                            gpr_k = 8; // AAPCS64 never splits <=16B composite across X7 and stack
                        }
                        plans.push(ArgPlan::Stack128(stack_byte_off, copy_sl, copy_sl + 8));
                        stack_byte_off += 16;
                    }
                } else {
                    // > 16B composite passed by pointer to caller-allocated private stack copy!
                    let copy_sl = fctx.alloc_bytes(sz as u32, 8)?;
                    self.emit_sp_addr(9, copy_sl);
                    self.emit_store_to_addr(0, 9, &aty);
                    let ptr_sl = fctx.alloc_temp_slot()?;
                    temp_slots_alloced += 1;
                    self.emit_sp_addr(9, copy_sl);
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), ptr_sl, 0]);
                    if !in_variadic_tail && gpr_k < 8 {
                        plans.push(ArgPlan::Gpr(gpr_k, ptr_sl));
                        gpr_k += 1;
                    } else {
                        plans.push(ArgPlan::Stack64(stack_byte_off, ptr_sl));
                        stack_byte_off += 8;
                    }
                }
            } else {
                let sl = fctx.alloc_temp_slot()?;
                temp_slots_alloced += 1;
                self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), sl, 0]);
                if in_variadic_tail {
                    // Apple Darwin arm64 variadic rule: ALL anonymous `...` args go onto 8-byte stack slots!
                    plans.push(ArgPlan::Stack64(stack_byte_off, sl));
                    stack_byte_off += 8;
                } else if aty == CType::f64() {
                    if fpr_k < 8 {
                        plans.push(ArgPlan::Fpr64(fpr_k, sl));
                        fpr_k += 1;
                    } else {
                        plans.push(ArgPlan::Stack64(stack_byte_off, sl));
                        stack_byte_off += 8;
                    }
                } else if aty == CType::f32() {
                    if fpr_k < 8 {
                        plans.push(ArgPlan::Fpr32(fpr_k, sl));
                        fpr_k += 1;
                    } else {
                        // Narrow f64 bits in slot to f32 bits in low 32 bits before stack store
                        self.ir.push([OP_FMOV_D_X, pack_regs(0, 0, 0, 0), 0, 0]);
                        self.ir.push([OP_FCVT_S_D, pack_regs(0, 0, 0, 0), 0, 0]);
                        self.ir.push([OP_FMOV_W_S, pack_regs(9, 0, 0, 0), 0, 0]);
                        self.ir.push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), sl, 0]);
                        plans.push(ArgPlan::Stack64(stack_byte_off, sl));
                        stack_byte_off += 8;
                    }
                } else if gpr_k < 8 {
                    plans.push(ArgPlan::Gpr(gpr_k, sl));
                    gpr_k += 1;
                } else {
                    plans.push(ArgPlan::Stack64(stack_byte_off, sl));
                    stack_byte_off += 8;
                }
            }
        }

        if stack_byte_off > fctx.outgoing_stack_reserve {
            return Err(format!(
                "Outgoing call stack arguments ({stack_byte_off}B) exceed reserved frame outgoing area ({}B)",
                fctx.outgoing_stack_reserve
            ));
        }

        // Write stack arguments into `[SP, #0 .. stack_byte_off]` first
        for pl in &plans {
            match *pl {
                ArgPlan::Stack64(soff, sl) => {
                    self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), sl, 0]);
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), soff, 0]);
                }
                ArgPlan::Stack128(soff, slo, shi) => {
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), slo, 0]);
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), soff, 0]);
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), shi, 0]);
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), soff + 8, 0]);
                }
                _ => {}
            }
        }

        // Allocate caller return buffer if returning `Struct` by value (and set `X8` if `sz > 16`!)
        let mut sret_caller_buf: Option<(u32, usize)> = None;
        if let CType::Struct(sname) = ret_ty {
            let sz = self.tenv.structs.get(sname).map_or(8, |s| s.size);
            let rbuf = fctx.alloc_bytes(sz.max(16) as u32, 8)?;
            sret_caller_buf = Some((rbuf, sz));
            if sz > 16 {
                self.emit_sp_addr(8, rbuf); // X8 = sret indirect return buffer
            }
        }

        // Load register arguments (`X0..X7`, `D0..D7` / `S0..S7`)
        for pl in &plans {
            match *pl {
                ArgPlan::Gpr(r, sl) => {
                    self.ir.push([OP_LDR_SP_UOFF, pack_regs(r, 0, 0, 0), sl, 0]);
                }
                ArgPlan::GprPair(r, slo, shi) => {
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(r, 0, 0, 0), slo, 0]);
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(r + 1, 0, 0, 0), shi, 0]);
                }
                ArgPlan::Fpr64(fr, sl) => {
                    self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), sl, 0]);
                    self.ir.push([OP_FMOV_D_X, pack_regs(fr, 9, 0, 0), 0, 0]);
                }
                ArgPlan::Fpr32(fr, sl) => {
                    self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), sl, 0]);
                    self.ir.push([OP_FMOV_D_X, pack_regs(fr, 9, 0, 0), 0, 0]);
                    self.ir.push([OP_FCVT_S_D, pack_regs(fr, fr, 0, 0), 0, 0]);
                }
                _ => {}
            }
        }

        // Issue direct `BL` OR reload target function pointer into Darwin IP0 `X16` and emit `BLR X16`!
        if let Some(fp_slot) = indirect_fn_slot {
            self.ir
                .push([OP_LDR_SP_UOFF, pack_regs(16, 0, 0, 0), fp_slot, 0]);
            self.ir.push([OP_BLR_REG, pack_regs(0, 16, 0, 0), 0, 0]);
        } else if let Some(sym) = direct_macho_sym {
            self.emit_bl(sym);
        }

        if sret_caller_buf.is_none() {
            for _ in 0..temp_slots_alloced {
                fctx.free_temp_slot();
            }
        }

        // Marshal return value back into canonical `x0`
        if let Some((rbuf, sz)) = sret_caller_buf {
            if sz <= 16 {
                self.ir
                    .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), rbuf, 0]);
                if sz > 8 {
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(1, 0, 0, 0), rbuf + 8, 0]);
                }
            }
            self.emit_sp_addr(0, rbuf);
            return Ok(ret_ty.clone());
        }
        if *ret_ty == CType::f64() {
            self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
        } else if *ret_ty == CType::f32() {
            self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
            self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
        }
        Ok(ret_ty.clone())
    }

    /// Given an address in `rn`, load value of `ty` into `rd` (arrays decay to pointer `rn`).
    fn emit_load_from_addr(&mut self, rd: u32, rn: u32, ty: &CType) -> CType {
        match ty {
            CType::Array(elem, _) => {
                if rd != rn {
                    self.ir.push([OP_ORR_X, pack_regs(rd, 31, rn, 0), 0, 0]);
                }
                CType::Ptr(elem.clone())
            }
            CType::Struct(_) => {
                if rd != rn {
                    self.ir.push([OP_ORR_X, pack_regs(rd, 31, rn, 0), 0, 0]);
                }
                ty.clone()
            }
            CType::Scalar { bytes: 1, signed: true } => {
                self.ir.push([OP_LDRSB_X_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                CType::i32()
            }
            CType::Scalar { bytes: 1, signed: false } => {
                self.ir.push([OP_LDRB_U_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                CType::u32()
            }
            CType::Scalar { bytes: 2, signed: true } => {
                self.ir.push([OP_LDRSH_X_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                CType::i32()
            }
            CType::Scalar { bytes: 2, signed: false } => {
                self.ir.push([OP_LDRH_U_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                CType::u32()
            }
            CType::Scalar { bytes: 4, signed: true } => {
                self.ir.push([OP_LDRSW_X_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                CType::i32()
            }
            CType::Scalar { bytes: 4, signed: false } => {
                self.ir.push([OP_LDRW_U_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                CType::u32()
            }
            CType::Float { bytes: 4 } => {
                // Load 32-bit IEEE-754 float from `[rn]` and widen to canonical `f64` bits in `x_rd`
                self.ir.push([OP_LDRW_U_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                self.ir.push([OP_FMOV_S_W, pack_regs(0, rd, 0, 0), 0, 0]);
                self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
                self.ir.push([OP_FMOV_X_D, pack_regs(rd, 0, 0, 0), 0, 0]);
                CType::f32()
            }
            _ => {
                self.ir.push([OP_LDR_X_MEM, pack_regs(rd, rn, 0, 0), 0, 0]);
                ty.clone()
            }
        }
    }

    /// Coerce value in `reg` from `src_ty` to `dst_ty` (handles int <-> float/double & 32-bit int sign/zero extension).
    fn emit_coerce_reg(&mut self, reg: u32, src_ty: &CType, dst_ty: &CType) {
        if src_ty.is_float() && !dst_ty.is_float() {
            // float/double (`f64` bits in `reg`) -> integer (`fcvtzs`)
            self.ir.push([OP_FMOV_D_X, pack_regs(0, reg, 0, 0), 0, 0]);
            self.ir.push([OP_FCVTZS_X_D, pack_regs(reg, 0, 0, 0), 0, 0]);
        } else if !src_ty.is_float() && dst_ty.is_float() {
            // integer -> float/double (`scvtf` / `ucvtf`)
            let cvt = if src_ty.is_unsigned() {
                OP_UCVTF_D_X
            } else {
                OP_SCVTF_D_X
            };
            self.ir.push([cvt, pack_regs(0, reg, 0, 0), 0, 0]);
            if *dst_ty == CType::f32() {
                self.ir.push([OP_FCVT_S_D, pack_regs(0, 0, 0, 0), 0, 0]);
                self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
            }
            self.ir.push([OP_FMOV_X_D, pack_regs(reg, 0, 0, 0), 0, 0]);
        } else if *src_ty == CType::f64() && *dst_ty == CType::f32() {
            self.ir.push([OP_FMOV_D_X, pack_regs(0, reg, 0, 0), 0, 0]);
            self.ir.push([OP_FCVT_S_D, pack_regs(0, 0, 0, 0), 0, 0]);
            self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
            self.ir.push([OP_FMOV_X_D, pack_regs(reg, 0, 0, 0), 0, 0]);
        }
        match dst_ty {
            CType::Scalar { bytes: 4, signed: true } => {
                self.ir.push([OP_SXTW_X, pack_regs(reg, reg, 0, 0), 0, 0]);
            }
            CType::Scalar { bytes: 4, signed: false } => {
                self.ir.push([OP_UXTW_X, pack_regs(reg, reg, 0, 0), 0, 0]);
            }
            _ => {}
        }
    }

    /// Store value in `val_reg` (or struct address in `val_reg` if `ty` is `Struct`) into `[addr_reg]`.
    fn emit_store_to_addr(&mut self, val_reg: u32, addr_reg: u32, ty: &CType) {
        match ty {
            CType::Scalar { bytes: 1, .. } => {
                self.ir
                    .push([OP_STRB_W_MEM, pack_regs(val_reg, addr_reg, 0, 0), 0, 0]);
            }
            CType::Scalar { bytes: 2, .. } => {
                self.ir
                    .push([OP_STRH_W_MEM, pack_regs(val_reg, addr_reg, 0, 0), 0, 0]);
            }
            CType::Scalar { bytes: 4, .. } => {
                self.ir
                    .push([OP_STRW_MEM, pack_regs(val_reg, addr_reg, 0, 0), 0, 0]);
            }
            CType::Float { bytes: 4 } => {
                // Narrow canonical `f64` bits in `val_reg` to 32-bit `float` and store `[addr_reg]`
                self.ir.push([OP_FMOV_D_X, pack_regs(0, val_reg, 0, 0), 0, 0]);
                self.ir.push([OP_FCVT_S_D, pack_regs(0, 0, 0, 0), 0, 0]);
                self.ir.push([OP_FMOV_W_S, pack_regs(14, 0, 0, 0), 0, 0]);
                self.ir.push([OP_STRW_MEM, pack_regs(14, addr_reg, 0, 0), 0, 0]);
            }
            CType::Struct(sname) => {
                let sz = self.tenv.structs.get(sname).map_or(8, |s| s.size);
                // Copy byte-by-byte / 8-byte chunks from `[val_reg]` to `[addr_reg]` using `x12, x13, x14`
                let mut copied = 0usize;
                while copied + 8 <= sz {
                    self.emit_add_offset_to_reg(12, val_reg, copied);
                    self.emit_add_offset_to_reg(13, addr_reg, copied);
                    self.ir.push([OP_LDR_X_MEM, pack_regs(14, 12, 0, 0), 0, 0]);
                    self.ir.push([OP_STR_X_MEM, pack_regs(14, 13, 0, 0), 0, 0]);
                    copied += 8;
                }
                while copied < sz {
                    self.emit_add_offset_to_reg(12, val_reg, copied);
                    self.emit_add_offset_to_reg(13, addr_reg, copied);
                    self.ir.push([OP_LDRB_U_MEM, pack_regs(14, 12, 0, 0), 0, 0]);
                    self.ir.push([OP_STRB_W_MEM, pack_regs(14, 13, 0, 0), 0, 0]);
                    copied += 1;
                }
            }
            _ => {
                self.ir
                    .push([OP_STR_X_MEM, pack_regs(val_reg, addr_reg, 0, 0), 0, 0]);
            }
        }
    }

    fn estimate_frame_bytes(&self, f: &ParsedFuncDecl) -> u32 {
        match &f.body {
            FuncBodySource::SynthesizedGetter { .. } | FuncBodySource::SynthesizedSetter { .. } => {
                64
            }
            FuncBodySource::Tokens { start, end } => {
                let mut bytes: usize = f.params.len() * 8 + 256;
                let mut k = *start;
                while k < *end {
                    if let Tok::LBracket = self.toks[k] {
                        let rb = self.pair_match[k];
                        if k + 1 < rb {
                            if let Tok::Int { val, .. } = self.toks[k + 1] {
                                if val > 0 && val <= 2048 {
                                    bytes += (val as usize) * 8 + 16;
                                }
                            }
                        }
                    } else if let Tok::Ident(id) = &self.toks[k] {
                        if let Some(sd) = self.tenv.structs.get(id) {
                            bytes += sd.size + 16;
                        } else if let Some(CType::Struct(sn)) = self.tenv.typedefs.get(id) {
                            if let Some(sd) = self.tenv.structs.get(sn) {
                                bytes += sd.size + 16;
                            }
                        }
                    } else if matches!(
                        self.toks[k],
                        Tok::LParen
                            | Tok::Plus
                            | Tok::Minus
                            | Tok::Star
                            | Tok::Slash
                            | Tok::Assign
                            | Tok::Comma
                    ) {
                        bytes += 8;
                    }
                    k += 1;
                }
                // Reserve 128B outgoing call stack area at `[SP, #0..128]` for variadic / >8-arg calls!
                bytes += 256;
                let aligned = bytes.div_ceil(16) * 16;
                aligned.clamp(192, 32_752) as u32
            }
        }
    }

    fn compile_function(&mut self, f: &ParsedFuncDecl) -> Result<(), String> {
        let text_byte_off = self.ir.len() * 4;
        self.func_offsets
            .push((f.macho_sym.clone(), !f.is_static, text_byte_off));

        let frame_bytes = self.estimate_frame_bytes(f);
        let outgoing_reserve = if matches!(f.body, FuncBodySource::Tokens { .. }) {
            128u32
        } else {
            0u32
        };

        self.ir.push([OP_STP_FP_LR_PRE, 0, 16, 0]);
        self.ir.push([OP_MOV_FP_SP, 0, 0, 0]);
        self.emit_adjust_sp(true, frame_bytes);

        let mut fctx = FuncCompileCtx {
            fn_c_name: f.c_name.clone(),
            ret_ty: f.ret_ty.clone(),
            sret_ptr_slot: None,
            fixed_incoming_stack_bytes: 0,
            outgoing_stack_reserve: outgoing_reserve,
            objc_class_ctx: f.objc_class_ctx.clone(),
            next_sp_off: outgoing_reserve,
            max_sp_off: frame_bytes,
            scopes: vec![HashMap::new()],
            local_static_scopes: vec![HashMap::new()],
            cf_stack: Vec::new(),
            epilogue_jumps: Vec::new(),
            labels: HashMap::new(),
            pending_gotos: Vec::new(),
        };

        // Save incoming `X8` indirect return buffer pointer if returning a `> 16B` struct!
        if let CType::Struct(sname) = &f.ret_ty {
            let sz = self.tenv.structs.get(sname).map_or(8, |s| s.size);
            if sz > 16 {
                let sret_sl = fctx.alloc_bytes(8, 8)?;
                self.ir
                    .push([OP_STR_SP_UOFF, pack_regs(8, 0, 0, 0), sret_sl, 0]);
                fctx.sret_ptr_slot = Some(sret_sl);
            }
        }

        let mut gpr_idx: u32 = 0;
        let mut fpr_idx: u32 = 0;
        let mut in_stack_off: u32 = 0; // relative to `[x29, #16]`
        for p in &f.params {
            if let CType::Struct(sname) = &p.ty {
                let sz = self.tenv.structs.get(sname).map_or(8, |s| s.size);
                let off = fctx.alloc_bytes(sz.max(16) as u32, 8)?;
                if sz <= 8 {
                    if gpr_idx < 8 {
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(gpr_idx, 0, 0, 0), off, 0]);
                        gpr_idx += 1;
                    } else {
                        self.ir.push([
                            OP_ADD_X_IMM12,
                            pack_regs(9, 29, 0, 0),
                            16 + in_stack_off,
                            0,
                        ]);
                        self.ir.push([OP_LDR_X_MEM, pack_regs(9, 9, 0, 0), 0, 0]);
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), off, 0]);
                        in_stack_off += 8;
                    }
                } else if sz <= 16 {
                    if gpr_idx <= 6 {
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(gpr_idx, 0, 0, 0), off, 0]);
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(gpr_idx + 1, 0, 0, 0), off + 8, 0]);
                        gpr_idx += 2;
                    } else {
                        if gpr_idx == 7 {
                            gpr_idx = 8;
                        }
                        self.ir.push([
                            OP_ADD_X_IMM12,
                            pack_regs(9, 29, 0, 0),
                            16 + in_stack_off,
                            0,
                        ]);
                        self.ir.push([OP_LDR_X_MEM, pack_regs(10, 9, 0, 0), 0, 0]);
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(10, 0, 0, 0), off, 0]);
                        self.emit_add_offset_to_reg(9, 9, 8);
                        self.ir.push([OP_LDR_X_MEM, pack_regs(10, 9, 0, 0), 0, 0]);
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(10, 0, 0, 0), off + 8, 0]);
                        in_stack_off += 16;
                    }
                } else {
                    // > 16B composite passed via pointer in GPR or stack!
                    if gpr_idx < 8 {
                        self.ir
                            .push([OP_ORR_X, pack_regs(10, 31, gpr_idx, 0), 0, 0]);
                        gpr_idx += 1;
                    } else {
                        self.ir.push([
                            OP_ADD_X_IMM12,
                            pack_regs(9, 29, 0, 0),
                            16 + in_stack_off,
                            0,
                        ]);
                        self.ir.push([OP_LDR_X_MEM, pack_regs(10, 9, 0, 0), 0, 0]);
                        in_stack_off += 8;
                    }
                    self.emit_sp_addr(9, off);
                    self.emit_store_to_addr(10, 9, &p.ty);
                }
                fctx.scopes[0].insert(
                    p.name.clone(),
                    LocalVar {
                        sp_offset: off,
                        ty: p.ty.clone(),
                    },
                );
                continue;
            }

            let off = fctx.alloc_bytes(8, 8)?;
            if p.ty.is_float() {
                if fpr_idx < 8 {
                    if p.ty == CType::f32() {
                        self.ir.push([OP_FCVT_D_S, pack_regs(15, fpr_idx, 0, 0), 0, 0]);
                        self.ir.push([OP_FMOV_X_D, pack_regs(9, 15, 0, 0), 0, 0]);
                    } else {
                        self.ir.push([OP_FMOV_X_D, pack_regs(9, fpr_idx, 0, 0), 0, 0]);
                    }
                    self.ir.push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), off, 0]);
                    fpr_idx += 1;
                } else {
                    self.ir.push([
                        OP_ADD_X_IMM12,
                        pack_regs(9, 29, 0, 0),
                        16 + in_stack_off,
                        0,
                    ]);
                    if p.ty == CType::f32() {
                        self.ir.push([OP_LDRW_U_MEM, pack_regs(9, 9, 0, 0), 0, 0]);
                        self.ir.push([OP_FMOV_S_W, pack_regs(0, 9, 0, 0), 0, 0]);
                        self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
                        self.ir.push([OP_FMOV_X_D, pack_regs(9, 0, 0, 0), 0, 0]);
                    } else {
                        self.ir.push([OP_LDR_X_MEM, pack_regs(9, 9, 0, 0), 0, 0]);
                    }
                    self.ir.push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), off, 0]);
                    in_stack_off += 8;
                }
            } else if gpr_idx < 8 {
                self.ir
                    .push([OP_STR_SP_UOFF, pack_regs(gpr_idx, 0, 0, 0), off, 0]);
                gpr_idx += 1;
            } else {
                self.ir.push([
                    OP_ADD_X_IMM12,
                    pack_regs(9, 29, 0, 0),
                    16 + in_stack_off,
                    0,
                ]);
                self.ir.push([OP_LDR_X_MEM, pack_regs(9, 9, 0, 0), 0, 0]);
                self.ir.push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), off, 0]);
                in_stack_off += 8;
            }
            fctx.scopes[0].insert(
                p.name.clone(),
                LocalVar {
                    sp_offset: off,
                    ty: p.ty.clone(),
                },
            );
        }
        fctx.fixed_incoming_stack_bytes = in_stack_off;

        match &f.body {
            FuncBodySource::SynthesizedGetter { ivar_name } => {
                let cls = f.objc_class_ctx.as_deref().unwrap_or("NSObject");
                let iv_ty = self.emit_ivar_addr_into_x0(cls, ivar_name, &fctx)?;
                let _ = self.emit_load_from_addr(0, 0, &iv_ty);
                let jmp = self.ir.len();
                self.ir.push([OP_B_IMM26, 0, 0, 0]);
                fctx.epilogue_jumps.push(jmp);
            }
            FuncBodySource::SynthesizedSetter { ivar_name } => {
                let cls = f.objc_class_ctx.as_deref().unwrap_or("NSObject");
                let iv_ty = self.emit_ivar_addr_into_x0(cls, ivar_name, &fctx)?;
                self.ir.push([OP_ORR_X, pack_regs(9, 31, 0, 0), 0, 0]);
                let val_var = fctx.lookup_local("__val").unwrap();
                self.ir
                    .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), val_var.sp_offset, 0]);
                self.emit_store_to_addr(0, 9, &iv_ty);
                let jmp = self.ir.len();
                self.ir.push([OP_B_IMM26, 0, 0, 0]);
                fctx.epilogue_jumps.push(jmp);
            }
            FuncBodySource::Tokens { start, end } => {
                let mut pos = *start;
                while pos < *end {
                    self.compile_stmt(&mut pos, *end, &mut fctx)?;
                }
            }
        }

        if f.c_name == "main" {
            self.emit_imm64(0, 0);
        }
        for (goto_ir, lbl_name) in &fctx.pending_gotos {
            let Some(&target_pc) = fctx.labels.get(lbl_name) else {
                return Err(format!(
                    "Undefined goto label `{lbl_name}` in `{}`",
                    f.c_name
                ));
            };
            let rel = (target_pc as i32) - (*goto_ir as i32);
            self.ir[*goto_ir][2] = (rel as u32) & 0x03FF_FFFF;
        }
        let epilogue_pc = self.ir.len();
        for jmp_idx in &fctx.epilogue_jumps {
            let rel = (epilogue_pc as i32) - (*jmp_idx as i32);
            self.ir[*jmp_idx][2] = (rel as u32) & 0x03FF_FFFF;
        }
        match f.ret_ty {
            CType::Scalar { bytes: 4, signed: true } => {
                self.ir.push([OP_SXTW_X, pack_regs(0, 0, 0, 0), 0, 0]);
            }
            CType::Scalar { bytes: 4, signed: false } => {
                self.ir.push([OP_UXTW_X, pack_regs(0, 0, 0, 0), 0, 0]);
            }
            CType::Float { bytes: 8 } => {
                self.ir.push([OP_FMOV_D_X, pack_regs(0, 0, 0, 0), 0, 0]);
            }
            CType::Float { bytes: 4 } => {
                self.ir.push([OP_FMOV_D_X, pack_regs(0, 0, 0, 0), 0, 0]);
                self.ir.push([OP_FCVT_S_D, pack_regs(0, 0, 0, 0), 0, 0]);
            }
            _ => {}
        }
        self.emit_adjust_sp(false, frame_bytes);
        self.ir.push([OP_LDP_FP_LR_POST, 0, 16, 0]);
        self.ir.push([OP_RET, 0, 0, 0]);
        Ok(())
    }

    fn emit_ivar_addr_into_x0(
        &mut self,
        cls_name: &str,
        ivar_name: &str,
        fctx: &FuncCompileCtx,
    ) -> Result<CType, String> {
        let Some(cspec) = self.tenv.objc_classes.get(cls_name) else {
            return Err(format!("Unknown ObjC class `{cls_name}`"));
        };
        let Some(iv) = cspec.ivars.iter().find(|v| v.name == ivar_name) else {
            return Err(format!("Unknown ivar `{ivar_name}` on `{cls_name}`"));
        };
        let iv_ty = iv.ty.clone();
        let self_var = fctx
            .lookup_local("self")
            .ok_or_else(|| "Instance variable accessed outside instance method".to_string())?;
        self.ir
            .push([OP_LDR_SP_UOFF, pack_regs(10, 0, 0, 0), self_var.sp_offset, 0]);
        let iv_sym_idx = self.intern_ivar_sym(cls_name, ivar_name);
        self.emit_load_ivar_offset(9, iv_sym_idx);
        self.ir.push([OP_ADD_X, pack_regs(0, 10, 9, 0), 0, 0]);
        Ok(iv_ty)
    }

    fn compile_stmt(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<(), String> {
        if *pos >= limit {
            return Ok(());
        }
        match &self.toks[*pos] {
            Tok::Semi => {
                *pos += 1;
                Ok(())
            }
            Tok::LBrace => {
                let cb = self.pair_match[*pos];
                fctx.scopes.push(HashMap::new());
                fctx.local_static_scopes.push(HashMap::new());
                let saved_sp = fctx.next_sp_off;
                let mut inner = *pos + 1;
                while inner < cb {
                    self.compile_stmt(&mut inner, cb, fctx)?;
                }
                fctx.next_sp_off = saved_sp;
                let _ = fctx.local_static_scopes.pop();
                let _ = fctx.scopes.pop();
                *pos = cb + 1;
                Ok(())
            }
            Tok::Ident(kw)
                if (kw == "_Static_assert" || kw == "static_assert")
                    && self.toks.get(*pos + 1) == Some(&Tok::LParen) =>
            {
                *pos = self.pair_match[*pos + 1] + 1;
                if self.toks.get(*pos) == Some(&Tok::Semi) {
                    *pos += 1;
                }
                Ok(())
            }
            Tok::Ident(kw) if kw == "goto" => {
                *pos += 1;
                let Some(Tok::Ident(lbl)) = self.toks.get(*pos).cloned() else {
                    return Err("Expected label identifier after `goto`".to_string());
                };
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::Semi) {
                    return Err("Expected ';' after `goto <label>`".to_string());
                }
                *pos += 1;
                let jmp_ir = self.ir.len();
                self.ir.push([OP_B_IMM26, 0, 0, 0]);
                fctx.pending_gotos.push((jmp_ir, lbl));
                Ok(())
            }
            Tok::Ident(lbl)
                if self.toks.get(*pos + 1) == Some(&Tok::Colon)
                    && lbl != "default"
                    && lbl != "case" =>
            {
                let label_name = lbl.clone();
                *pos += 2;
                fctx.labels.insert(label_name, self.ir.len());
                if *pos < limit && self.toks[*pos] != Tok::RBrace {
                    self.compile_stmt(pos, limit, fctx)?;
                }
                Ok(())
            }
            Tok::Ident(kw) if kw == "return" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::Semi) {
                    let semi = self.find_stmt_semi(*pos, limit)?;
                    let expr_ty = self.compile_expr(pos, semi, fctx)?;
                    if let CType::Struct(sname) = &fctx.ret_ty {
                        let sz = self.tenv.structs.get(sname).map_or(8, |s| s.size);
                        if let Some(sret_sl) = fctx.sret_ptr_slot {
                            self.ir
                                .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), sret_sl, 0]);
                            self.emit_store_to_addr(0, 9, &fctx.ret_ty);
                        } else {
                            let scratch = fctx.alloc_bytes(16, 8)?;
                            self.emit_sp_addr(13, scratch);
                            self.emit_zero_mem_at_x13(16);
                            self.emit_sp_addr(9, scratch);
                            self.emit_store_to_addr(0, 9, &fctx.ret_ty);
                            self.ir
                                .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), scratch, 0]);
                            if sz > 8 {
                                self.ir
                                    .push([OP_LDR_SP_UOFF, pack_regs(1, 0, 0, 0), scratch + 8, 0]);
                            }
                        }
                    } else {
                        self.emit_coerce_reg(0, &expr_ty, &fctx.ret_ty);
                    }
                } else if fctx.ret_ty != CType::Void {
                    self.emit_imm64(0, 0);
                }
                if self.toks.get(*pos) != Some(&Tok::Semi) {
                    return Err("Expected ';' after return".to_string());
                }
                *pos += 1;
                let jmp = self.ir.len();
                self.ir.push([OP_B_IMM26, 0, 0, 0]);
                fctx.epilogue_jumps.push(jmp);
                Ok(())
            }
            Tok::Ident(kw) if kw == "if" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::LParen) {
                    return Err("Expected '(' after `if`".to_string());
                }
                let rp = self.pair_match[*pos];
                let mut cpos = *pos + 1;
                let _ = self.compile_expr(&mut cpos, rp, fctx)?;
                *pos = rp + 1;

                let cbz_idx = self.ir.len();
                self.ir.push([OP_CBZ_X, pack_regs(0, 0, 0, 0), 0, 0]);
                self.compile_stmt(pos, limit, fctx)?;

                if matches!(self.toks.get(*pos), Some(Tok::Ident(s)) if s == "else") {
                    *pos += 1;
                    let b_end = self.ir.len();
                    self.ir.push([OP_B_IMM26, 0, 0, 0]);
                    let else_pc = self.ir.len();
                    self.ir[cbz_idx][2] = ((else_pc as i32 - cbz_idx as i32) as u32) & 0x7FFFF;
                    self.compile_stmt(pos, limit, fctx)?;
                    let end_pc = self.ir.len();
                    self.ir[b_end][2] = ((end_pc as i32 - b_end as i32) as u32) & 0x03FF_FFFF;
                } else {
                    let end_pc = self.ir.len();
                    self.ir[cbz_idx][2] = ((end_pc as i32 - cbz_idx as i32) as u32) & 0x7FFFF;
                }
                Ok(())
            }
            Tok::Ident(kw) if kw == "while" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::LParen) {
                    return Err("Expected '(' after `while`".to_string());
                }
                let rp = self.pair_match[*pos];
                let head_pc = self.ir.len();
                let mut cpos = *pos + 1;
                let _ = self.compile_expr(&mut cpos, rp, fctx)?;
                let cbz_exit = self.ir.len();
                self.ir.push([OP_CBZ_X, pack_regs(0, 0, 0, 0), 0, 0]);
                *pos = rp + 1;

                fctx.cf_stack.push(BreakContinueCtx {
                    is_loop: true,
                    continue_ops: Vec::new(),
                    break_ops: Vec::new(),
                    continue_pc: Some(head_pc),
                });
                self.compile_stmt(pos, limit, fctx)?;
                let lctx = fctx.cf_stack.pop().unwrap();

                let back = self.ir.len();
                self.ir.push([
                    OP_B_IMM26,
                    0,
                    ((head_pc as i32 - back as i32) as u32) & 0x03FF_FFFF,
                    0,
                ]);
                let exit_pc = self.ir.len();
                self.ir[cbz_exit][2] = ((exit_pc as i32 - cbz_exit as i32) as u32) & 0x7FFFF;
                for op_i in lctx.continue_ops {
                    self.ir[op_i][2] = ((head_pc as i32 - op_i as i32) as u32) & 0x03FF_FFFF;
                }
                for op_i in lctx.break_ops {
                    self.ir[op_i][2] = ((exit_pc as i32 - op_i as i32) as u32) & 0x03FF_FFFF;
                }
                Ok(())
            }
            Tok::Ident(kw) if kw == "do" => {
                *pos += 1;
                let body_pc = self.ir.len();
                fctx.cf_stack.push(BreakContinueCtx {
                    is_loop: true,
                    continue_ops: Vec::new(),
                    break_ops: Vec::new(),
                    continue_pc: None,
                });
                self.compile_stmt(pos, limit, fctx)?;
                let lctx = fctx.cf_stack.pop().unwrap();

                if !matches!(self.toks.get(*pos), Some(Tok::Ident(w)) if w == "while") {
                    return Err("Expected `while` after `do` body".to_string());
                }
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::LParen) {
                    return Err("Expected '(' after `do ... while`".to_string());
                }
                let rp = self.pair_match[*pos];
                let cond_pc = self.ir.len();
                let mut cpos = *pos + 1;
                let _ = self.compile_expr(&mut cpos, rp, fctx)?;
                let cbnz_back = self.ir.len();
                self.ir.push([
                    OP_CBNZ_X,
                    pack_regs(0, 0, 0, 0),
                    ((body_pc as i32 - cbnz_back as i32) as u32) & 0x7FFFF,
                    0,
                ]);
                *pos = rp + 1;
                if self.toks.get(*pos) != Some(&Tok::Semi) {
                    return Err("Expected ';' after `do ... while(...)`".to_string());
                }
                *pos += 1;
                let exit_pc = self.ir.len();
                for op_i in lctx.continue_ops {
                    self.ir[op_i][2] = ((cond_pc as i32 - op_i as i32) as u32) & 0x03FF_FFFF;
                }
                for op_i in lctx.break_ops {
                    self.ir[op_i][2] = ((exit_pc as i32 - op_i as i32) as u32) & 0x03FF_FFFF;
                }
                Ok(())
            }
            Tok::Ident(kw) if kw == "for" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::LParen) {
                    return Err("Expected '(' after `for`".to_string());
                }
                let rp = self.pair_match[*pos];
                fctx.scopes.push(HashMap::new());
                fctx.local_static_scopes.push(HashMap::new());
                let saved_sp = fctx.next_sp_off;

                let mut semis = Vec::new();
                let mut scan = *pos + 1;
                while scan < rp {
                    match &self.toks[scan] {
                        Tok::LParen | Tok::LBracket | Tok::LBrace => {
                            scan = self.pair_match[scan] + 1;
                        }
                        Tok::Semi => {
                            semis.push(scan);
                            scan += 1;
                        }
                        _ => scan += 1,
                    }
                }
                if semis.len() != 2 {
                    return Err("Malformed `for (init; cond; step)`".to_string());
                }
                let (s1, s2) = (semis[0], semis[1]);
                let mut ipos = *pos + 1;
                if ipos < s1 {
                    self.compile_stmt(&mut ipos, s1 + 1, fctx)?;
                }

                let head_pc = self.ir.len();
                let mut cbz_exit = None;
                if s1 + 1 < s2 {
                    let mut cpos = s1 + 1;
                    let _ = self.compile_expr(&mut cpos, s2, fctx)?;
                    let c_idx = self.ir.len();
                    self.ir.push([OP_CBZ_X, pack_regs(0, 0, 0, 0), 0, 0]);
                    cbz_exit = Some(c_idx);
                }

                *pos = rp + 1;
                fctx.cf_stack.push(BreakContinueCtx {
                    is_loop: true,
                    continue_ops: Vec::new(),
                    break_ops: Vec::new(),
                    continue_pc: None,
                });
                self.compile_stmt(pos, limit, fctx)?;
                let lctx = fctx.cf_stack.pop().unwrap();

                let step_pc = self.ir.len();
                if s2 + 1 < rp {
                    let mut spos = s2 + 1;
                    let _ = self.compile_expr(&mut spos, rp, fctx)?;
                }
                let back = self.ir.len();
                self.ir.push([
                    OP_B_IMM26,
                    0,
                    ((head_pc as i32 - back as i32) as u32) & 0x03FF_FFFF,
                    0,
                ]);
                let exit_pc = self.ir.len();
                if let Some(c_idx) = cbz_exit {
                    self.ir[c_idx][2] = ((exit_pc as i32 - c_idx as i32) as u32) & 0x7FFFF;
                }
                for op_i in lctx.continue_ops {
                    self.ir[op_i][2] = ((step_pc as i32 - op_i as i32) as u32) & 0x03FF_FFFF;
                }
                for op_i in lctx.break_ops {
                    self.ir[op_i][2] = ((exit_pc as i32 - op_i as i32) as u32) & 0x03FF_FFFF;
                }
                fctx.next_sp_off = saved_sp;
                let _ = fctx.local_static_scopes.pop();
                let _ = fctx.scopes.pop();
                Ok(())
            }
            Tok::Ident(kw) if kw == "switch" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::LParen) {
                    return Err("Expected '(' after `switch`".to_string());
                }
                let rp = self.pair_match[*pos];
                let mut epos = *pos + 1;
                let _ = self.compile_expr(&mut epos, rp, fctx)?;
                let sw_slot = fctx.alloc_bytes(8, 8)?;
                self.ir
                    .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), sw_slot, 0]);
                *pos = rp + 1;
                if self.toks.get(*pos) != Some(&Tok::LBrace) {
                    return Err("Expected '{' after `switch(...)`".to_string());
                }
                let cb = self.pair_match[*pos];

                // Jump over body first to a dispatch chain at bottom, OR emit dispatch chain right here!
                // Emitting a jump `b dispatch_pc` -> body with case labels recorded -> `dispatch_pc` at end of switch
                // handles arbitrary nested `if { case ... }` or top-level cases cleanly in 1 single pass!
                let b_to_dispatch = self.ir.len();
                self.ir.push([OP_B_IMM26, 0, 0, 0]);

                fctx.cf_stack.push(BreakContinueCtx {
                    is_loop: false,
                    continue_ops: Vec::new(),
                    break_ops: Vec::new(),
                    continue_pc: None,
                });
                fctx.scopes.push(HashMap::new());
                fctx.local_static_scopes.push(HashMap::new());
                let saved_sp = fctx.next_sp_off;

                let mut cases: Vec<(i64, usize)> = Vec::new();
                let mut default_pc: Option<usize> = None;
                let mut bpos = *pos + 1;
                while bpos < cb {
                    if let Tok::Ident(ckw) = &self.toks[bpos] {
                        if ckw == "case" {
                            bpos += 1;
                            let mut c_end = bpos;
                            while c_end < cb && self.toks[c_end] != Tok::Colon {
                                c_end += 1;
                            }
                            let cval =
                                eval_const_expr(self.toks, self.pair_match, &mut bpos, c_end, &self.tenv)?;
                            if self.toks.get(bpos) != Some(&Tok::Colon) {
                                return Err("Expected ':' after `case <const>`".to_string());
                            }
                            bpos += 1;
                            cases.push((cval, self.ir.len()));
                            continue;
                        }
                        if ckw == "default" && self.toks.get(bpos + 1) == Some(&Tok::Colon) {
                            bpos += 2;
                            default_pc = Some(self.ir.len());
                            continue;
                        }
                    }
                    self.compile_stmt(&mut bpos, cb, fctx)?;
                }
                // Fallthrough out of the end of switch body jumps to `exit_pc`!
                let b_body_fallout = self.ir.len();
                self.ir.push([OP_B_IMM26, 0, 0, 0]);

                // Emit switch dispatch comparisons
                let dispatch_pc = self.ir.len();
                self.ir[b_to_dispatch][2] =
                    ((dispatch_pc as i32 - b_to_dispatch as i32) as u32) & 0x03FF_FFFF;
                self.ir
                    .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), sw_slot, 0]);
                for (cval, target_pc) in cases {
                    self.emit_imm64(10, cval);
                    self.ir.push([OP_CMP_X, pack_regs(0, 9, 10, 0), 0, 0]);
                    self.ir
                        .push([OP_CSET_X, pack_regs(0, 0, 0, COND_EQ), 0, 0]);
                    let cbnz_case = self.ir.len();
                    let rel = (target_pc as i32) - (cbnz_case as i32);
                    self.ir
                        .push([OP_CBNZ_X, pack_regs(0, 0, 0, 0), (rel as u32) & 0x7FFFF, 0]);
                }
                if let Some(dpc) = default_pc {
                    let b_def = self.ir.len();
                    let rel = (dpc as i32) - (b_def as i32);
                    self.ir
                        .push([OP_B_IMM26, 0, (rel as u32) & 0x03FF_FFFF, 0]);
                }

                let exit_pc = self.ir.len();
                self.ir[b_body_fallout][2] =
                    ((exit_pc as i32 - b_body_fallout as i32) as u32) & 0x03FF_FFFF;

                let sw_ctx = fctx.cf_stack.pop().unwrap();
                for op_i in sw_ctx.break_ops {
                    self.ir[op_i][2] = ((exit_pc as i32 - op_i as i32) as u32) & 0x03FF_FFFF;
                }
                fctx.next_sp_off = saved_sp;
                let _ = fctx.local_static_scopes.pop();
                let _ = fctx.scopes.pop();
                *pos = cb + 1;
                Ok(())
            }
            Tok::Ident(kw) if kw == "break" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::Semi) {
                    return Err("Expected ';' after `break`".to_string());
                }
                *pos += 1;
                let Some(ctx) = fctx.cf_stack.last_mut() else {
                    return Err("`break` outside loop or switch".to_string());
                };
                let jmp = self.ir.len();
                self.ir.push([OP_B_IMM26, 0, 0, 0]);
                ctx.break_ops.push(jmp);
                Ok(())
            }
            Tok::Ident(kw) if kw == "continue" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::Semi) {
                    return Err("Expected ';' after `continue`".to_string());
                }
                *pos += 1;
                let Some(lctx) = fctx.cf_stack.iter_mut().rev().find(|c| c.is_loop) else {
                    return Err("`continue` outside loop".to_string());
                };
                let jmp = self.ir.len();
                if let Some(cpc) = lctx.continue_pc {
                    self.ir.push([
                        OP_B_IMM26,
                        0,
                        ((cpc as i32 - jmp as i32) as u32) & 0x03FF_FFFF,
                        0,
                    ]);
                } else {
                    self.ir.push([OP_B_IMM26, 0, 0, 0]);
                    lctx.continue_ops.push(jmp);
                }
                Ok(())
            }
            Tok::Ident(kw) if kw == "typedef" => {
                *pos += 1;
                let (_, _, base) =
                    parse_base_type(self.toks, self.pair_match, pos, limit, &mut self.tenv)?;
                loop {
                    let (alias_opt, mut ty, _) = parse_c99_declarator(
                        base.clone(),
                        self.toks,
                        self.pair_match,
                        pos,
                        limit,
                        &mut self.tenv,
                    )?;
                    let Some(alias) = alias_opt else {
                        return Err("Expected alias identifier in local `typedef`".to_string());
                    };
                    if self.toks.get(*pos) == Some(&Tok::LParen) {
                        let rp = self.pair_match[*pos];
                        let (fp_ps, fp_v) =
                            parse_fnptr_sig_params(&self.toks[*pos + 1..rp], &mut self.tenv)?;
                        ty = CType::FnPtr {
                            ret: Box::new(ty),
                            params: fp_ps,
                            is_variadic: fp_v,
                        };
                        *pos = rp + 1;
                    }
                    self.tenv.typedefs.insert(alias, ty);
                    if self.toks.get(*pos) == Some(&Tok::Comma) {
                        *pos += 1;
                        continue;
                    }
                    if self.toks.get(*pos) == Some(&Tok::Semi) {
                        *pos += 1;
                        break;
                    }
                    return Err("Expected ';' after local `typedef`".to_string());
                }
                Ok(())
            }
            _ if self.tenv.is_type_start(self.toks, *pos) => {
                // Local variable / function-pointer / array / struct / enum / hoisted static declaration!
                let (local_is_static, local_is_extern, base_ty) =
                    parse_base_type(self.toks, self.pair_match, pos, limit, &mut self.tenv)?;
                if self.toks.get(*pos) == Some(&Tok::Semi) {
                    *pos += 1;
                    return Ok(());
                }
                loop {
                    let (vname_opt, mut vty, unsized_arr) = parse_c99_declarator(
                        base_ty.clone(),
                        self.toks,
                        self.pair_match,
                        pos,
                        limit,
                        &mut self.tenv,
                    )?;
                    let Some(vname) = vname_opt else {
                        return Err("Expected variable name in local declaration".to_string());
                    };

                    if local_is_extern || self.toks.get(*pos) == Some(&Tok::LParen) {
                        // Local `extern T var;` or `extern Ret fn(...);`
                        if self.toks.get(*pos) == Some(&Tok::LParen) {
                            let rp = self.pair_match[*pos];
                            let (ptys, is_var) =
                                parse_fnptr_sig_params(&self.toks[*pos + 1..rp], &mut self.tenv)?;
                            let _has_bv = matches!(vty, CType::Struct(_))
                                || ptys.iter().any(|t| matches!(t, CType::Struct(_)));
                            self.func_ret_map.insert(vname.clone(), vty.clone());
                            self.fn_protos.insert(
                                vname,
                                FnProtoSig {
                                    ret_ty: vty,
                                    param_tys: ptys,
                                    is_variadic: is_var,
                                            },
                            );
                            *pos = rp + 1;
                        } else if !self.global_name_map.contains_key(&vname) {
                            let mut ext_ty = vty.clone();
                            if unsized_arr {
                                ext_ty = CType::Array(Box::new(ext_ty), 0);
                            }
                            self.extern_global_types.insert(vname.clone(), ext_ty);
                            self.extern_globals.insert(vname);
                        }
                        if self.toks.get(*pos) == Some(&Tok::Comma) {
                            *pos += 1;
                            continue;
                        }
                        if self.toks.get(*pos) == Some(&Tok::Semi) {
                            *pos += 1;
                            break;
                        }
                        return Err("Expected ';' after local `extern` declaration".to_string());
                    }

                    if local_is_static {
                        // Hoist function-local `static` variable into `__DATA,__data`!
                        let (init_bytes, ptr_relocs) = if self.toks.get(*pos) == Some(&Tok::Assign) {
                            *pos += 1;
                            let init_end = find_top_init_end(self.toks, self.pair_match, *pos, limit);
                            let (ib, rels, resolved_ty) = encode_global_initializer(
                                &vty,
                                unsized_arr,
                                self.toks,
                                self.pair_match,
                                pos,
                                init_end,
                                &self.tenv,
                            )?;
                            vty = resolved_ty;
                            (ib, rels)
                        } else {
                            if unsized_arr {
                                return Err(format!("Unsized static local array `{vname}[]` requires initializer"));
                            }
                            (vec![0u8; vty.size_of(&self.tenv.structs).max(1)], Vec::new())
                        };
                        let g_align = vty.align_of(&self.tenv.structs).clamp(1, 8);
                        while self.data_bytes.len() % g_align != 0 {
                            self.data_bytes.push(0);
                        }
                        let off_in_data = self.data_bytes.len();
                        self.data_bytes.extend_from_slice(&init_bytes);
                        let g_idx = self.globals.len();
                        let mangled = format!("___lstatic_{}_{}_{g_idx}", fctx.fn_c_name, vname);
                        self.globals.push(GlobalVarDef {
                            macho_sym: mangled.clone(),
                            c_name: mangled,
                            is_static: true,
                            ty: vty,
                            offset_in_data: off_in_data,
                            ptr_relocs,
                        });
                        if let Some(lsc) = fctx.local_static_scopes.last_mut() {
                            lsc.insert(vname, g_idx);
                        }
                        if self.toks.get(*pos) == Some(&Tok::Comma) {
                            *pos += 1;
                            continue;
                        }
                        if self.toks.get(*pos) == Some(&Tok::Semi) {
                            *pos += 1;
                            break;
                        }
                        return Err("Expected ',' or ';' after static local declaration".to_string());
                    }

                    // Determine array length from initializer if `unsized_arr`
                    if unsized_arr {
                        if self.toks.get(*pos) != Some(&Tok::Assign) {
                            return Err(format!("Unsized local array `{vname}[]` requires initializer"));
                        }
                        if let Some(Tok::Str(sb)) = self.toks.get(*pos + 1) {
                            vty = CType::Array(Box::new(vty), sb.len() + 1);
                        } else if self.toks.get(*pos + 1) == Some(&Tok::LBrace) {
                            let cb = self.pair_match[*pos + 1];
                            let mut cnt = 0usize;
                            let mut ip = *pos + 2;
                            while ip < cb {
                                if self.toks[ip] == Tok::Comma {
                                    ip += 1;
                                    continue;
                                }
                                cnt += 1;
                                ip = find_top_init_end(self.toks, self.pair_match, ip, cb);
                                if self.toks.get(ip) == Some(&Tok::Comma) {
                                    ip += 1;
                                }
                            }
                            vty = CType::Array(Box::new(vty), cnt.max(1));
                        }
                    }

                    let v_size = vty.size_of(&self.tenv.structs).max(8);
                    let v_align = vty.align_of(&self.tenv.structs).clamp(1, 8);
                    let sp_off = fctx.alloc_bytes(v_size as u32, v_align as u32)?;

                    // Zero-fill stack aggregate (`Array` or `Struct`) first
                    if matches!(vty, CType::Array(_, _) | CType::Struct(_)) {
                        let actual_sz = vty.size_of(&self.tenv.structs);
                        self.emit_sp_addr(13, sp_off);
                        self.emit_zero_mem_at_x13(actual_sz);
                    }

                    fctx.scopes
                        .last_mut()
                        .unwrap()
                        .insert(vname, LocalVar { sp_offset: sp_off, ty: vty.clone() });

                    if self.toks.get(*pos) == Some(&Tok::Assign) {
                        *pos += 1;
                        let init_end = self.find_decl_init_end(*pos, limit);
                        self.compile_local_initializer(&vty, sp_off, pos, init_end, fctx)?;
                    } else if !matches!(vty, CType::Array(_, _) | CType::Struct(_)) {
                        self.emit_imm64(0, 0);
                        self.emit_sp_addr(9, sp_off);
                        self.emit_store_to_addr(0, 9, &vty);
                    }

                    if self.toks.get(*pos) == Some(&Tok::Comma) {
                        *pos += 1;
                        continue;
                    }
                    if self.toks.get(*pos) == Some(&Tok::Semi) {
                        *pos += 1;
                        break;
                    }
                    return Err("Expected ',' or ';' after local variable declaration".to_string());
                }
                Ok(())
            }
            _ => {
                let semi = self.find_stmt_semi(*pos, limit)?;
                let _ = self.compile_expr(pos, semi, fctx)?;
                *pos = semi + 1;
                Ok(())
            }
        }
    }

    fn emit_zero_mem_at_x13(&mut self, sz: usize) {
        let mut off = 0usize;
        while off + 8 <= sz {
            self.emit_add_offset_to_reg(12, 13, off);
            self.ir.push([OP_STR_X_MEM, pack_regs(31, 12, 0, 0), 0, 0]);
            off += 8;
        }
        while off < sz {
            self.emit_add_offset_to_reg(12, 13, off);
            self.ir.push([OP_STRB_W_MEM, pack_regs(31, 12, 0, 0), 0, 0]);
            off += 1;
        }
    }

    fn compile_local_initializer(
        &mut self,
        vty: &CType,
        sp_off: u32,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<(), String> {
        // `char buf[N] = "literal"`
        if let CType::Array(elem, len) = vty {
            if (**elem == CType::i8() || **elem == CType::u8())
                && matches!(self.toks.get(*pos), Some(Tok::Str(_)))
            {
                if let Tok::Str(sb) = self.toks[*pos].clone() {
                    *pos += 1;
                    for (idx, &b) in sb.iter().take(*len).enumerate() {
                        self.emit_imm64(0, b as i64);
                        self.emit_sp_addr(9, sp_off);
                        self.emit_add_offset_to_reg(9, 9, idx);
                        self.ir.push([OP_STRB_W_MEM, pack_regs(0, 9, 0, 0), 0, 0]);
                    }
                    return Ok(());
                }
            }
        }

        // `{ ... }` aggregate initializer for local array or struct
        if self.toks.get(*pos) == Some(&Tok::LBrace) {
            let cb = self.pair_match[*pos];
            let mut ip = *pos + 1;
            *pos = cb + 1;

            match vty {
                CType::Array(elem, len) => {
                    let esz = elem.size_of(&self.tenv.structs);
                    let mut idx = 0usize;
                    while ip < cb {
                        if self.toks[ip] == Tok::Comma {
                            ip += 1;
                            continue;
                        }
                        if self.toks[ip] == Tok::LBracket {
                            let rb = self.pair_match[ip];
                            if self.toks.get(rb + 1) == Some(&Tok::Assign) {
                                let mut cpos = ip + 1;
                                let d_idx = eval_const_expr(self.toks, self.pair_match, &mut cpos, rb, &self.tenv)?;
                                if d_idx < 0 || (d_idx as usize) >= *len {
                                    return Err(format!("Local array designator `[{d_idx}]` out of bounds (len={len})"));
                                }
                                idx = d_idx as usize;
                                ip = rb + 2;
                            }
                        }
                        if idx >= *len {
                            break;
                        }
                        let e_end = self.find_decl_init_end(ip, cb);
                        if self.toks.get(ip) == Some(&Tok::LBrace) {
                            self.compile_local_initializer(
                                elem,
                                sp_off + (idx * esz) as u32,
                                &mut ip,
                                e_end,
                                fctx,
                            )?;
                        } else {
                            let rty = self.compile_assign(&mut ip, e_end, fctx)?;
                            self.emit_coerce_reg(0, &rty, elem);
                            self.emit_sp_addr(9, sp_off);
                            self.emit_add_offset_to_reg(9, 9, idx * esz);
                            self.emit_store_to_addr(0, 9, elem);
                        }
                        idx += 1;
                        if self.toks.get(ip) == Some(&Tok::Comma) {
                            ip += 1;
                        }
                    }
                    return Ok(());
                }
                CType::Struct(sname) => {
                    let Some(sdef) = self.tenv.structs.get(sname).cloned() else {
                        return Err(format!("Unknown struct `{sname}`"));
                    };
                    let mut f_idx = 0usize;
                    while ip < cb {
                        if self.toks[ip] == Tok::Comma {
                            ip += 1;
                            continue;
                        }
                        let field = if self.toks[ip] == Tok::Dot {
                            let mut cur_sdef = sdef.clone();
                            let mut acc_off = 0usize;
                            let mut last_ty = CType::Void;
                            let mut first_done = false;
                            while self.toks.get(ip) == Some(&Tok::Dot) {
                                let Some(Tok::Ident(fnm)) = self.toks.get(ip + 1).cloned() else {
                                    return Err("Expected field name after '.'".to_string());
                                };
                                let Some((pf, fd)) =
                                    cur_sdef.fields.iter().enumerate().find(|(_, f)| f.name == fnm)
                                else {
                                    return Err(format!("Unknown field `.{fnm}` in `struct {}`", cur_sdef.name));
                                };
                                if !first_done {
                                    f_idx = pf + 1;
                                    first_done = true;
                                }
                                acc_off += fd.offset;
                                last_ty = fd.ty.clone();
                                ip += 2;
                                if self.toks.get(ip) == Some(&Tok::Dot) {
                                    let CType::Struct(sub_sn) = &last_ty else {
                                        return Err("Chained `.a.b` designator on non-struct/union member".to_string());
                                    };
                                    cur_sdef = self
                                        .tenv
                                        .structs
                                        .get(sub_sn)
                                        .cloned()
                                        .ok_or_else(|| format!("Unknown sub-struct `{sub_sn}`"))?;
                                }
                            }
                            if self.toks.get(ip) != Some(&Tok::Assign) {
                                return Err("Expected '=' after `.field`".to_string());
                            }
                            ip += 1;
                            StructField {
                                name: String::new(),
                                offset: acc_off,
                                ty: last_ty,
                            }
                        } else {
                            let Some(fd) = sdef.fields.get(f_idx).cloned() else {
                                break;
                            };
                            f_idx += 1;
                            fd
                        };
                        let e_end = self.find_decl_init_end(ip, cb);
                        if self.toks.get(ip) == Some(&Tok::LBrace) {
                            self.compile_local_initializer(
                                &field.ty,
                                sp_off + (field.offset as u32),
                                &mut ip,
                                e_end,
                                fctx,
                            )?;
                        } else {
                            let rty = self.compile_assign(&mut ip, e_end, fctx)?;
                            self.emit_coerce_reg(0, &rty, &field.ty);
                            self.emit_sp_addr(9, sp_off);
                            self.emit_add_offset_to_reg(9, 9, field.offset);
                            self.emit_store_to_addr(0, 9, &field.ty);
                        }
                        if self.toks.get(ip) == Some(&Tok::Comma) {
                            ip += 1;
                        }
                    }
                    return Ok(());
                }
                _ => {}
            }
        }

        // Scalar or struct-copy expression `Type x = expr`
        let rty = self.compile_assign(pos, limit, fctx)?;
        self.emit_coerce_reg(0, &rty, vty);
        self.emit_sp_addr(9, sp_off);
        self.emit_store_to_addr(0, 9, vty);
        Ok(())
    }

    fn find_decl_init_end(&self, mut p: usize, limit: usize) -> usize {
        while p < limit {
            match &self.toks[p] {
                Tok::LParen | Tok::LBracket | Tok::LBrace => p = self.pair_match[p] + 1,
                Tok::Comma | Tok::Semi => return p,
                _ => p += 1,
            }
        }
        limit
    }

    fn find_stmt_semi(&self, mut p: usize, limit: usize) -> Result<usize, String> {
        while p < limit {
            match &self.toks[p] {
                Tok::LParen | Tok::LBracket | Tok::LBrace => p = self.pair_match[p] + 1,
                Tok::Semi => return Ok(p),
                _ => p += 1,
            }
        }
        Err("Missing ';' at end of statement".to_string())
    }

    // Comma expression `e1, e2`
    fn compile_expr(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_assign(pos, limit, fctx)?;
        while *pos < limit && self.toks[*pos] == Tok::Comma {
            *pos += 1;
            ty = self.compile_assign(pos, limit, fctx)?;
        }
        Ok(ty)
    }

    fn find_top_level_assign_op(&self, start: usize, limit: usize) -> Option<(usize, Tok)> {
        let mut p = start;
        while p < limit {
            match &self.toks[p] {
                Tok::LParen | Tok::LBracket | Tok::LBrace => p = self.pair_match[p] + 1,
                Tok::Comma | Tok::Question | Tok::Colon => return None,
                Tok::Assign
                | Tok::PlusEq
                | Tok::MinusEq
                | Tok::StarEq
                | Tok::SlashEq
                | Tok::PercentEq
                | Tok::AmpEq
                | Tok::PipeEq
                | Tok::CaretEq
                | Tok::ShlEq
                | Tok::ShrEq => return Some((p, self.toks[p].clone())),
                _ => p += 1,
            }
        }
        None
    }

    fn compile_assign(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        if let Some((op_idx, op_tok)) = self.find_top_level_assign_op(*pos, limit) {
            let mut lpos = *pos;
            let lloc = self.compile_lvalue(&mut lpos, op_idx, fctx)?;
            if lpos != op_idx {
                return Err("Invalid left-hand side of assignment".to_string());
            }
            *pos = op_idx + 1;

            match lloc {
                LValLoc::MemoryAddr(lty) => {
                    let addr_slot = fctx.alloc_temp_slot()?;
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), addr_slot, 0]);
                    let rty = self.compile_assign(pos, limit, fctx)?;

                    if op_tok != Tok::Assign {
                        let rhs_slot = fctx.alloc_temp_slot()?;
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), rhs_slot, 0]);
                        self.ir
                            .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), addr_slot, 0]);
                        let _ = self.emit_load_from_addr(9, 9, &lty);
                        self.ir
                            .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), rhs_slot, 0]);
                        fctx.free_temp_slot();
                        let alu_ty = self.emit_compound_alu(&op_tok, &lty, &rty)?;
                        self.emit_coerce_reg(0, &alu_ty, &lty);
                    } else {
                        self.emit_coerce_reg(0, &rty, &lty);
                    }

                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), addr_slot, 0]);
                    self.emit_store_to_addr(0, 9, &lty);
                    fctx.free_temp_slot();
                    return Ok(lty);
                }
                LValLoc::ObjcProp {
                    recv_slot,
                    getter_sel,
                    setter_sel,
                    ty,
                } => {
                    let Some(ssel) = setter_sel else {
                        return Err(format!("Cannot assign to readonly @property `{getter_sel}`"));
                    };
                    let rty = self.compile_assign(pos, limit, fctx)?;
                    if op_tok != Tok::Assign {
                        let rhs_slot = fctx.alloc_temp_slot()?;
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), rhs_slot, 0]);
                        let gsel_idx = self.intern_selector(&getter_sel);
                        self.emit_load_selref(1, gsel_idx);
                        self.ir
                            .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), recv_slot, 0]);
                        self.emit_bl("_objc_msgSend");
                        if ty == CType::f64() {
                            self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                        } else if ty == CType::f32() {
                            self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
                            self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                        }
                        self.ir.push([OP_ORR_X, pack_regs(9, 31, 0, 0), 0, 0]);
                        self.ir
                            .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), rhs_slot, 0]);
                        fctx.free_temp_slot();
                        let alu_ty = self.emit_compound_alu(&op_tok, &ty, &rty)?;
                        self.emit_coerce_reg(0, &alu_ty, &ty);
                    } else {
                        self.emit_coerce_reg(0, &rty, &ty);
                    }
                    let val_slot = fctx.alloc_temp_slot()?;
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), val_slot, 0]);
                    if ty == CType::f64() {
                        self.ir.push([OP_FMOV_D_X, pack_regs(0, 0, 0, 0), 0, 0]);
                    } else if ty == CType::f32() {
                        self.ir.push([OP_FMOV_D_X, pack_regs(0, 0, 0, 0), 0, 0]);
                        self.ir.push([OP_FCVT_S_D, pack_regs(0, 0, 0, 0), 0, 0]);
                    } else {
                        self.ir
                            .push([OP_LDR_SP_UOFF, pack_regs(2, 0, 0, 0), val_slot, 0]);
                    }
                    let ssel_idx = self.intern_selector(&ssel);
                    self.emit_load_selref(1, ssel_idx);
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), recv_slot, 0]);
                    self.emit_bl("_objc_msgSend");
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), val_slot, 0]);
                    fctx.free_temp_slot();
                    fctx.free_temp_slot(); // free `recv_slot`
                    return Ok(ty);
                }
            }
        }
        self.compile_ternary(pos, limit, fctx)
    }

    /// Evaluates LHS in `x9` and RHS in `x0` into result in `x0` (supporting both integer and IEEE-754 float/double).
    fn emit_compound_alu(&mut self, op_tok: &Tok, lty: &CType, rty: &CType) -> Result<CType, String> {
        if lty.is_float() || rty.is_float() {
            self.emit_coerce_reg(9, lty, &CType::f64());
            self.emit_coerce_reg(0, rty, &CType::f64());
            self.ir.push([OP_FMOV_D_X, pack_regs(0, 9, 0, 0), 0, 0]);
            self.ir.push([OP_FMOV_D_X, pack_regs(1, 0, 0, 0), 0, 0]);
            match op_tok {
                Tok::PlusEq => self.ir.push([OP_FADD_D, pack_regs(0, 0, 1, 0), 0, 0]),
                Tok::MinusEq => self.ir.push([OP_FSUB_D, pack_regs(0, 0, 1, 0), 0, 0]),
                Tok::StarEq => self.ir.push([OP_FMUL_D, pack_regs(0, 0, 1, 0), 0, 0]),
                Tok::SlashEq => self.ir.push([OP_FDIV_D, pack_regs(0, 0, 1, 0), 0, 0]),
                _ => return Err("Bitwise/modulo compound assignment invalid on floating-point".to_string()),
            }
            self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
            return Ok(CType::Float { bytes: 8 });
        }
        let is_uns = lty.is_unsigned() || rty.is_unsigned();
        if let CType::Ptr(elem) = lty {
            let esz = elem.size_of(&self.tenv.structs).max(1);
            if esz > 1 && matches!(op_tok, Tok::PlusEq | Tok::MinusEq) {
                self.emit_imm64(10, esz as i64);
                self.ir.push([OP_MUL_X, pack_regs(0, 0, 10, 0), 0, 0]);
            }
        }
        match op_tok {
            Tok::PlusEq => self.ir.push([OP_ADD_X, pack_regs(0, 9, 0, 0), 0, 0]),
            Tok::MinusEq => self.ir.push([OP_SUB_X, pack_regs(0, 9, 0, 0), 0, 0]),
            Tok::StarEq => self.ir.push([OP_MUL_X, pack_regs(0, 9, 0, 0), 0, 0]),
            Tok::SlashEq => {
                let op = if is_uns { OP_UDIV_X } else { OP_SDIV_X };
                self.ir.push([op, pack_regs(0, 9, 0, 0), 0, 0]);
            }
            Tok::PercentEq => {
                let div_op = if is_uns { OP_UDIV_X } else { OP_SDIV_X };
                self.ir.push([div_op, pack_regs(10, 9, 0, 0), 0, 0]);
                self.ir.push([OP_MSUB_X, pack_regs(0, 10, 0, 0), 0, 9]);
            }
            Tok::AmpEq => self.ir.push([OP_AND_X, pack_regs(0, 9, 0, 0), 0, 0]),
            Tok::PipeEq => self.ir.push([OP_ORR_X, pack_regs(0, 9, 0, 0), 0, 0]),
            Tok::CaretEq => self.ir.push([OP_EOR_X, pack_regs(0, 9, 0, 0), 0, 0]),
            Tok::ShlEq => self.ir.push([OP_LSLV_X, pack_regs(0, 9, 0, 0), 0, 0]),
            Tok::ShrEq => {
                let op = if lty.is_unsigned() {
                    OP_LSRV_X
                } else {
                    OP_ASRV_X
                };
                self.ir.push([op, pack_regs(0, 9, 0, 0), 0, 0]);
            }
            _ => return Err("Unknown compound assignment operator".to_string()),
        }
        Ok(lty.clone())
    }

    /// Unified Lvalue Compiler: evaluates target memory address into `x0` (or `ObjcProp`).
    fn compile_lvalue(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<LValLoc, String> {
        if *pos >= limit {
            return Err("Expected lvalue expression".to_string());
        }
        if self.toks[*pos] == Tok::Star {
            *pos += 1;
            let ptr_ty = self.compile_unary(pos, limit, fctx)?;
            return match ptr_ty {
                CType::Ptr(inner) => Ok(LValLoc::MemoryAddr(*inner)),
                _ => Err("Cannot dereference non-pointer type".to_string()),
            };
        }

        // Base lvalue or primary expression followed by `[idx]`, `.field`, `->field`
        let mut cur_loc: LValLoc;
        match &self.toks[*pos] {
            Tok::LParen => {
                if let Some(comp_ty) = self.try_compile_compound_literal_addr(pos, limit, fctx)? {
                    cur_loc = LValLoc::MemoryAddr(comp_ty);
                } else {
                    let rp = self.pair_match[*pos];
                    let mut inner = *pos + 1;
                    cur_loc = self.compile_lvalue(&mut inner, rp, fctx)?;
                    *pos = rp + 1;
                }
            }
            Tok::Ident(name) if self.toks.get(*pos + 1) != Some(&Tok::LParen) => {
                let vname = name.clone();
                *pos += 1;
                if let Some(lvar) = fctx.lookup_local(&vname) {
                    self.emit_sp_addr(0, lvar.sp_offset);
                    cur_loc = LValLoc::MemoryAddr(lvar.ty);
                } else if let Some(gi) = fctx.lookup_local_static(&vname) {
                    self.emit_load_global_addr(0, gi);
                    cur_loc = LValLoc::MemoryAddr(self.globals[gi].ty.clone());
                } else if let Some(cls) = fctx.objc_class_ctx.clone() {
                    if self
                        .tenv
                        .objc_classes
                        .get(&cls)
                        .is_some_and(|s| s.ivars.iter().any(|iv| iv.name == vname))
                    {
                        let iv_ty = self.emit_ivar_addr_into_x0(&cls, &vname, fctx)?;
                        cur_loc = LValLoc::MemoryAddr(iv_ty);
                    } else if let Some(&gi) = self.global_name_map.get(&vname) {
                        self.emit_load_global_addr(0, gi);
                        cur_loc = LValLoc::MemoryAddr(self.globals[gi].ty.clone());
                    } else if self.extern_globals.contains(&vname) {
                        self.emit_load_got_sym(0, &format!("_{vname}"));
                        // Default unknown-typed extern array/global slot to byte/int addressable memory;
                        // wait: preserve exact extern global type when tracked!
                        let ety = self
                            .extern_global_types_lookup(&vname)
                            .unwrap_or_else(CType::i64);
                        cur_loc = LValLoc::MemoryAddr(ety);
                    } else {
                        return Err(format!("Undeclared lvalue `{vname}`"));
                    }
                } else if let Some(&gi) = self.global_name_map.get(&vname) {
                    self.emit_load_global_addr(0, gi);
                    cur_loc = LValLoc::MemoryAddr(self.globals[gi].ty.clone());
                } else if self.extern_globals.contains(&vname) {
                    self.emit_load_got_sym(0, &format!("_{vname}"));
                    let ety = self
                        .extern_global_types_lookup(&vname)
                        .unwrap_or_else(CType::i64);
                    cur_loc = LValLoc::MemoryAddr(ety);
                } else {
                    return Err(format!("Undeclared lvalue `{vname}`"));
                }
            }
            _ => {
                // E.g. `(get_ptr())[i]` or `[self model].prop = 1`
                let pty = self.compile_primary(pos, limit, fctx)?;
                if matches!(&pty, CType::Ptr(_) | CType::ObjcId(_)) && *pos < limit {
                    // Wrap pointer value currently in `x0` into a synthetic temp slot so postfix `->`, `[i]`, `.prop` works!
                    let slot = fctx.alloc_temp_slot()?;
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), slot, 0]);
                    self.emit_sp_addr(0, slot);
                    cur_loc = LValLoc::MemoryAddr(pty);
                } else {
                    return Err("Expression is not an assignable lvalue".to_string());
                }
            }
        }

        // Postfix lvalue navigators: `[idx]`, `.field` / `.prop`, `->field` / `->_ivar`
        while *pos < limit {
            match &self.toks[*pos] {
                Tok::LBracket => {
                    let LValLoc::MemoryAddr(base_ty) = cur_loc else {
                        return Err("Cannot subscript Objective-C property directly".to_string());
                    };
                    let rb = self.pair_match[*pos];
                    let elem_ty = match &base_ty {
                        CType::Array(e, _) => (**e).clone(),
                        CType::Ptr(e) => {
                            // Load the pointer value from its lvalue address `[x0]` first!
                            self.ir.push([OP_LDR_X_MEM, pack_regs(0, 0, 0, 0), 0, 0]);
                            (**e).clone()
                        }
                        _ => return Err("Subscripted value is neither array nor pointer".to_string()),
                    };
                    let base_slot = fctx.alloc_temp_slot()?;
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), base_slot, 0]);
                    let mut ipos = *pos + 1;
                    let _ = self.compile_expr(&mut ipos, rb, fctx)?;
                    let esz = elem_ty.size_of(&self.tenv.structs).max(1);
                    if esz > 1 {
                        self.emit_imm64(10, esz as i64);
                        self.ir.push([OP_MUL_X, pack_regs(0, 0, 10, 0), 0, 0]);
                    }
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), base_slot, 0]);
                    fctx.free_temp_slot();
                    self.ir.push([OP_ADD_X, pack_regs(0, 9, 0, 0), 0, 0]);
                    cur_loc = LValLoc::MemoryAddr(elem_ty);
                    *pos = rb + 1;
                }
                Tok::Dot => {
                    let Some(Tok::Ident(fname)) = self.toks.get(*pos + 1).cloned() else {
                        return Err("Expected member name after '.'".to_string());
                    };
                    *pos += 2;
                    let LValLoc::MemoryAddr(base_ty) = cur_loc else {
                        return Err("Chained Objective-C property lvalue requires intermediate variable".to_string());
                    };
                    match base_ty {
                        CType::Struct(sname) => {
                            let Some(sdef) = self.tenv.structs.get(&sname) else {
                                return Err(format!("Unknown struct `{sname}`"));
                            };
                            let Some(fd) = sdef.find_field(&fname) else {
                                return Err(format!("No field `.{fname}` on `struct {sname}`"));
                            };
                            let f_off = fd.offset;
                            let f_ty = fd.ty.clone();
                            self.emit_add_offset_to_reg(0, 0, f_off);
                            cur_loc = LValLoc::MemoryAddr(f_ty);
                        }
                        CType::ObjcId(cls_hint) => {
                            // Load `id` pointer from `[x0]` and save in `recv_slot`!
                            self.ir.push([OP_LDR_X_MEM, pack_regs(0, 0, 0, 0), 0, 0]);
                            let recv_slot = fctx.alloc_temp_slot()?;
                            self.ir
                                .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), recv_slot, 0]);
                            let (getter_sel, setter_sel, pty) = if let Some(prop) =
                                self.tenv.resolve_objc_prop(cls_hint.as_deref(), &fname)
                            {
                                (
                                    prop.getter_sel.clone(),
                                    prop.setter_sel.clone(),
                                    prop.ty.clone(),
                                )
                            } else {
                                (
                                    fname.clone(),
                                    Some(format!("set{}:", capitalize_first(&fname))),
                                    CType::i64(),
                                )
                            };
                            cur_loc = LValLoc::ObjcProp {
                                recv_slot,
                                getter_sel,
                                setter_sel,
                                ty: pty,
                            };
                        }
                        _ => return Err("Member '.' applied to non-struct / non-object".to_string()),
                    }
                }
                Tok::Arrow => {
                    let Some(Tok::Ident(fname)) = self.toks.get(*pos + 1).cloned() else {
                        return Err("Expected member name after '->'".to_string());
                    };
                    *pos += 2;
                    let LValLoc::MemoryAddr(base_ty) = cur_loc else {
                        return Err("Invalid '->' on property".to_string());
                    };
                    // Dereference the pointer stored at `[x0]`!
                    self.ir.push([OP_LDR_X_MEM, pack_regs(10, 0, 0, 0), 0, 0]);
                    match base_ty {
                        CType::Ptr(inner) => {
                            let CType::Struct(sname) = *inner else {
                                return Err("'->' applied to pointer to non-struct".to_string());
                            };
                            let Some(sdef) = self.tenv.structs.get(&sname) else {
                                return Err(format!("Unknown struct `{sname}`"));
                            };
                            let Some(fd) = sdef.find_field(&fname) else {
                                return Err(format!("No field `->{fname}` on `struct {sname}`"));
                            };
                            let f_off = fd.offset;
                            let f_ty = fd.ty.clone();
                            self.emit_add_offset_to_reg(0, 10, f_off);
                            cur_loc = LValLoc::MemoryAddr(f_ty);
                        }
                        CType::ObjcId(cls_opt) => {
                            let cls = cls_opt
                                .or_else(|| fctx.objc_class_ctx.clone())
                                .ok_or_else(|| "Typed ObjC pointer required for `->ivar`".to_string())?;
                            let Some(cspec) = self.tenv.objc_classes.get(&cls) else {
                                return Err(format!("Unknown ObjC class `{cls}`"));
                            };
                            let Some(iv) = cspec.ivars.iter().find(|v| v.name == fname) else {
                                return Err(format!("No ivar `->{fname}` on `{cls}`"));
                            };
                            let iv_ty = iv.ty.clone();
                            let iv_sym = self.intern_ivar_sym(&cls, &fname);
                            self.emit_load_ivar_offset(9, iv_sym);
                            self.ir.push([OP_ADD_X, pack_regs(0, 10, 9, 0), 0, 0]);
                            cur_loc = LValLoc::MemoryAddr(iv_ty);
                        }
                        _ => return Err("'->' applied to non-pointer".to_string()),
                    }
                }
                _ => break,
            }
        }
        Ok(cur_loc)
    }

    fn compile_ternary(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let ty = self.compile_logical_or(pos, limit, fctx)?;
        if *pos < limit && self.toks[*pos] == Tok::Question {
            *pos += 1;
            let mut scan = *pos;
            let mut qd = 0usize;
            let mut colon_idx = None;
            while scan < limit {
                match &self.toks[scan] {
                    Tok::LParen | Tok::LBracket | Tok::LBrace => scan = self.pair_match[scan] + 1,
                    Tok::Question => {
                        qd += 1;
                        scan += 1;
                    }
                    Tok::Colon => {
                        if qd == 0 {
                            colon_idx = Some(scan);
                            break;
                        }
                        qd -= 1;
                        scan += 1;
                    }
                    _ => scan += 1,
                }
            }
            let Some(c_idx) = colon_idx else {
                return Err("Missing ':' in ternary `?:`".to_string());
            };
            let cbz_f = self.ir.len();
            self.ir.push([OP_CBZ_X, pack_regs(0, 0, 0, 0), 0, 0]);
            let t_ty = self.compile_expr(pos, c_idx, fctx)?;
            let b_end = self.ir.len();
            self.ir.push([OP_B_IMM26, 0, 0, 0]);
            let f_pc = self.ir.len();
            self.ir[cbz_f][2] = ((f_pc as i32 - cbz_f as i32) as u32) & 0x7FFFF;
            *pos = c_idx + 1;
            let _ = self.compile_ternary(pos, limit, fctx)?;
            let end_pc = self.ir.len();
            self.ir[b_end][2] = ((end_pc as i32 - b_end as i32) as u32) & 0x03FF_FFFF;
            return Ok(t_ty);
        }
        Ok(ty)
    }

    fn compile_logical_or(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_logical_and(pos, limit, fctx)?;
        let mut tj = Vec::new();
        while *pos < limit && self.toks[*pos] == Tok::PipePipe {
            *pos += 1;
            let j = self.ir.len();
            self.ir.push([OP_CBNZ_X, pack_regs(0, 0, 0, 0), 0, 0]);
            tj.push(j);
            let _ = self.compile_logical_and(pos, limit, fctx)?;
            ty = CType::i32();
        }
        if !tj.is_empty() {
            self.ir.push([OP_CMP_X, pack_regs(0, 0, 31, 0), 0, 0]);
            self.ir.push([OP_CSET_X, pack_regs(0, 0, 0, COND_NE), 0, 0]);
            let b_done = self.ir.len();
            self.ir.push([OP_B_IMM26, 0, 2, 0]);
            let t_pc = self.ir.len();
            self.emit_imm64(0, 1);
            let d_pc = self.ir.len();
            self.ir[b_done][2] = ((d_pc as i32 - b_done as i32) as u32) & 0x03FF_FFFF;
            for j in tj {
                self.ir[j][2] = ((t_pc as i32 - j as i32) as u32) & 0x7FFFF;
            }
        }
        Ok(ty)
    }

    fn compile_logical_and(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_bit_or(pos, limit, fctx)?;
        let mut fj = Vec::new();
        while *pos < limit && self.toks[*pos] == Tok::AmpAmp {
            *pos += 1;
            let j = self.ir.len();
            self.ir.push([OP_CBZ_X, pack_regs(0, 0, 0, 0), 0, 0]);
            fj.push(j);
            let _ = self.compile_bit_or(pos, limit, fctx)?;
            ty = CType::i32();
        }
        if !fj.is_empty() {
            self.ir.push([OP_CMP_X, pack_regs(0, 0, 31, 0), 0, 0]);
            self.ir.push([OP_CSET_X, pack_regs(0, 0, 0, COND_NE), 0, 0]);
            let b_done = self.ir.len();
            self.ir.push([OP_B_IMM26, 0, 2, 0]);
            let f_pc = self.ir.len();
            self.emit_imm64(0, 0);
            let d_pc = self.ir.len();
            self.ir[b_done][2] = ((d_pc as i32 - b_done as i32) as u32) & 0x03FF_FFFF;
            for j in fj {
                self.ir[j][2] = ((f_pc as i32 - j as i32) as u32) & 0x7FFFF;
            }
        }
        Ok(ty)
    }

    fn compile_bit_or(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_bit_xor(pos, limit, fctx)?;
        while *pos < limit && self.toks[*pos] == Tok::Pipe {
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let rty = self.compile_bit_xor(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            self.ir.push([OP_ORR_X, pack_regs(0, 9, 0, 0), 0, 0]);
            fctx.free_temp_slot();
            ty = if ty.is_unsigned() || rty.is_unsigned() {
                CType::u64()
            } else {
                CType::i64()
            };
        }
        Ok(ty)
    }

    fn compile_bit_xor(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_bit_and(pos, limit, fctx)?;
        while *pos < limit && self.toks[*pos] == Tok::Caret {
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let rty = self.compile_bit_and(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            self.ir.push([OP_EOR_X, pack_regs(0, 9, 0, 0), 0, 0]);
            fctx.free_temp_slot();
            ty = if ty.is_unsigned() || rty.is_unsigned() {
                CType::u64()
            } else {
                CType::i64()
            };
        }
        Ok(ty)
    }

    fn compile_bit_and(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_equality(pos, limit, fctx)?;
        while *pos < limit && self.toks[*pos] == Tok::Amp {
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let rty = self.compile_equality(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            self.ir.push([OP_AND_X, pack_regs(0, 9, 0, 0), 0, 0]);
            fctx.free_temp_slot();
            ty = if ty.is_unsigned() || rty.is_unsigned() {
                CType::u64()
            } else {
                CType::i64()
            };
        }
        Ok(ty)
    }

    fn compile_equality(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_relational(pos, limit, fctx)?;
        while *pos < limit && matches!(self.toks[*pos], Tok::EqEq | Tok::NotEq) {
            let cond = if self.toks[*pos] == Tok::EqEq {
                COND_EQ
            } else {
                COND_NE
            };
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let rty = self.compile_relational(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            if ty.is_float() || rty.is_float() {
                self.emit_coerce_reg(9, &ty, &CType::f64());
                self.emit_coerce_reg(0, &rty, &CType::f64());
                self.ir.push([OP_FMOV_D_X, pack_regs(1, 9, 0, 0), 0, 0]);
                self.ir.push([OP_FMOV_D_X, pack_regs(2, 0, 0, 0), 0, 0]);
                self.ir.push([OP_FCMP_D, pack_regs(0, 1, 2, 0), 0, 0]);
            } else {
                self.ir.push([OP_CMP_X, pack_regs(0, 9, 0, 0), 0, 0]);
            }
            self.ir.push([OP_CSET_X, pack_regs(0, 0, 0, cond), 0, 0]);
            fctx.free_temp_slot();
            ty = CType::i32();
        }
        Ok(ty)
    }

    fn compile_relational(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_shift(pos, limit, fctx)?;
        while *pos < limit && matches!(self.toks[*pos], Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge) {
            let op_tok = self.toks[*pos].clone();
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let rty = self.compile_shift(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            if ty.is_float() || rty.is_float() {
                self.emit_coerce_reg(9, &ty, &CType::f64());
                self.emit_coerce_reg(0, &rty, &CType::f64());
                self.ir.push([OP_FMOV_D_X, pack_regs(1, 9, 0, 0), 0, 0]);
                self.ir.push([OP_FMOV_D_X, pack_regs(2, 0, 0, 0), 0, 0]);
                self.ir.push([OP_FCMP_D, pack_regs(0, 1, 2, 0), 0, 0]);
                // For IEEE-754 FCMP on AArch64: `<` is MI/LO (3), `<=` is LS (9), `>` is GT (12), `>=` is GE (10)
                let fcond = match &op_tok {
                    Tok::Lt => COND_LO,
                    Tok::Le => COND_LS,
                    Tok::Gt => COND_GT,
                    _ => COND_GE,
                };
                self.ir.push([OP_CSET_X, pack_regs(0, 0, 0, fcond), 0, 0]);
            } else {
                let is_uns = ty.is_unsigned() || rty.is_unsigned();
                let cond = match (&op_tok, is_uns) {
                    (Tok::Lt, false) => COND_LT,
                    (Tok::Le, false) => COND_LE,
                    (Tok::Gt, false) => COND_GT,
                    (_, false) => COND_GE,
                    (Tok::Lt, true) => COND_LO,
                    (Tok::Le, true) => COND_LS,
                    (Tok::Gt, true) => COND_HI,
                    (_, true) => COND_HS,
                };
                self.ir.push([OP_CMP_X, pack_regs(0, 9, 0, 0), 0, 0]);
                self.ir.push([OP_CSET_X, pack_regs(0, 0, 0, cond), 0, 0]);
            }
            fctx.free_temp_slot();
            ty = CType::i32();
        }
        Ok(ty)
    }

    fn compile_shift(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_additive(pos, limit, fctx)?;
        while *pos < limit && matches!(self.toks[*pos], Tok::Shl | Tok::Shr) {
            let is_shl = self.toks[*pos] == Tok::Shl;
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let _ = self.compile_additive(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            let op = if is_shl {
                OP_LSLV_X
            } else if ty.is_unsigned() {
                OP_LSRV_X
            } else {
                OP_ASRV_X
            };
            self.ir.push([op, pack_regs(0, 9, 0, 0), 0, 0]);
            fctx.free_temp_slot();
            ty = if ty.is_unsigned() {
                CType::u64()
            } else {
                CType::i64()
            };
        }
        Ok(ty)
    }

    fn compile_additive(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_multiplicative(pos, limit, fctx)?;
        while *pos < limit && matches!(self.toks[*pos], Tok::Plus | Tok::Minus) {
            let is_add = self.toks[*pos] == Tok::Plus;
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let rty = self.compile_multiplicative(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            fctx.free_temp_slot();

            // Pointer arithmetic: `Ptr + int`, `int + Ptr`, `Ptr - int`, AND `Ptr - Ptr`!
            match (&ty, &rty, is_add) {
                (CType::Ptr(elem), CType::Scalar { .. }, _) => {
                    let esz = elem.size_of(&self.tenv.structs).max(1);
                    if esz > 1 {
                        self.emit_imm64(10, esz as i64);
                        self.ir.push([OP_MUL_X, pack_regs(0, 0, 10, 0), 0, 0]);
                    }
                    let op = if is_add { OP_ADD_X } else { OP_SUB_X };
                    self.ir.push([op, pack_regs(0, 9, 0, 0), 0, 0]);
                }
                (CType::Scalar { .. }, CType::Ptr(elem), true) => {
                    let esz = elem.size_of(&self.tenv.structs).max(1);
                    if esz > 1 {
                        self.emit_imm64(10, esz as i64);
                        self.ir.push([OP_MUL_X, pack_regs(9, 9, 10, 0), 0, 0]);
                    }
                    self.ir.push([OP_ADD_X, pack_regs(0, 9, 0, 0), 0, 0]);
                    ty = rty;
                }
                (CType::Ptr(elem), CType::Ptr(_), false) => {
                    self.ir.push([OP_SUB_X, pack_regs(0, 9, 0, 0), 0, 0]);
                    let esz = elem.size_of(&self.tenv.structs).max(1);
                    if esz > 1 {
                        self.emit_imm64(10, esz as i64);
                        self.ir.push([OP_SDIV_X, pack_regs(0, 0, 10, 0), 0, 0]);
                    }
                    ty = CType::i64();
                }
                _ if ty.is_float() || rty.is_float() => {
                    self.emit_coerce_reg(9, &ty, &CType::f64());
                    self.emit_coerce_reg(0, &rty, &CType::f64());
                    self.ir.push([OP_FMOV_D_X, pack_regs(1, 9, 0, 0), 0, 0]);
                    self.ir.push([OP_FMOV_D_X, pack_regs(2, 0, 0, 0), 0, 0]);
                    let fop = if is_add { OP_FADD_D } else { OP_FSUB_D };
                    self.ir.push([fop, pack_regs(0, 1, 2, 0), 0, 0]);
                    self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                    ty = if ty == CType::f64() || rty == CType::f64() {
                        CType::f64()
                    } else {
                        CType::f32()
                    };
                }
                _ => {
                    let op = if is_add { OP_ADD_X } else { OP_SUB_X };
                    self.ir.push([op, pack_regs(0, 9, 0, 0), 0, 0]);
                    if ty.is_unsigned() || rty.is_unsigned() {
                        ty = CType::u64();
                    }
                }
            }
        }
        Ok(ty)
    }

    fn compile_multiplicative(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        let mut ty = self.compile_unary(pos, limit, fctx)?;
        while *pos < limit && matches!(self.toks[*pos], Tok::Star | Tok::Slash | Tok::Percent) {
            let kind = self.toks[*pos].clone();
            *pos += 1;
            let tmp = fctx.alloc_temp_slot()?;
            self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
            let rty = self.compile_unary(pos, limit, fctx)?;
            self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
            fctx.free_temp_slot();
            if ty.is_float() || rty.is_float() {
                self.emit_coerce_reg(9, &ty, &CType::f64());
                self.emit_coerce_reg(0, &rty, &CType::f64());
                self.ir.push([OP_FMOV_D_X, pack_regs(1, 9, 0, 0), 0, 0]);
                self.ir.push([OP_FMOV_D_X, pack_regs(2, 0, 0, 0), 0, 0]);
                let fop = match kind {
                    Tok::Star => OP_FMUL_D,
                    Tok::Slash => OP_FDIV_D,
                    _ => return Err("Modulo `%` invalid on floating-point".to_string()),
                };
                self.ir.push([fop, pack_regs(0, 1, 2, 0), 0, 0]);
                self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                ty = if ty == CType::f64() || rty == CType::f64() {
                    CType::f64()
                } else {
                    CType::f32()
                };
            } else {
                let is_uns = ty.is_unsigned() || rty.is_unsigned();
                match kind {
                    Tok::Star => self.ir.push([OP_MUL_X, pack_regs(0, 9, 0, 0), 0, 0]),
                    Tok::Slash => {
                        let op = if is_uns { OP_UDIV_X } else { OP_SDIV_X };
                        self.ir.push([op, pack_regs(0, 9, 0, 0), 0, 0]);
                    }
                    Tok::Percent => {
                        let div_op = if is_uns { OP_UDIV_X } else { OP_SDIV_X };
                        self.ir.push([div_op, pack_regs(10, 9, 0, 0), 0, 0]);
                        self.ir.push([OP_MSUB_X, pack_regs(0, 10, 0, 0), 0, 9]);
                    }
                    _ => unreachable!(),
                }
                ty = if is_uns { CType::u64() } else { CType::i64() };
            }
        }
        Ok(ty)
    }

    fn compile_unary(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        if *pos >= limit {
            return Err("Unexpected end of expression".to_string());
        }
        match &self.toks[*pos] {
            Tok::Plus => {
                *pos += 1;
                self.compile_unary(pos, limit, fctx)
            }
            Tok::Minus => {
                *pos += 1;
                let uty = self.compile_unary(pos, limit, fctx)?;
                if uty.is_float() {
                    self.ir.push([OP_FMOV_D_X, pack_regs(0, 0, 0, 0), 0, 0]);
                    self.ir.push([OP_FNEG_D, pack_regs(0, 0, 0, 0), 0, 0]);
                    self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                    Ok(uty)
                } else {
                    self.ir.push([OP_SUB_X, pack_regs(0, 31, 0, 0), 0, 0]);
                    Ok(CType::i64())
                }
            }
            Tok::Bang => {
                *pos += 1;
                let _ = self.compile_unary(pos, limit, fctx)?;
                self.ir.push([OP_CMP_X, pack_regs(0, 0, 31, 0), 0, 0]);
                self.ir.push([OP_CSET_X, pack_regs(0, 0, 0, COND_EQ), 0, 0]);
                Ok(CType::i32())
            }
            Tok::Tilde => {
                *pos += 1;
                let ty = self.compile_unary(pos, limit, fctx)?;
                self.emit_imm64(9, -1);
                self.ir.push([OP_EOR_X, pack_regs(0, 0, 9, 0), 0, 0]);
                Ok(ty)
            }
            // Address-of `&lval` or `&function_name`!
            Tok::Amp => {
                *pos += 1;
                if let Some(Tok::Ident(fnm)) = self.toks.get(*pos).cloned() {
                    if self.toks.get(*pos + 1) != Some(&Tok::LParen)
                        && !fctx.has_local(&fnm)
                        && fctx.lookup_local_static(&fnm).is_none()
                        && !self.global_name_map.contains_key(&fnm)
                        && !self.extern_globals.contains(&fnm)
                    {
                        if let Some(fp_ty) = self.try_load_function_address(&fnm) {
                            *pos += 1;
                            return Ok(fp_ty);
                        }
                    }
                }
                let target_end = self.find_unary_operand_end(*pos, limit);
                let lloc = self.compile_lvalue(pos, target_end, fctx)?;
                match lloc {
                    LValLoc::MemoryAddr(inner_ty) => Ok(CType::Ptr(Box::new(inner_ty))),
                    LValLoc::ObjcProp { .. } => {
                        Err("Cannot take memory address `&` of an Objective-C @property".to_string())
                    }
                }
            }
            // Pointer or function-pointer dereference `*expr` (`*fp` / `**fp` is a C99 no-op on FnPtr!)
            Tok::Star => {
                *pos += 1;
                let ptr_ty = self.compile_unary(pos, limit, fctx)?;
                match ptr_ty {
                    CType::FnPtr { .. } => Ok(ptr_ty),
                    CType::Ptr(inner) => Ok(self.emit_load_from_addr(0, 0, &inner)),
                    _ => Err("Dereferencing non-pointer expression".to_string()),
                }
            }
            // Prefix `++lval` / `--lval`
            Tok::PlusPlus | Tok::MinusMinus => {
                let is_inc = self.toks[*pos] == Tok::PlusPlus;
                *pos += 1;
                let target_end = self.find_unary_operand_end(*pos, limit);
                let lloc = self.compile_lvalue(pos, target_end, fctx)?;
                let LValLoc::MemoryAddr(lty) = lloc else {
                    return Err("Prefix ++/-- on ObjC property unsupported".to_string());
                };
                self.ir.push([OP_ORR_X, pack_regs(10, 31, 0, 0), 0, 0]); // x10 = addr
                let _ = self.emit_load_from_addr(0, 10, &lty);
                let step = match &lty {
                    CType::Ptr(e) => e.size_of(&self.tenv.structs).max(1) as i64,
                    _ => 1,
                };
                self.emit_imm64(9, step);
                let op = if is_inc { OP_ADD_X } else { OP_SUB_X };
                self.ir.push([op, pack_regs(0, 0, 9, 0), 0, 0]);
                self.emit_store_to_addr(0, 10, &lty);
                Ok(lty)
            }
            // `sizeof(Type)` or `sizeof(expr)` or `sizeof expr`!
            Tok::Ident(kw) if kw == "sizeof" => {
                *pos += 1;
                let sz = if self.toks.get(*pos) == Some(&Tok::LParen) {
                    let rp = self.pair_match[*pos];
                    let mut inner = *pos + 1;
                    let computed = if self.tenv.is_type_start(self.toks, inner) {
                        let (_, ty) =
                            parse_base_type_and_ptrs(self.toks, self.pair_match, &mut inner, rp, &self.tenv)?;
                        ty.size_of(&self.tenv.structs)
                    } else {
                        // Dry-run compile inside discarded IR snapshot to obtain exact `CType` without side effects!
                        let ir_snap = self.ir.len();
                        let rel_snap = self.text_relocs.len();
                        let sp_snap = fctx.next_sp_off;
                        let expr_ty = self.infer_sizeof_expr_type(&mut inner, rp, fctx)?;
                        self.ir.truncate(ir_snap);
                        self.text_relocs.truncate(rel_snap);
                        fctx.next_sp_off = sp_snap;
                        expr_ty.size_of(&self.tenv.structs)
                    };
                    *pos = rp + 1;
                    computed
                } else {
                    let op_end = self.find_unary_operand_end(*pos, limit);
                    let ir_snap = self.ir.len();
                    let rel_snap = self.text_relocs.len();
                    let sp_snap = fctx.next_sp_off;
                    let expr_ty = self.infer_sizeof_expr_type(pos, op_end, fctx)?;
                    self.ir.truncate(ir_snap);
                    self.text_relocs.truncate(rel_snap);
                    fctx.next_sp_off = sp_snap;
                    expr_ty.size_of(&self.tenv.structs)
                };
                self.emit_imm64(0, sz as i64);
                Ok(CType::u64())
            }
            // C99 Compound Literal `(Type){ ... }` vs C-style cast `(Type)expr` vs parenthesized `(expr)`
            Tok::LParen => {
                let rp = self.pair_match[*pos];
                if rp + 1 < limit && self.toks.get(rp + 1) == Some(&Tok::LBrace) {
                    if let Some(comp_ty) = self.try_compile_compound_literal_addr(pos, limit, fctx)? {
                        // Allow trailing `.field` or `[idx]` on compound literal rvalue!
                        let mut cur_ty = self.emit_load_from_addr(0, 0, &comp_ty);
                        while *pos < limit {
                            if self.toks[*pos] == Tok::Dot {
                                let Some(Tok::Ident(fname)) = self.toks.get(*pos + 1).cloned() else {
                                    return Err("Expected field name after '.' on compound literal".to_string());
                                };
                                *pos += 2;
                                let CType::Struct(sname) = &cur_ty else {
                                    return Err("Member '.' on non-struct compound literal".to_string());
                                };
                                let Some(sdef) = self.tenv.structs.get(sname) else {
                                    return Err(format!("Unknown struct `{sname}`"));
                                };
                                let Some(fd) = sdef.find_field(&fname) else {
                                    return Err(format!("No field `.{fname}` on `struct {sname}`"));
                                };
                                let f_off = fd.offset;
                                let f_ty = fd.ty.clone();
                                self.emit_add_offset_to_reg(0, 0, f_off);
                                cur_ty = self.emit_load_from_addr(0, 0, &f_ty);
                            } else {
                                break;
                            }
                        }
                        return Ok(cur_ty);
                    }
                }
                if self.tenv.is_type_start(self.toks, *pos + 1) {
                    let mut tp = *pos + 1;
                    let mut tmp_env = self.tenv.clone();
                    if let Ok((_, _, bty)) =
                        parse_base_type(self.toks, self.pair_match, &mut tp, rp, &mut tmp_env)
                    {
                        if let Ok((None, cast_ty, false)) = parse_c99_declarator(
                            bty,
                            self.toks,
                            self.pair_match,
                            &mut tp,
                            rp,
                            &mut tmp_env,
                        ) {
                            if tp == rp {
                                *pos = rp + 1;
                                let inner_ty = self.compile_unary(pos, limit, fctx)?;
                                self.emit_coerce_reg(0, &inner_ty, &cast_ty);
                                return Ok(cast_ty);
                            }
                        }
                    }
                }
                self.compile_postfix(pos, limit, fctx)
            }
            _ => self.compile_postfix(pos, limit, fctx),
        }
    }

    fn infer_sizeof_expr_type(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        // Note: in C99 `sizeof(arr)` does NOT decay `Array(T, N)` to `Ptr(T)`!
        if *pos + 1 == limit {
            if let Tok::Ident(vname) = &self.toks[*pos] {
                if let Some(lv) = fctx.lookup_local(vname) {
                    *pos += 1;
                    return Ok(lv.ty);
                }
                if let Some(gi) = fctx.lookup_local_static(vname) {
                    *pos += 1;
                    return Ok(self.globals[gi].ty.clone());
                }
                if let Some(&gi) = self.global_name_map.get(vname) {
                    *pos += 1;
                    return Ok(self.globals[gi].ty.clone());
                }
                if let Some(ety) = self.extern_global_types_lookup(vname) {
                    *pos += 1;
                    return Ok(ety);
                }
            } else if let Tok::Str(sb) = &self.toks[*pos] {
                let len = sb.len() + 1;
                *pos += 1;
                return Ok(CType::Array(Box::new(CType::i8()), len));
            }
        }
        let mut ltry = *pos;
        if let Ok(LValLoc::MemoryAddr(lty)) = self.compile_lvalue(&mut ltry, limit, fctx) {
            if ltry == limit {
                *pos = ltry;
                return Ok(lty);
            }
        }
        self.compile_expr(pos, limit, fctx)
    }

    fn try_compile_compound_literal_addr(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<Option<CType>, String> {
        if self.toks.get(*pos) != Some(&Tok::LParen) {
            return Ok(None);
        }
        let rp = self.pair_match[*pos];
        if rp + 1 >= limit || self.toks.get(rp + 1) != Some(&Tok::LBrace) {
            return Ok(None);
        }
        if !self.tenv.is_type_start(self.toks, *pos + 1) {
            return Ok(None);
        }
        let mut tp = *pos + 1;
        let mut tmp_env = self.tenv.clone();
        let Ok((_, _, base_ty)) =
            parse_base_type(self.toks, self.pair_match, &mut tp, rp, &mut tmp_env)
        else {
            return Ok(None);
        };
        let Ok((None, mut comp_ty, unsized_arr)) = parse_c99_declarator(
            base_ty,
            self.toks,
            self.pair_match,
            &mut tp,
            rp,
            &mut tmp_env,
        ) else {
            return Ok(None);
        };
        if tp != rp {
            return Ok(None);
        }
        let lb = rp + 1;
        let cb = self.pair_match[lb];
        if cb >= limit {
            return Err("Compound literal closing '}' exceeds expression boundary".to_string());
        }
        if unsized_arr {
            let mut cur_i = 0usize;
            let mut cnt = 0usize;
            let mut ip = lb + 1;
            while ip < cb {
                if self.toks[ip] == Tok::Comma {
                    ip += 1;
                    continue;
                }
                if self.toks[ip] == Tok::LBracket {
                    let rb = self.pair_match[ip];
                    if self.toks.get(rb + 1) == Some(&Tok::Assign) {
                        let mut cpos = ip + 1;
                        if let Ok(di) = eval_const_expr(self.toks, self.pair_match, &mut cpos, rb, &self.tenv) {
                            if di >= 0 {
                                cur_i = di as usize;
                            }
                        }
                        ip = rb + 2;
                    }
                }
                cur_i += 1;
                cnt = cnt.max(cur_i);
                ip = find_top_init_end(self.toks, self.pair_match, ip, cb);
                if self.toks.get(ip) == Some(&Tok::Comma) {
                    ip += 1;
                }
            }
            comp_ty = CType::Array(Box::new(comp_ty), cnt.max(1));
        }
        let v_size = comp_ty.size_of(&self.tenv.structs).max(8);
        let v_align = comp_ty.align_of(&self.tenv.structs).clamp(1, 8);
        let sp_off = fctx.alloc_bytes(v_size as u32, v_align as u32)?;
        if matches!(comp_ty, CType::Array(_, _) | CType::Struct(_)) {
            let actual_sz = comp_ty.size_of(&self.tenv.structs);
            self.emit_sp_addr(13, sp_off);
            self.emit_zero_mem_at_x13(actual_sz);
        }
        let mut init_pos = lb;
        self.compile_local_initializer(&comp_ty, sp_off, &mut init_pos, cb + 1, fctx)?;
        *pos = cb + 1;
        self.emit_sp_addr(0, sp_off);
        Ok(Some(comp_ty))
    }

    fn find_unary_operand_end(&self, mut p: usize, limit: usize) -> usize {
        if p < limit && matches!(self.toks[p], Tok::Star | Tok::Amp | Tok::PlusPlus | Tok::MinusMinus) {
            p += 1;
        }
        if p < limit {
            match &self.toks[p] {
                Tok::LParen => {
                    let rp = self.pair_match[p];
                    p = rp + 1;
                    if p < limit && self.toks[p] == Tok::LBrace {
                        p = self.pair_match[p] + 1;
                    }
                }
                Tok::LBracket => p = self.pair_match[p] + 1,
                _ => p += 1,
            }
        }
        while p < limit {
            match &self.toks[p] {
                Tok::LParen | Tok::LBracket => p = self.pair_match[p] + 1,
                Tok::Dot | Tok::Arrow => p = (p + 2).min(limit),
                _ => break,
            }
        }
        p
    }

    fn compile_postfix(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        // Check if this postfix expression is an Lvalue navigation (`arr[i]`, `s.field`, `p->field`, `lval++`, `lval--`)!
        // Try lvalue first whenever a simple variable/ivar/global is followed by `[`, `.`, `->`, `++`, `--`!
        let start = *pos;
        let can_try_lval = match self.toks.get(start) {
            Some(Tok::Ident(nm)) => {
                self.toks.get(start + 1) != Some(&Tok::LParen) && !self.tenv.enums.contains_key(nm)
            }
            Some(Tok::LParen) => !self.tenv.is_type_start(self.toks, start + 1),
            _ => false,
        };
        let mut initial_ty: Option<CType> = None;
        if can_try_lval {
            let op_end = self.find_unary_operand_end(start, limit);
            if op_end > start + 1 || matches!(self.toks.get(op_end), Some(Tok::PlusPlus | Tok::MinusMinus)) {
                let ir_snap = self.ir.len();
                let rel_snap = self.text_relocs.len();
                let sp_snap = fctx.next_sp_off;
                let mut lpos = start;
                if let Ok(lloc) = self.compile_lvalue(&mut lpos, op_end, fctx) {
                    if lpos == op_end {
                        *pos = lpos;
                        if *pos < limit && matches!(self.toks[*pos], Tok::PlusPlus | Tok::MinusMinus) {
                            let is_inc = self.toks[*pos] == Tok::PlusPlus;
                            *pos += 1;
                            let LValLoc::MemoryAddr(lty) = lloc else {
                                return Err("Postfix ++/-- on ObjC property unsupported".to_string());
                            };
                            self.ir.push([OP_ORR_X, pack_regs(10, 31, 0, 0), 0, 0]);
                            let val_ty = self.emit_load_from_addr(0, 10, &lty);
                            let step = match &lty {
                                CType::Ptr(e) => e.size_of(&self.tenv.structs).max(1) as i64,
                                _ => 1,
                            };
                            self.emit_imm64(9, step);
                            let op = if is_inc { OP_ADD_X } else { OP_SUB_X };
                            self.ir.push([op, pack_regs(11, 0, 9, 0), 0, 0]);
                            self.emit_store_to_addr(11, 10, &lty);
                            initial_ty = Some(val_ty);
                        } else {
                            initial_ty = Some(match lloc {
                                LValLoc::MemoryAddr(lty) => self.emit_load_from_addr(0, 0, &lty),
                                LValLoc::ObjcProp {
                                    recv_slot,
                                    getter_sel,
                                    ty,
                                    ..
                                } => {
                                    let gsel_idx = self.intern_selector(&getter_sel);
                                    self.emit_load_selref(1, gsel_idx);
                                    self.ir.push([
                                        OP_LDR_SP_UOFF,
                                        pack_regs(0, 0, 0, 0),
                                        recv_slot,
                                        0,
                                    ]);
                                    fctx.free_temp_slot();
                                    self.emit_bl("_objc_msgSend");
                                    if ty == CType::f64() {
                                        self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                                    } else if ty == CType::f32() {
                                        self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
                                        self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                                    }
                                    ty
                                }
                            });
                        }
                    } else {
                        self.ir.truncate(ir_snap);
                        self.text_relocs.truncate(rel_snap);
                        fctx.next_sp_off = sp_snap;
                    }
                } else {
                    self.ir.truncate(ir_snap);
                    self.text_relocs.truncate(rel_snap);
                    fctx.next_sp_off = sp_snap;
                }
            }
        }

        let mut ty = match initial_ty {
            Some(t) => t,
            None => self.compile_primary(pos, limit, fctx)?,
        };
        while *pos < limit {
            match &self.toks[*pos] {
                // Universal Indirect Function-Pointer Call `<expr>(arg0, arg1, ...)` (`BLR X16`)!
                Tok::LParen => {
                    let rp = self.pair_match[*pos];
                    let (ret_ty, param_tys, is_var) = match &ty {
                        CType::FnPtr {
                            ret,
                            params,
                            is_variadic,
                        } => ((**ret).clone(), params.clone(), *is_variadic),
                        CType::Ptr(inner) => match &**inner {
                            CType::FnPtr {
                                ret,
                                params,
                                is_variadic,
                            } => ((**ret).clone(), params.clone(), *is_variadic),
                            other => (other.clone(), Vec::new(), false),
                        },
                        _ => {
                            return Err(
                                "Called object in postfix `(...)` is not a function or function pointer"
                                    .to_string(),
                            )
                        }
                    };
                    // Spill target function pointer in `x0` BEFORE evaluating arguments!
                    let fp_slot = fctx.alloc_temp_slot()?;
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), fp_slot, 0]);
                    let mut arg_ranges = Vec::new();
                    let mut cur_s = *pos + 1;
                    let mut scan = cur_s;
                    while scan < rp {
                        match &self.toks[scan] {
                            Tok::LParen | Tok::LBracket | Tok::LBrace => {
                                scan = self.pair_match[scan] + 1;
                            }
                            Tok::Comma => {
                                arg_ranges.push((cur_s, scan));
                                cur_s = scan + 1;
                                scan = cur_s;
                            }
                            _ => scan += 1,
                        }
                    }
                    if cur_s < rp {
                        arg_ranges.push((cur_s, rp));
                    }
                    ty = self.emit_unified_call(
                        None,
                        Some(fp_slot),
                        &ret_ty,
                        &param_tys,
                        is_var,
                        &arg_ranges,
                        fctx,
                    )?;
                    fctx.free_temp_slot();
                    *pos = rp + 1;
                }
                Tok::LBracket => {
                    let rb = self.pair_match[*pos];
                    let CType::Ptr(elem) = ty else {
                        return Err("Subscript on non-pointer rvalue".to_string());
                    };
                    let tmp = fctx.alloc_temp_slot()?;
                    self.ir.push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp, 0]);
                    let mut ipos = *pos + 1;
                    let _ = self.compile_expr(&mut ipos, rb, fctx)?;
                    let esz = elem.size_of(&self.tenv.structs).max(1);
                    if esz > 1 {
                        self.emit_imm64(10, esz as i64);
                        self.ir.push([OP_MUL_X, pack_regs(0, 0, 10, 0), 0, 0]);
                    }
                    self.ir.push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), tmp, 0]);
                    fctx.free_temp_slot();
                    self.ir.push([OP_ADD_X, pack_regs(0, 9, 0, 0), 0, 0]);
                    ty = self.emit_load_from_addr(0, 0, &elem);
                    *pos = rb + 1;
                }
                Tok::Dot => {
                    let Some(Tok::Ident(fname)) = self.toks.get(*pos + 1).cloned() else {
                        return Err("Expected identifier after '.'".to_string());
                    };
                    *pos += 2;
                    if let CType::ObjcId(cls_hint) = &ty {
                        // `[expr].prop` getter on rvalue Objective-C object!
                        let slot = fctx.alloc_temp_slot()?;
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), slot, 0]);
                        let (gsel, pty) = if let Some(p) =
                            self.tenv.resolve_objc_prop(cls_hint.as_deref(), &fname)
                        {
                            (p.getter_sel.clone(), p.ty.clone())
                        } else {
                            (fname, CType::i64())
                        };
                        let sidx = self.intern_selector(&gsel);
                        self.emit_load_selref(1, sidx);
                        self.ir
                            .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), slot, 0]);
                        fctx.free_temp_slot();
                        self.emit_bl("_objc_msgSend");
                        if pty == CType::f64() {
                            self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                        } else if pty == CType::f32() {
                            self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
                            self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                        }
                        ty = pty;
                    } else if let CType::Struct(sname) = &ty {
                        // `x0` holds address of struct rvalue buffer!
                        let Some(sdef) = self.tenv.structs.get(sname) else {
                            return Err(format!("Unknown struct `{sname}`"));
                        };
                        let Some(fd) = sdef.find_field(&fname) else {
                            return Err(format!("No field `.{fname}` on `struct {sname}`"));
                        };
                        let f_off = fd.offset;
                        let f_ty = fd.ty.clone();
                        self.emit_add_offset_to_reg(0, 0, f_off);
                        ty = self.emit_load_from_addr(0, 0, &f_ty);
                    } else {
                        return Err("Member '.' on non-lvalue non-object".to_string());
                    }
                }
                Tok::Arrow => {
                    let Some(Tok::Ident(fname)) = self.toks.get(*pos + 1).cloned() else {
                        return Err("Expected identifier after '->'".to_string());
                    };
                    *pos += 2;
                    let CType::Ptr(inner) = &ty else {
                        return Err("Member '->' on non-pointer rvalue".to_string());
                    };
                    let CType::Struct(sname) = &**inner else {
                        return Err("Member '->' on pointer to non-struct".to_string());
                    };
                    let Some(sdef) = self.tenv.structs.get(sname) else {
                        return Err(format!("Unknown struct `{sname}`"));
                    };
                    let Some(fd) = sdef.find_field(&fname) else {
                        return Err(format!("No field `->{fname}` on `struct {sname}`"));
                    };
                    let f_off = fd.offset;
                    let f_ty = fd.ty.clone();
                    self.emit_add_offset_to_reg(0, 0, f_off);
                    ty = self.emit_load_from_addr(0, 0, &f_ty);
                }
                _ => break,
            }
        }
        Ok(ty)
    }

    fn compile_primary(
        &mut self,
        pos: &mut usize,
        limit: usize,
        fctx: &mut FuncCompileCtx,
    ) -> Result<CType, String> {
        if *pos >= limit {
            return Err("Unexpected end of primary expression".to_string());
        }
        match self.toks[*pos].clone() {
            Tok::Int { val, unsigned } => {
                *pos += 1;
                self.emit_imm64(0, val);
                Ok(if unsigned { CType::u64() } else { CType::i64() })
            }
            Tok::Float { bits_f64, is_f32 } => {
                *pos += 1;
                self.emit_imm64(0, bits_f64 as i64);
                Ok(if is_f32 { CType::f32() } else { CType::f64() })
            }
            Tok::Str(bytes) => {
                *pos += 1;
                let idx = self.intern_cstring(&bytes);
                self.emit_load_cstring_addr(0, idx);
                Ok(CType::char_ptr())
            }
            Tok::ObjcStr(bytes) => {
                *pos += 1;
                let cls_cstr = self.intern_cstring(b"NSString");
                self.emit_load_cstring_addr(0, cls_cstr);
                self.emit_bl("_objc_getClass");
                let tmp_cls = fctx.alloc_temp_slot()?;
                self.ir
                    .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp_cls, 0]);
                let str_cstr = self.intern_cstring(&bytes);
                self.emit_load_cstring_addr(2, str_cstr);
                let sel_idx = self.intern_selector("stringWithUTF8String:");
                self.emit_load_selref(1, sel_idx);
                self.ir
                    .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), tmp_cls, 0]);
                fctx.free_temp_slot();
                self.emit_bl("_objc_msgSend");
                Ok(CType::ObjcId(Some("NSString".to_string())))
            }
            Tok::AtIdent(kw) if kw == "selector" => {
                *pos += 1;
                if self.toks.get(*pos) != Some(&Tok::LParen) {
                    return Err("Expected '(' after @selector".to_string());
                }
                let rp = self.pair_match[*pos];
                let mut sel = String::new();
                for t in &self.toks[*pos + 1..rp] {
                    match t {
                        Tok::Ident(s) => sel.push_str(s),
                        Tok::Colon => sel.push(':'),
                        _ => {}
                    }
                }
                *pos = rp + 1;
                let sel_idx = self.intern_selector(&sel);
                self.emit_load_selref(0, sel_idx);
                Ok(CType::ObjcId(None))
            }
            Tok::LParen => {
                let rp = self.pair_match[*pos];
                let mut inner = *pos + 1;
                let ty = self.compile_expr(&mut inner, rp, fctx)?;
                *pos = rp + 1;
                Ok(ty)
            }
            // Objective-C message send `[Receiver/Class/super sel:arg1 part2:arg2]`!
            Tok::LBracket => {
                let rb = self.pair_match[*pos];
                let mut mpos = *pos + 1;
                if mpos >= rb {
                    return Err("Empty Objective-C `[ ... ]` message".to_string());
                }

                let mut is_super = false;
                let mut ret_cls_hint: Option<String> = None;
                let recv_slot = fctx.alloc_temp_slot()?;

                if let Tok::Ident(first_name) = &self.toks[mpos] {
                    if first_name == "super" && self.toks.get(mpos + 1) != Some(&Tok::LParen) {
                        is_super = true;
                        let self_var = fctx
                            .lookup_local("self")
                            .ok_or_else(|| "`[super ...]` outside ObjC method".to_string())?;
                        self.ir
                            .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), self_var.sp_offset, 0]);
                        ret_cls_hint = fctx.objc_class_ctx.clone();
                        mpos += 1;
                    } else if !fctx.has_local(first_name)
                        && !self.global_name_map.contains_key(first_name)
                        && first_name
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_uppercase())
                        && self.toks.get(mpos + 1) != Some(&Tok::LParen)
                    {
                        ret_cls_hint = Some(first_name.clone());
                        let cls_idx = self.intern_cstring(first_name.as_bytes());
                        self.emit_load_cstring_addr(0, cls_idx);
                        self.emit_bl("_objc_getClass");
                        mpos += 1;
                    } else {
                        let rty = self.compile_postfix(&mut mpos, rb, fctx)?;
                        if let CType::ObjcId(h) = rty {
                            ret_cls_hint = h;
                        }
                    }
                } else {
                    let rty = self.compile_postfix(&mut mpos, rb, fctx)?;
                    if let CType::ObjcId(h) = rty {
                        ret_cls_hint = h;
                    }
                }
                self.ir
                    .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), recv_slot, 0]);

                let mut sel_str = String::new();
                let mut arg_slots: Vec<(u32, CType)> = Vec::new();
                while mpos < rb {
                    let Some(Tok::Ident(part)) = self.toks.get(mpos).cloned() else {
                        return Err("Expected selector identifier in Objective-C message".to_string());
                    };
                    mpos += 1;
                    sel_str.push_str(&part);
                    if self.toks.get(mpos) == Some(&Tok::Colon) {
                        sel_str.push(':');
                        mpos += 1;
                        let arg_end = self.find_objc_arg_end(mpos, rb);
                        let aty = self.compile_assign(&mut mpos, arg_end, fctx)?;
                        let aslot = fctx.alloc_temp_slot()?;
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), aslot, 0]);
                        arg_slots.push((aslot, aty));
                    } else {
                        break;
                    }
                }
                if arg_slots.len() > 6 {
                    return Err("ObjC message send with > 6 arguments routed to Clang lane".to_string());
                }

                let sel_idx = self.intern_selector(&sel_str);
                let mut gpr_arg: u32 = 2; // x0 = self/super, x1 = _cmd
                let mut fpr_arg: u32 = 0;
                for (aslot, aty) in &arg_slots {
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), *aslot, 0]);
                    if *aty == CType::f64() {
                        self.ir.push([OP_FMOV_D_X, pack_regs(fpr_arg, 9, 0, 0), 0, 0]);
                        fpr_arg += 1;
                    } else if *aty == CType::f32() {
                        self.ir.push([OP_FMOV_D_X, pack_regs(fpr_arg, 9, 0, 0), 0, 0]);
                        self.ir
                            .push([OP_FCVT_S_D, pack_regs(fpr_arg, fpr_arg, 0, 0), 0, 0]);
                        fpr_arg += 1;
                    } else {
                        self.ir.push([OP_ORR_X, pack_regs(gpr_arg, 31, 9, 0), 0, 0]);
                        gpr_arg += 1;
                    }
                }

                if is_super {
                    let cls_name = fctx
                        .objc_class_ctx
                        .clone()
                        .ok_or_else(|| "`[super ...]` requires ObjC instance method context".to_string())?;
                    let sup_slot = fctx.alloc_bytes(16, 8)?;
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), recv_slot, 0]);
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), sup_slot, 0]);
                    let sref_idx = self.intern_superref(&cls_name);
                    self.emit_load_superref_class(9, sref_idx);
                    self.ir
                        .push([OP_STR_SP_UOFF, pack_regs(9, 0, 0, 0), sup_slot + 8, 0]);
                    self.emit_load_selref(1, sel_idx);
                    self.emit_sp_addr(0, sup_slot);
                    self.emit_bl("_objc_msgSendSuper2");
                } else {
                    self.emit_load_selref(1, sel_idx);
                    self.ir
                        .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), recv_slot, 0]);
                    self.emit_bl("_objc_msgSend");
                }

                for _ in 0..=arg_slots.len() {
                    fctx.free_temp_slot();
                }
                *pos = rb + 1;

                // Infer return type from known `@implementation` method table if matched!
                if let Some(cn) = &ret_cls_hint {
                    if let Some(cs) = self.tenv.objc_classes.get(cn) {
                        if let Some(ms) = cs.methods.iter().find(|m| m.selector == sel_str) {
                            if ms.ret_ty == CType::f64() {
                                self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                            } else if ms.ret_ty == CType::f32() {
                                self.ir.push([OP_FCVT_D_S, pack_regs(0, 0, 0, 0), 0, 0]);
                                self.ir.push([OP_FMOV_X_D, pack_regs(0, 0, 0, 0), 0, 0]);
                            }
                            return Ok(ms.ret_ty.clone());
                        }
                    }
                }
                Ok(CType::ObjcId(ret_cls_hint))
            }
            Tok::Ident(name) => {
                *pos += 1;
                // Function / Builtin / Function-Pointer Variable Call `name(arg0, ...)`
                if *pos < limit && self.toks[*pos] == Tok::LParen {
                    let rp = self.pair_match[*pos];
                    let mut arg_ranges = Vec::new();
                    let mut cur_s = *pos + 1;
                    let mut scan = cur_s;
                    while scan < rp {
                        match &self.toks[scan] {
                            Tok::LParen | Tok::LBracket | Tok::LBrace => {
                                scan = self.pair_match[scan] + 1;
                            }
                            Tok::Comma => {
                                arg_ranges.push((cur_s, scan));
                                cur_s = scan + 1;
                                scan = cur_s;
                            }
                            _ => scan += 1,
                        }
                    }
                    if cur_s < rp {
                        arg_ranges.push((cur_s, rp));
                    }

                    // 1) Apple Darwin `arm64` `<stdarg.h>` & Clang builtins!
                    match name.as_str() {
                        "va_start" | "__builtin_va_start" => {
                            if arg_ranges.is_empty() {
                                return Err("va_start requires (ap, last_param)".to_string());
                            }
                            let (a0, b0) = arg_ranges[0];
                            let mut lp = a0;
                            let LValLoc::MemoryAddr(_) = self.compile_lvalue(&mut lp, b0, fctx)? else {
                                return Err("va_start first argument must be va_list lvalue".to_string());
                            };
                            // `x0` holds `&ap`; set `*(&ap) = x29 + 16 + fixed_incoming_stack_bytes`!
                            self.ir.push([
                                OP_ADD_X_IMM12,
                                pack_regs(9, 29, 0, 0),
                                16 + fctx.fixed_incoming_stack_bytes,
                                0,
                            ]);
                            self.ir.push([OP_STR_X_MEM, pack_regs(9, 0, 0, 0), 0, 0]);
                            *pos = rp + 1;
                            return Ok(CType::Void);
                        }
                        "va_end" | "__builtin_va_end" | "__ac_va_end" => {
                            *pos = rp + 1;
                            return Ok(CType::Void);
                        }
                        "va_copy" | "__builtin_va_copy" => {
                            if arg_ranges.len() != 2 {
                                return Err("va_copy requires (dst, src)".to_string());
                            }
                            let mut lp0 = arg_ranges[0].0;
                            let LValLoc::MemoryAddr(_) =
                                self.compile_lvalue(&mut lp0, arg_ranges[0].1, fctx)?
                            else {
                                return Err("va_copy dst must be lvalue".to_string());
                            };
                            let dst_sl = fctx.alloc_temp_slot()?;
                            self.ir
                                .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), dst_sl, 0]);
                            let mut lp1 = arg_ranges[1].0;
                            let _ = self.compile_assign(&mut lp1, arg_ranges[1].1, fctx)?;
                            self.ir
                                .push([OP_LDR_SP_UOFF, pack_regs(9, 0, 0, 0), dst_sl, 0]);
                            fctx.free_temp_slot();
                            self.ir.push([OP_STR_X_MEM, pack_regs(0, 9, 0, 0), 0, 0]);
                            *pos = rp + 1;
                            return Ok(CType::Void);
                        }
                        "va_arg" | "__builtin_va_arg" => {
                            if arg_ranges.len() != 2 {
                                return Err("va_arg requires (ap, Type)".to_string());
                            }
                            let mut lp0 = arg_ranges[0].0;
                            let LValLoc::MemoryAddr(_) =
                                self.compile_lvalue(&mut lp0, arg_ranges[0].1, fctx)?
                            else {
                                return Err("va_arg first arg must be va_list lvalue".to_string());
                            };
                            let mut tp = arg_ranges[1].0;
                            let (_, vty) = parse_base_type_and_ptrs(
                                self.toks,
                                self.pair_match,
                                &mut tp,
                                arg_ranges[1].1,
                                &self.tenv,
                            )?;
                            let slot_step =
                                align_up(vty.size_of(&self.tenv.structs).max(8), 8) as u32;
                            // `x0` = `&ap`; `x9` = `ap` (current stack arg address); `ap = x9 + slot_step`; load `[x9]`!
                            self.ir.push([OP_LDR_X_MEM, pack_regs(9, 0, 0, 0), 0, 0]);
                            self.ir.push([
                                OP_ADD_X_IMM12,
                                pack_regs(10, 9, 0, 0),
                                slot_step,
                                0,
                            ]);
                            self.ir.push([OP_STR_X_MEM, pack_regs(10, 0, 0, 0), 0, 0]);
                            let out_ty = self.emit_load_from_addr(0, 9, &vty);
                            *pos = rp + 1;
                            return Ok(out_ty);
                        }
                        "__builtin_expect" if !arg_ranges.is_empty() => {
                            let mut ap = arg_ranges[0].0;
                            let ety = self.compile_assign(&mut ap, arg_ranges[0].1, fctx)?;
                            *pos = rp + 1;
                            return Ok(ety);
                        }
                        _ => {}
                    }

                    // 2) Check if `name` is a local / hoisted-static / global / extern function-pointer variable!
                    let var_fp_ty: Option<CType> = if let Some(lvar) = fctx.lookup_local(&name) {
                        if matches!(lvar.ty, CType::FnPtr { .. } | CType::Ptr(_)) {
                            self.ir
                                .push([OP_LDR_SP_UOFF, pack_regs(0, 0, 0, 0), lvar.sp_offset, 0]);
                            Some(lvar.ty)
                        } else {
                            None
                        }
                    } else if let Some(gi) = fctx.lookup_local_static(&name) {
                        let gty = self.globals[gi].ty.clone();
                        if matches!(gty, CType::FnPtr { .. } | CType::Ptr(_)) {
                            self.emit_load_global_addr(0, gi);
                            self.ir.push([OP_LDR_X_MEM, pack_regs(0, 0, 0, 0), 0, 0]);
                            Some(gty)
                        } else {
                            None
                        }
                    } else if let Some(&gi) = self.global_name_map.get(&name) {
                        let gty = self.globals[gi].ty.clone();
                        if matches!(gty, CType::FnPtr { .. } | CType::Ptr(_)) {
                            self.emit_load_global_addr(0, gi);
                            self.ir.push([OP_LDR_X_MEM, pack_regs(0, 0, 0, 0), 0, 0]);
                            Some(gty)
                        } else {
                            None
                        }
                    } else if let Some(ety) = self.extern_global_types_lookup(&name) {
                        if matches!(ety, CType::FnPtr { .. } | CType::Ptr(_)) {
                            self.emit_load_got_sym(0, &format!("_{name}"));
                            self.ir.push([OP_LDR_X_MEM, pack_regs(0, 0, 0, 0), 0, 0]);
                            Some(ety)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some(fpty) = var_fp_ty {
                        let (ret_ty, param_tys, is_var) = match fpty {
                            CType::FnPtr {
                                ret,
                                params,
                                is_variadic,
                            } => (*ret, params, is_variadic),
                            CType::Ptr(inner) => match *inner {
                                CType::FnPtr {
                                    ret,
                                    params,
                                    is_variadic,
                                } => (*ret, params, is_variadic),
                                other => (other, Vec::new(), false),
                            },
                            _ => unreachable!(),
                        };
                        let fp_slot = fctx.alloc_temp_slot()?;
                        self.ir
                            .push([OP_STR_SP_UOFF, pack_regs(0, 0, 0, 0), fp_slot, 0]);
                        let res_ty = self.emit_unified_call(
                            None,
                            Some(fp_slot),
                            &ret_ty,
                            &param_tys,
                            is_var,
                            &arg_ranges,
                            fctx,
                        )?;
                        fctx.free_temp_slot();
                        *pos = rp + 1;
                        return Ok(res_ty);
                    }

                    // 3) Direct function call `BL _name`!
                    let (ret_ty, param_tys, is_var) =
                        if let Some(psig) = self.fn_protos.get(&name).cloned() {
                            (psig.ret_ty, psig.param_tys, psig.is_variadic)
                        } else {
                            (
                                self.func_ret_map
                                    .get(&name)
                                    .cloned()
                                    .unwrap_or_else(CType::i64),
                                Vec::new(),
                                false,
                            )
                        };
                    let res_ty = self.emit_unified_call(
                        Some(&format!("_{name}")),
                        None,
                        &ret_ty,
                        &param_tys,
                        is_var,
                        &arg_ranges,
                        fctx,
                    )?;
                    *pos = rp + 1;
                    return Ok(res_ty);
                }

                // Enum constant!
                if let Some(&ev) = self.tenv.enums.get(&name) {
                    self.emit_imm64(0, ev);
                    return Ok(CType::i32());
                }

                // Local variable
                if let Some(lvar) = fctx.lookup_local(&name) {
                    self.emit_sp_addr(0, lvar.sp_offset);
                    return Ok(self.emit_load_from_addr(0, 0, &lvar.ty));
                }

                // Hoisted function-local `static` variable
                if let Some(gi) = fctx.lookup_local_static(&name) {
                    let gty = self.globals[gi].ty.clone();
                    self.emit_load_global_addr(0, gi);
                    return Ok(self.emit_load_from_addr(0, 0, &gty));
                }

                // Objective-C implicit instance variable `_ivar`
                if let Some(cls) = fctx.objc_class_ctx.clone() {
                    if self
                        .tenv
                        .objc_classes
                        .get(&cls)
                        .is_some_and(|s| s.ivars.iter().any(|iv| iv.name == name))
                    {
                        let iv_ty = self.emit_ivar_addr_into_x0(&cls, &name, fctx)?;
                        return Ok(self.emit_load_from_addr(0, 0, &iv_ty));
                    }
                }

                // Global / static variable
                if let Some(&gi) = self.global_name_map.get(&name) {
                    let gty = self.globals[gi].ty.clone();
                    self.emit_load_global_addr(0, gi);
                    return Ok(self.emit_load_from_addr(0, 0, &gty));
                }

                // External GOT global variable (`extern const uint8_t gumbo_ascii_table[];`)
                if self.extern_globals.contains(&name) {
                    self.emit_load_got_sym(0, &format!("_{name}"));
                    let ety = self
                        .extern_global_types_lookup(&name)
                        .unwrap_or_else(CType::i64);
                    return Ok(self.emit_load_from_addr(0, 0, &ety));
                }

                // C99 predefined function-name string identifier (`__func__`, `__FUNCTION__`, `__PRETTY_FUNCTION__`)
                if matches!(name.as_str(), "__func__" | "__FUNCTION__" | "__PRETTY_FUNCTION__") {
                    let cs_idx = self.intern_cstring(fctx.fn_c_name.as_bytes());
                    self.emit_load_cstring_addr(0, cs_idx);
                    return Ok(CType::char_ptr());
                }

                // Bare function designator decay to function pointer (`fp = my_fn`, `register_cb(my_fn)`, `return my_fn;`)!
                if let Some(fp_ty) = self.try_load_function_address(&name) {
                    return Ok(fp_ty);
                }

                Err(format!(
                    "Unresolved identifier `{name}` (external symbol routed to Clang lane)"
                ))
            }
            other => Err(format!("Unexpected token in primary expression: {other:?}")),
        }
    }

    fn find_objc_arg_end(&self, mut p: usize, rb: usize) -> usize {
        while p < rb {
            match &self.toks[p] {
                Tok::LParen | Tok::LBracket | Tok::LBrace => p = self.pair_match[p] + 1,
                Tok::Ident(_) if self.toks.get(p + 1) == Some(&Tok::Colon) => return p,
                _ => p += 1,
            }
        }
        rb
    }
}

struct FuncCompileCtx {
    fn_c_name: String,
    ret_ty: CType,
    sret_ptr_slot: Option<u32>,
    fixed_incoming_stack_bytes: u32,
    outgoing_stack_reserve: u32,
    objc_class_ctx: Option<String>,
    next_sp_off: u32,
    max_sp_off: u32,
    scopes: Vec<HashMap<String, LocalVar>>,
    local_static_scopes: Vec<HashMap<String, usize>>,
    cf_stack: Vec<BreakContinueCtx>,
    epilogue_jumps: Vec<usize>,
    labels: HashMap<String, usize>,
    pending_gotos: Vec<(usize, String)>,
}

impl FuncCompileCtx {
    fn alloc_bytes(&mut self, bytes: u32, align: u32) -> Result<u32, String> {
        let al = align.max(8); // Keep `STR_SP_UOFF` / `LDR_SP_UOFF` 8-byte aligned!
        let aligned_off = (self.next_sp_off + al - 1) & !(al - 1);
        let padded_len = (bytes.max(8) + 7) & !7;
        if aligned_off + padded_len > self.max_sp_off {
            return Err("Function stack frame exceeds 32KB GPU fast-lane limit".to_string());
        }
        self.next_sp_off = aligned_off + padded_len;
        Ok(aligned_off)
    }

    fn alloc_temp_slot(&mut self) -> Result<u32, String> {
        self.alloc_bytes(8, 8)
    }

    fn free_temp_slot(&mut self) {
        if self.next_sp_off >= 8 {
            self.next_sp_off -= 8;
        }
    }

    fn lookup_local(&self, name: &str) -> Option<LocalVar> {
        for sc in self.scopes.iter().rev() {
            if let Some(v) = sc.get(name) {
                return Some(v.clone());
            }
        }
        None
    }

    fn lookup_local_static(&self, name: &str) -> Option<usize> {
        for sc in self.local_static_scopes.iter().rev() {
            if let Some(&gi) = sc.get(name) {
                return Some(gi);
            }
        }
        None
    }

    fn has_local(&self, name: &str) -> bool {
        self.lookup_local(name).is_some()
    }
}

// ============================================================================
// Stage 5: 64-Bit Apple Silicon `MH_OBJECT` Mach-O `.o` Serializer (with Full ObjC Metadata)
// ============================================================================

fn parse_platform_and_minos(platform: &str, deploy: &str) -> (u32, u32) {
    let pid = match platform.trim().to_ascii_lowercase().as_str() {
        "macos" | "macosx" => PLATFORM_MACOS,
        "ios" | "iphoneos" => PLATFORM_IOS,
        "iossimulator" | "iphonesimulator" | "ios-simulator" => PLATFORM_IOSSIMULATOR,
        "tvos" | "appletvos" => PLATFORM_TVOS,
        "tvossimulator" | "appletvsimulator" => PLATFORM_TVOSSIMULATOR,
        "watchos" => PLATFORM_WATCHOS,
        "watchossimulator" | "watchsimulator" => PLATFORM_WATCHOSSIMULATOR,
        "maccatalyst" | "catalyst" => PLATFORM_MACCATALYST,
        "xros" | "visionos" => PLATFORM_XROS,
        "xrossimulator" | "xrsimulator" | "visionossimulator" => PLATFORM_XROSSIMULATOR,
        _ => PLATFORM_MACOS,
    };
    let mut parts = deploy.split('.').map(|s| s.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(15).min(0xFFFF);
    let minor = parts.next().unwrap_or(0).min(0xFF);
    let patch = parts.next().unwrap_or(0).min(0xFF);
    (pid, (major << 16) | (minor << 8) | patch)
}

#[inline]
fn pad16(name: &str) -> [u8; 16] {
    let mut b = [0u8; 16];
    let raw = name.as_bytes();
    let n = raw.len().min(16);
    b[..n].copy_from_slice(&raw[..n]);
    b
}

#[inline]
fn align_up(v: usize, a: usize) -> usize {
    (v + a - 1) & !(a - 1)
}

#[inline]
fn pack_reloc(r_address: i32, sym_num: u32, pcrel: u32, length: u32, ext: u32, rtype: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&r_address.to_le_bytes());
    let w2 = (sym_num & 0x00FF_FFFF)
        | ((pcrel & 1) << 24)
        | ((length & 3) << 25)
        | ((ext & 1) << 27)
        | ((rtype & 0xF) << 28);
    out[4..8].copy_from_slice(&w2.to_le_bytes());
    out
}

fn serialize_arm64_macho_object(
    mc_words: &[u32],
    pmod: &ParsedModule,
    emitter: &mut ModuleEmitter<'_>,
    platform_id: u32,
    minos_packed: u32,
) -> (Vec<u8>, usize, usize) {
    // Pre-intern any CStrings referenced by global pointer initializers
    let mut global_cstr_relocs: Vec<(usize, usize)> = Vec::new(); // (byte_off_in_data, cstr_idx)
    let mut global_sym_relocs: Vec<(usize, String)> = Vec::new(); // (byte_off_in_data, sym_name)
    for gi in 0..emitter.globals.len() {
        let g_off = emitter.globals[gi].offset_in_data;
        let rels = emitter.globals[gi].ptr_relocs.clone();
        for (ro, rk) in rels {
            match rk {
                GlobalRelocKind::CString(sb) => {
                    let cs_idx = emitter.intern_cstring(&sb);
                    global_cstr_relocs.push((g_off + ro, cs_idx));
                }
                GlobalRelocKind::GlobalSym(sn) => {
                    global_sym_relocs.push((g_off + ro, sn));
                }
            }
        }
    }

    let mut text_bytes = Vec::with_capacity(mc_words.len() * 4);
    for &w in mc_words {
        text_bytes.extend_from_slice(&w.to_le_bytes());
    }

    // Collect implemented Objective-C classes (deterministic alphabetical order)
    let mut impl_classes: Vec<&ObjcClassSpec> = pmod
        .tenv
        .objc_classes
        .values()
        .filter(|c| c.has_implementation)
        .collect();
    impl_classes.sort_by(|a, b| a.name.cmp(&b.name));

    // Pre-intern method names & ivar names in `emitter.objc_selectors` (`__objc_methname`)
    for cls in &impl_classes {
        for m in &cls.methods {
            let _ = emitter.intern_selector(&m.selector);
        }
        for iv in &cls.ivars {
            let _ = emitter.intern_selector(&iv.name);
        }
    }

    let mut cstring_bytes = Vec::new();
    let mut cstring_offs = Vec::with_capacity(emitter.cstrings.len());
    for s in &emitter.cstrings {
        cstring_offs.push(cstring_bytes.len());
        cstring_bytes.extend_from_slice(s);
        cstring_bytes.push(0);
    }

    let has_objc = !emitter.objc_selectors.is_empty() || !impl_classes.is_empty();
    let mut methname_bytes = Vec::new();
    let mut methname_offs = Vec::with_capacity(emitter.objc_selectors.len());
    for sel in &emitter.objc_selectors {
        methname_offs.push(methname_bytes.len());
        methname_bytes.extend_from_slice(sel.as_bytes());
        methname_bytes.push(0);
    }
    let selrefs_bytes = vec![0u8; emitter.objc_selectors.len() * 8];

    // Build `__TEXT,__objc_classname`, `__TEXT,__objc_methtype`, `__DATA,__objc_ivar`,
    // `__DATA,__objc_const`, `__DATA,__objc_data`, `__DATA,__objc_superrefs`, `__DATA,__objc_classlist`!
    let mut classname_bytes = Vec::new();
    let mut classname_offs: HashMap<String, usize> = HashMap::new();
    let mut methtype_bytes = Vec::new();
    let mut methtype_map: HashMap<String, usize> = HashMap::new();
    let intern_methtype = |mt: &str, buf: &mut Vec<u8>, mp: &mut HashMap<String, usize>| -> usize {
        if let Some(&o) = mp.get(mt) {
            return o;
        }
        let idx = mp.len();
        mp.insert(mt.to_string(), idx);
        buf.extend_from_slice(mt.as_bytes());
        buf.push(0);
        idx
    };
    let mut methtype_offs = Vec::new();

    for cls in &impl_classes {
        classname_offs.insert(cls.name.clone(), classname_bytes.len());
        classname_bytes.extend_from_slice(cls.name.as_bytes());
        classname_bytes.push(0);
        for m in &cls.methods {
            let mt = build_objc_methtype(&m.ret_ty, &m.arg_tys);
            let _ = intern_methtype(&mt, &mut methtype_bytes, &mut methtype_map);
        }
        for iv in &cls.ivars {
            let it = iv.ty.objc_type_encoding();
            let _ = intern_methtype(it, &mut methtype_bytes, &mut methtype_map);
        }
    }
    // Reconstruct ordered `methtype_offs` matching `methtype_map` indices
    if !methtype_bytes.is_empty() {
        let mut pairs: Vec<(usize, String)> = methtype_map.iter().map(|(k, &v)| (v, k.clone())).collect();
        pairs.sort_by_key(|p| p.0);
        methtype_bytes.clear();
        for (_, s) in pairs {
            methtype_offs.push(methtype_bytes.len());
            methtype_bytes.extend_from_slice(s.as_bytes());
            methtype_bytes.push(0);
        }
    }

    let mut objc_ivar_bytes = Vec::new();
    let mut ivar_sym_offsets: Vec<(String, usize)> = Vec::new(); // (`_OBJC_IVAR_$_Cls.iv`, byte_off)
    for cls in &impl_classes {
        for iv in &cls.ivars {
            let bo = objc_ivar_bytes.len();
            objc_ivar_bytes.extend_from_slice(&(iv.offset as u32).to_le_bytes());
            ivar_sym_offsets.push((format!("_OBJC_IVAR_$_{}.{}", cls.name, iv.name), bo));
        }
    }

    // Build `__DATA,__objc_const`, `__DATA,__objc_data`, `__DATA,__objc_classlist`, `__DATA,__objc_superrefs`
    // Record symbolic pointer relocations inside each section as `(byte_offset_in_sect, target_sym_name)`!
    let mut objc_const_bytes: Vec<u8> = Vec::new();
    let mut objc_const_syms: Vec<(String, usize)> = Vec::new();
    let mut objc_const_ptr_relocs: Vec<(usize, String)> = Vec::new();

    let mut objc_data_bytes: Vec<u8> = Vec::new();
    let mut objc_data_ext_syms: Vec<(String, usize)> = Vec::new();
    let mut objc_data_ptr_relocs: Vec<(usize, String)> = Vec::new();

    let mut objc_classlist_bytes: Vec<u8> = Vec::new();
    let mut objc_classlist_relocs: Vec<(usize, String)> = Vec::new();

    let mut required_undef_syms: BTreeSet<String> = BTreeSet::new();

    for (c_idx, cls) in impl_classes.iter().enumerate() {
        let cname_sym = format!("l_objc_clsname_{c_idx}");
        let super_cls_sym = format!("_OBJC_CLASS_$_{}", cls.super_name);
        let super_meta_sym = format!("_OBJC_METACLASS_$_{}", cls.super_name);
        if !impl_classes.iter().any(|ic| ic.name == cls.super_name) {
            required_undef_syms.insert(super_cls_sym.clone());
            required_undef_syms.insert(super_meta_sym.clone());
        }
        required_undef_syms.insert("_OBJC_METACLASS_$_NSObject".to_string());
        required_undef_syms.insert("__objc_empty_cache".to_string());

        let class_methods: Vec<&ObjcMethodSummary> =
            cls.methods.iter().filter(|m| m.is_class_method).collect();
        let inst_methods: Vec<&ObjcMethodSummary> =
            cls.methods.iter().filter(|m| !m.is_class_method).collect();

        // Optional class method_list_t
        let mut class_mlist_sym: Option<String> = None;
        if !class_methods.is_empty() {
            while objc_const_bytes.len() % 8 != 0 {
                objc_const_bytes.push(0);
            }
            let sym = format!("l_objc_cmeths_{c_idx}");
            objc_const_syms.push((sym.clone(), objc_const_bytes.len()));
            objc_const_bytes.extend_from_slice(&24u32.to_le_bytes());
            objc_const_bytes.extend_from_slice(&(class_methods.len() as u32).to_le_bytes());
            for m in &class_methods {
                let sel_i = emitter.objc_sel_map[&m.selector];
                let mt_i = methtype_map[&build_objc_methtype(&m.ret_ty, &m.arg_tys)];
                let entry_off = objc_const_bytes.len();
                objc_const_bytes.extend_from_slice(&[0u8; 24]);
                objc_const_ptr_relocs.push((entry_off, format!("l_objc_meth_{sel_i}")));
                objc_const_ptr_relocs.push((entry_off + 8, format!("l_objc_mtype_{mt_i}")));
                objc_const_ptr_relocs.push((entry_off + 16, m.imp_sym.clone()));
            }
            class_mlist_sym = Some(sym);
        }

        // Metaclass RO (72 bytes)
        while objc_const_bytes.len() % 8 != 0 {
            objc_const_bytes.push(0);
        }
        let meta_ro_sym = format!("l_objc_metaro_{c_idx}");
        let meta_ro_off = objc_const_bytes.len();
        objc_const_syms.push((meta_ro_sym.clone(), meta_ro_off));
        objc_const_bytes.extend_from_slice(&1u32.to_le_bytes()); // RO_META = 1
        objc_const_bytes.extend_from_slice(&40u32.to_le_bytes());
        objc_const_bytes.extend_from_slice(&40u32.to_le_bytes());
        objc_const_bytes.extend_from_slice(&0u32.to_le_bytes());
        objc_const_bytes.extend_from_slice(&[0u8; 56]);
        objc_const_ptr_relocs.push((meta_ro_off + 24, cname_sym.clone()));
        if let Some(cml) = class_mlist_sym {
            objc_const_ptr_relocs.push((meta_ro_off + 32, cml));
        }

        // Optional instance method_list_t
        let mut inst_mlist_sym: Option<String> = None;
        if !inst_methods.is_empty() {
            while objc_const_bytes.len() % 8 != 0 {
                objc_const_bytes.push(0);
            }
            let sym = format!("l_objc_imeths_{c_idx}");
            objc_const_syms.push((sym.clone(), objc_const_bytes.len()));
            objc_const_bytes.extend_from_slice(&24u32.to_le_bytes());
            objc_const_bytes.extend_from_slice(&(inst_methods.len() as u32).to_le_bytes());
            for m in &inst_methods {
                let sel_i = emitter.objc_sel_map[&m.selector];
                let mt_i = methtype_map[&build_objc_methtype(&m.ret_ty, &m.arg_tys)];
                let entry_off = objc_const_bytes.len();
                objc_const_bytes.extend_from_slice(&[0u8; 24]);
                objc_const_ptr_relocs.push((entry_off, format!("l_objc_meth_{sel_i}")));
                objc_const_ptr_relocs.push((entry_off + 8, format!("l_objc_mtype_{mt_i}")));
                objc_const_ptr_relocs.push((entry_off + 16, m.imp_sym.clone()));
            }
            inst_mlist_sym = Some(sym);
        }

        // Optional ivar_list_t
        let mut ivar_list_sym: Option<String> = None;
        if !cls.ivars.is_empty() {
            while objc_const_bytes.len() % 8 != 0 {
                objc_const_bytes.push(0);
            }
            let sym = format!("l_objc_ivars_{c_idx}");
            objc_const_syms.push((sym.clone(), objc_const_bytes.len()));
            objc_const_bytes.extend_from_slice(&32u32.to_le_bytes());
            objc_const_bytes.extend_from_slice(&(cls.ivars.len() as u32).to_le_bytes());
            for iv in &cls.ivars {
                let iv_name_i = emitter.objc_sel_map[&iv.name];
                let iv_type_i = methtype_map[iv.ty.objc_type_encoding()];
                let entry_off = objc_const_bytes.len();
                objc_const_bytes.extend_from_slice(&[0u8; 24]);
                objc_const_bytes.extend_from_slice(&iv.align_log2.to_le_bytes());
                objc_const_bytes.extend_from_slice(&(iv.size as u32).to_le_bytes());
                objc_const_ptr_relocs
                    .push((entry_off, format!("_OBJC_IVAR_$_{}.{}", cls.name, iv.name)));
                objc_const_ptr_relocs.push((entry_off + 8, format!("l_objc_meth_{iv_name_i}")));
                objc_const_ptr_relocs.push((entry_off + 16, format!("l_objc_mtype_{iv_type_i}")));
            }
            ivar_list_sym = Some(sym);
        }

        // Instance Class RO (72 bytes)
        while objc_const_bytes.len() % 8 != 0 {
            objc_const_bytes.push(0);
        }
        let cls_ro_sym = format!("l_objc_clsro_{c_idx}");
        let cls_ro_off = objc_const_bytes.len();
        objc_const_syms.push((cls_ro_sym.clone(), cls_ro_off));
        objc_const_bytes.extend_from_slice(&0u32.to_le_bytes());
        objc_const_bytes.extend_from_slice(&8u32.to_le_bytes()); // instanceStart = 8
        objc_const_bytes.extend_from_slice(&(cls.instance_size as u32).to_le_bytes());
        objc_const_bytes.extend_from_slice(&0u32.to_le_bytes());
        objc_const_bytes.extend_from_slice(&[0u8; 56]);
        objc_const_ptr_relocs.push((cls_ro_off + 24, cname_sym));
        if let Some(iml) = inst_mlist_sym {
            objc_const_ptr_relocs.push((cls_ro_off + 32, iml));
        }
        if let Some(ivl) = ivar_list_sym {
            objc_const_ptr_relocs.push((cls_ro_off + 48, ivl));
        }

        // `_OBJC_CLASS_$_Cls` (40 bytes in `__DATA,__objc_data`)
        let objc_cls_sym = format!("_OBJC_CLASS_$_{}", cls.name);
        let objc_meta_sym = format!("_OBJC_METACLASS_$_{}", cls.name);
        let cls_data_off = objc_data_bytes.len();
        objc_data_ext_syms.push((objc_cls_sym.clone(), cls_data_off));
        objc_data_bytes.extend_from_slice(&[0u8; 40]);
        objc_data_ptr_relocs.push((cls_data_off, objc_meta_sym.clone()));
        objc_data_ptr_relocs.push((cls_data_off + 8, super_cls_sym));
        objc_data_ptr_relocs.push((cls_data_off + 16, "__objc_empty_cache".to_string()));
        objc_data_ptr_relocs.push((cls_data_off + 32, cls_ro_sym));

        // `_OBJC_METACLASS_$_Cls` (40 bytes in `__DATA,__objc_data`)
        let meta_data_off = objc_data_bytes.len();
        objc_data_ext_syms.push((objc_meta_sym, meta_data_off));
        objc_data_bytes.extend_from_slice(&[0u8; 40]);
        objc_data_ptr_relocs.push((meta_data_off, "_OBJC_METACLASS_$_NSObject".to_string()));
        objc_data_ptr_relocs.push((meta_data_off + 8, super_meta_sym));
        objc_data_ptr_relocs.push((meta_data_off + 16, "__objc_empty_cache".to_string()));
        objc_data_ptr_relocs.push((meta_data_off + 32, meta_ro_sym));

        // Register in `__DATA,__objc_classlist`
        let cl_off = objc_classlist_bytes.len();
        objc_classlist_bytes.extend_from_slice(&[0u8; 8]);
        objc_classlist_relocs.push((cl_off, objc_cls_sym));
    }

    let superrefs_bytes = vec![0u8; emitter.superref_classes.len() * 8];
    let imageinfo_bytes: [u8; 8] = [0, 0, 0, 0, 64, 0, 0, 0];

    struct SectPlan {
        sectname: &'static str,
        segname: &'static str,
        align_pow2: u32,
        flags: u32,
        data: Vec<u8>,
        addr: u64,
        file_off: u32,
        relocs: Vec<[u8; 8]>,
        reloff: u32,
    }

    let mut sects: Vec<SectPlan> = Vec::new();
    sects.push(SectPlan {
        sectname: "__text",
        segname: "__TEXT",
        align_pow2: 2,
        flags: 0x8000_0400,
        data: text_bytes,
        addr: 0,
        file_off: 0,
        relocs: Vec::new(),
        reloff: 0,
    });

    let mut cstring_sect_num = None;
    if !cstring_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__cstring",
            segname: "__TEXT",
            align_pow2: 0,
            flags: 0x02,
            data: cstring_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        cstring_sect_num = Some(sects.len() as u8);
    }

    let mut data_sect_num = None;
    if !emitter.data_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__data",
            segname: "__DATA",
            align_pow2: 3,
            flags: 0x00,
            data: emitter.data_bytes.clone(),
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        data_sect_num = Some(sects.len() as u8);
    }

    let mut meth_sect_num = None;
    let mut selref_sect_num = None;
    let mut clsname_sect_num = None;
    let mut mtype_sect_num = None;
    let mut ivar_sect_num = None;
    let mut oconst_sect_num = None;
    let mut odata_sect_num = None;
    let mut supref_sect_num = None;
    let mut clslist_sect_num = None;

    if !methname_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_methname",
            segname: "__TEXT",
            align_pow2: 0,
            flags: 0x02,
            data: methname_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        meth_sect_num = Some(sects.len() as u8);
    }
    if !selrefs_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_selrefs",
            segname: "__DATA",
            align_pow2: 3,
            flags: 0x1000_0005,
            data: selrefs_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        selref_sect_num = Some(sects.len() as u8);
    }
    if !classname_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_classname",
            segname: "__TEXT",
            align_pow2: 0,
            flags: 0x02,
            data: classname_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        clsname_sect_num = Some(sects.len() as u8);
    }
    if !methtype_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_methtype",
            segname: "__TEXT",
            align_pow2: 0,
            flags: 0x02,
            data: methtype_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        mtype_sect_num = Some(sects.len() as u8);
    }
    if !objc_ivar_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_ivar",
            segname: "__DATA",
            align_pow2: 2,
            flags: 0x00,
            data: objc_ivar_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        ivar_sect_num = Some(sects.len() as u8);
    }
    if !objc_const_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_const",
            segname: "__DATA",
            align_pow2: 3,
            flags: 0x00,
            data: objc_const_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        oconst_sect_num = Some(sects.len() as u8);
    }
    if !objc_data_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_data",
            segname: "__DATA",
            align_pow2: 3,
            flags: 0x00,
            data: objc_data_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        odata_sect_num = Some(sects.len() as u8);
    }
    if !superrefs_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_superrefs",
            segname: "__DATA",
            align_pow2: 3,
            flags: 0x1000_0000,
            data: superrefs_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        supref_sect_num = Some(sects.len() as u8);
    }
    if !objc_classlist_bytes.is_empty() {
        sects.push(SectPlan {
            sectname: "__objc_classlist",
            segname: "__DATA",
            align_pow2: 3,
            flags: 0x1000_0000,
            data: objc_classlist_bytes,
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
        clslist_sect_num = Some(sects.len() as u8);
    }
    if has_objc {
        sects.push(SectPlan {
            sectname: "__objc_imageinfo",
            segname: "__DATA",
            align_pow2: 2,
            flags: 0x1000_0000,
            data: imageinfo_bytes.to_vec(),
            addr: 0,
            file_off: 0,
            relocs: Vec::new(),
            reloff: 0,
        });
    }

    let lc_seg_size = 72 + 80 * sects.len();
    let sizeofcmds = lc_seg_size + 24 + 24 + 80;
    let header_and_cmds = 32 + sizeofcmds;

    let mut cur_file = align_up(header_and_cmds, 8);
    let seg_fileoff = cur_file;
    let mut cur_addr = 0usize;
    for s in &mut sects {
        let a = 1usize << s.align_pow2;
        cur_addr = align_up(cur_addr, a);
        cur_file = align_up(cur_file, a);
        s.addr = cur_addr as u64;
        s.file_off = cur_file as u32;
        cur_addr += s.data.len();
        cur_file += s.data.len();
    }
    let seg_vmsize = cur_addr as u64;
    let seg_filesize = (cur_file - seg_fileoff) as u64;

    struct SymEntry {
        name: String,
        n_type: u8,
        n_sect: u8,
        n_desc: u16,
        n_value: u64,
    }
    let mut locals: Vec<SymEntry> = Vec::new();
    let mut extdefs: Vec<SymEntry> = Vec::new();
    let mut undefs: Vec<SymEntry> = Vec::new();
    let mut sym_lookup: HashMap<String, u32> = HashMap::new();

    // 1) Local symbols (`N_SECT = 0x0E`)
    for (name, is_ext, off) in &emitter.func_offsets {
        if !*is_ext {
            let idx = locals.len() as u32;
            locals.push(SymEntry {
                name: name.clone(),
                n_type: 0x0E,
                n_sect: 1,
                n_desc: 0,
                n_value: sects[0].addr + (*off as u64),
            });
            sym_lookup.insert(name.clone(), idx);
        }
    }
    if let Some(ds_num) = data_sect_num {
        let d_base = sects[(ds_num - 1) as usize].addr;
        for g in &emitter.globals {
            if g.is_static {
                let idx = locals.len() as u32;
                locals.push(SymEntry {
                    name: g.macho_sym.clone(),
                    n_type: 0x0E,
                    n_sect: ds_num,
                    n_desc: 0,
                    n_value: d_base + (g.offset_in_data as u64),
                });
                sym_lookup.insert(g.macho_sym.clone(), idx);
            }
        }
    }
    let mut cstr_sym_indices = Vec::with_capacity(cstring_offs.len());
    if let Some(cs_num) = cstring_sect_num {
        let base = sects[(cs_num - 1) as usize].addr;
        for (k, &off) in cstring_offs.iter().enumerate() {
            let idx = locals.len() as u32;
            let nm = format!("l_cstr_{k}");
            locals.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0E,
                n_sect: cs_num,
                n_desc: 0,
                n_value: base + (off as u64),
            });
            sym_lookup.insert(nm, idx);
            cstr_sym_indices.push(idx);
        }
    }
    let mut meth_sym_indices = Vec::with_capacity(methname_offs.len());
    if let Some(ms_num) = meth_sect_num {
        let base = sects[(ms_num - 1) as usize].addr;
        for (k, &off) in methname_offs.iter().enumerate() {
            let idx = locals.len() as u32;
            let nm = format!("l_objc_meth_{k}");
            locals.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0E,
                n_sect: ms_num,
                n_desc: 0,
                n_value: base + (off as u64),
            });
            sym_lookup.insert(nm, idx);
            meth_sym_indices.push(idx);
        }
    }
    let mut selref_sym_indices = Vec::new();
    if let Some(sr_num) = selref_sect_num {
        let base = sects[(sr_num - 1) as usize].addr;
        for k in 0..emitter.objc_selectors.len() {
            let idx = locals.len() as u32;
            let nm = format!("l_objc_selref_{k}");
            locals.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0E,
                n_sect: sr_num,
                n_desc: 0,
                n_value: base + ((k * 8) as u64),
            });
            sym_lookup.insert(nm, idx);
            selref_sym_indices.push(idx);
        }
    }
    if let Some(cn_num) = clsname_sect_num {
        let base = sects[(cn_num - 1) as usize].addr;
        for (c_idx, cls) in impl_classes.iter().enumerate() {
            let off = classname_offs[&cls.name];
            let idx = locals.len() as u32;
            let nm = format!("l_objc_clsname_{c_idx}");
            locals.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0E,
                n_sect: cn_num,
                n_desc: 0,
                n_value: base + (off as u64),
            });
            sym_lookup.insert(nm, idx);
        }
    }
    if let Some(mt_num) = mtype_sect_num {
        let base = sects[(mt_num - 1) as usize].addr;
        for (k, &off) in methtype_offs.iter().enumerate() {
            let idx = locals.len() as u32;
            let nm = format!("l_objc_mtype_{k}");
            locals.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0E,
                n_sect: mt_num,
                n_desc: 0,
                n_value: base + (off as u64),
            });
            sym_lookup.insert(nm, idx);
        }
    }
    if let Some(oc_num) = oconst_sect_num {
        let base = sects[(oc_num - 1) as usize].addr;
        for (nm, off) in &objc_const_syms {
            let idx = locals.len() as u32;
            locals.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0E,
                n_sect: oc_num,
                n_desc: 0,
                n_value: base + (*off as u64),
            });
            sym_lookup.insert(nm.clone(), idx);
        }
    }
    let mut supref_sym_indices = Vec::new();
    if let Some(sp_num) = supref_sect_num {
        let base = sects[(sp_num - 1) as usize].addr;
        for k in 0..emitter.superref_classes.len() {
            let idx = locals.len() as u32;
            let nm = format!("l_objc_supref_{k}");
            locals.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0E,
                n_sect: sp_num,
                n_desc: 0,
                n_value: base + ((k * 8) as u64),
            });
            sym_lookup.insert(nm, idx);
            supref_sym_indices.push(idx);
        }
    }

    // 2) External defined symbols (`N_SECT | N_EXT = 0x0F`)
    let n_local = locals.len() as u32;
    for (name, is_ext, off) in &emitter.func_offsets {
        if *is_ext {
            let idx = n_local + (extdefs.len() as u32);
            extdefs.push(SymEntry {
                name: name.clone(),
                n_type: 0x0F,
                n_sect: 1,
                n_desc: 0,
                n_value: sects[0].addr + (*off as u64),
            });
            sym_lookup.insert(name.clone(), idx);
        }
    }
    if let Some(ds_num) = data_sect_num {
        let d_base = sects[(ds_num - 1) as usize].addr;
        for g in &emitter.globals {
            if !g.is_static {
                let idx = n_local + (extdefs.len() as u32);
                extdefs.push(SymEntry {
                    name: g.macho_sym.clone(),
                    n_type: 0x0F,
                    n_sect: ds_num,
                    n_desc: 0,
                    n_value: d_base + (g.offset_in_data as u64),
                });
                sym_lookup.insert(g.macho_sym.clone(), idx);
            }
        }
    }
    if let Some(iv_num) = ivar_sect_num {
        let base = sects[(iv_num - 1) as usize].addr;
        for (nm, off) in &ivar_sym_offsets {
            let idx = n_local + (extdefs.len() as u32);
            extdefs.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0F,
                n_sect: iv_num,
                n_desc: 0,
                n_value: base + (*off as u64),
            });
            sym_lookup.insert(nm.clone(), idx);
        }
    }
    if let Some(od_num) = odata_sect_num {
        let base = sects[(od_num - 1) as usize].addr;
        for (nm, off) in &objc_data_ext_syms {
            let idx = n_local + (extdefs.len() as u32);
            extdefs.push(SymEntry {
                name: nm.clone(),
                n_type: 0x0F,
                n_sect: od_num,
                n_desc: 0,
                n_value: base + (*off as u64),
            });
            sym_lookup.insert(nm.clone(), idx);
        }
    }

    // 3) Undefined external symbols (`N_UNDF | N_EXT = 0x01`)
    let n_extdef = extdefs.len() as u32;
    for sym in &emitter.call_syms {
        if !sym_lookup.contains_key(sym) {
            required_undef_syms.insert(sym.clone());
        }
    }
    for sym in &emitter.ivar_syms {
        if !sym_lookup.contains_key(sym) {
            required_undef_syms.insert(sym.clone());
        }
    }
    for cls in &emitter.superref_classes {
        let s = format!("_OBJC_CLASS_$_{cls}");
        if !sym_lookup.contains_key(&s) {
            required_undef_syms.insert(s);
        }
    }
    for (_, gsym) in &global_sym_relocs {
        if !sym_lookup.contains_key(gsym) {
            required_undef_syms.insert(gsym.clone());
        }
    }
    for sym in required_undef_syms {
        if let std::collections::hash_map::Entry::Vacant(vac) = sym_lookup.entry(sym) {
            let idx = n_local + n_extdef + (undefs.len() as u32);
            undefs.push(SymEntry {
                name: vac.key().clone(),
                n_type: 0x01,
                n_sect: 0,
                n_desc: 0,
                n_value: 0,
            });
            vac.insert(idx);
        }
    }
    let n_undef = undefs.len() as u32;

    // Emit section relocations (sorted descending by `r_address`)
    let mut text_rels: Vec<(i32, [u8; 8])> = Vec::with_capacity(emitter.text_relocs.len());
    for pr in &emitter.text_relocs {
        let r_addr = (pr.ir_index * 4) as i32;
        let sym_num = match pr.target {
            RelocTarget::CallSym(ci) => sym_lookup[&emitter.call_syms[ci]],
            RelocTarget::CString(csi) => cstr_sym_indices[csi],
            RelocTarget::ObjcSelRef(sri) => selref_sym_indices[sri],
            RelocTarget::GlobalData(gi) => sym_lookup[&emitter.globals[gi].macho_sym],
            RelocTarget::ObjcIvarOffset(ivi) => sym_lookup[&emitter.ivar_syms[ivi]],
            RelocTarget::ObjcSuperRef(spi) => supref_sym_indices[spi],
        };
        let (pcrel, rtype) = if pr.is_branch26 {
            (1, 2)
        } else if pr.is_got_load {
            if pr.is_page21 {
                (1, 5) // ARM64_RELOC_GOT_LOAD_PAGE21
            } else {
                (0, 6) // ARM64_RELOC_GOT_LOAD_PAGEOFF12
            }
        } else if pr.is_page21 {
            (1, 3) // ARM64_RELOC_PAGE21
        } else {
            (0, 4) // ARM64_RELOC_PAGEOFF12
        };
        text_rels.push((r_addr, pack_reloc(r_addr, sym_num, pcrel, 2, 1, rtype)));
    }
    text_rels.sort_by_key(|b| std::cmp::Reverse(b.0));
    sects[0].relocs = text_rels.into_iter().map(|(_, r)| r).collect();

    if let Some(ds_num) = data_sect_num {
        let mut drels = Vec::new();
        for (bo, cs_i) in &global_cstr_relocs {
            drels.push((*bo as i32, pack_reloc(*bo as i32, cstr_sym_indices[*cs_i], 0, 3, 1, 0)));
        }
        for (bo, sn) in &global_sym_relocs {
            drels.push((*bo as i32, pack_reloc(*bo as i32, sym_lookup[sn], 0, 3, 1, 0)));
        }
        drels.sort_by_key(|b| std::cmp::Reverse(b.0));
        sects[(ds_num - 1) as usize].relocs = drels.into_iter().map(|(_, r)| r).collect();
    }

    if let Some(sr_num) = selref_sect_num {
        let mut srels: Vec<(i32, [u8; 8])> = meth_sym_indices
            .iter()
            .enumerate()
            .map(|(k, &ms)| {
                let ra = (k * 8) as i32;
                (ra, pack_reloc(ra, ms, 0, 3, 1, 0))
            })
            .collect();
        srels.sort_by_key(|b| std::cmp::Reverse(b.0));
        sects[(sr_num - 1) as usize].relocs = srels.into_iter().map(|(_, r)| r).collect();
    }

    let assign_ptr_relocs =
        |sects_slice: &mut [SectPlan], snum: Option<u8>, pairs: &[(usize, String)]| {
            if let Some(sn) = snum {
                let mut rels: Vec<(i32, [u8; 8])> = pairs
                    .iter()
                    .map(|(bo, target)| {
                        let ra = *bo as i32;
                        (ra, pack_reloc(ra, sym_lookup[target], 0, 3, 1, 0))
                    })
                    .collect();
                rels.sort_by_key(|b| std::cmp::Reverse(b.0));
                sects_slice[(sn - 1) as usize].relocs = rels.into_iter().map(|(_, r)| r).collect();
            }
        };

    assign_ptr_relocs(&mut sects, oconst_sect_num, &objc_const_ptr_relocs);
    assign_ptr_relocs(&mut sects, odata_sect_num, &objc_data_ptr_relocs);
    assign_ptr_relocs(&mut sects, clslist_sect_num, &objc_classlist_relocs);

    if let Some(sp_num) = supref_sect_num {
        let sp_pairs: Vec<(usize, String)> = emitter
            .superref_classes
            .iter()
            .enumerate()
            .map(|(k, cn)| (k * 8, format!("_OBJC_CLASS_$_{cn}")))
            .collect();
        assign_ptr_relocs(&mut sects, Some(sp_num), &sp_pairs);
    }

    let total_relocs: usize = sects.iter().map(|s| s.relocs.len()).sum();

    cur_file = align_up(cur_file, 8);
    for s in &mut sects {
        if !s.relocs.is_empty() {
            s.reloff = cur_file as u32;
            cur_file += s.relocs.len() * 8;
        }
    }

    cur_file = align_up(cur_file, 8);
    let symoff = cur_file as u32;
    let all_syms: Vec<SymEntry> = locals.into_iter().chain(extdefs).chain(undefs).collect();
    let nsyms = all_syms.len() as u32;
    cur_file += all_syms.len() * 16;
    cur_file = align_up(cur_file, 8);
    let stroff = cur_file as u32;

    let mut strtab = vec![0u8];
    let mut sym_strx = Vec::with_capacity(all_syms.len());
    for sym in &all_syms {
        sym_strx.push(strtab.len() as u32);
        strtab.extend_from_slice(sym.name.as_bytes());
        strtab.push(0);
    }
    while strtab.len() % 8 != 0 {
        strtab.push(0);
    }
    let strsize = strtab.len() as u32;
    let total_file_len = (stroff as usize) + strtab.len();

    let mut buf = vec![0u8; total_file_len];
    let mut w = 0usize;
    let put_u32 = |b: &mut [u8], pos: &mut usize, v: u32| {
        b[*pos..*pos + 4].copy_from_slice(&v.to_le_bytes());
        *pos += 4;
    };
    let put_u64 = |b: &mut [u8], pos: &mut usize, v: u64| {
        b[*pos..*pos + 8].copy_from_slice(&v.to_le_bytes());
        *pos += 8;
    };

    put_u32(&mut buf, &mut w, 0xFEED_FACF);
    put_u32(&mut buf, &mut w, 0x0100_000C);
    put_u32(&mut buf, &mut w, 0);
    put_u32(&mut buf, &mut w, 1); // MH_OBJECT
    put_u32(&mut buf, &mut w, 4);
    put_u32(&mut buf, &mut w, sizeofcmds as u32);
    put_u32(&mut buf, &mut w, 0x0000_2000); // MH_SUBSECTIONS_VIA_SYMBOLS
    put_u32(&mut buf, &mut w, 0);

    put_u32(&mut buf, &mut w, 0x19); // LC_SEGMENT_64
    put_u32(&mut buf, &mut w, lc_seg_size as u32);
    buf[w..w + 16].copy_from_slice(&[0u8; 16]);
    w += 16;
    put_u64(&mut buf, &mut w, 0);
    put_u64(&mut buf, &mut w, seg_vmsize);
    put_u64(&mut buf, &mut w, seg_fileoff as u64);
    put_u64(&mut buf, &mut w, seg_filesize);
    put_u32(&mut buf, &mut w, 7);
    put_u32(&mut buf, &mut w, 7);
    put_u32(&mut buf, &mut w, sects.len() as u32);
    put_u32(&mut buf, &mut w, 0);

    for s in &sects {
        buf[w..w + 16].copy_from_slice(&pad16(s.sectname));
        w += 16;
        buf[w..w + 16].copy_from_slice(&pad16(s.segname));
        w += 16;
        put_u64(&mut buf, &mut w, s.addr);
        put_u64(&mut buf, &mut w, s.data.len() as u64);
        put_u32(&mut buf, &mut w, s.file_off);
        put_u32(&mut buf, &mut w, s.align_pow2);
        put_u32(&mut buf, &mut w, s.reloff);
        put_u32(&mut buf, &mut w, s.relocs.len() as u32);
        put_u32(&mut buf, &mut w, s.flags);
        put_u32(&mut buf, &mut w, 0);
        put_u32(&mut buf, &mut w, 0);
        put_u32(&mut buf, &mut w, 0);
    }

    put_u32(&mut buf, &mut w, 0x32); // LC_BUILD_VERSION
    put_u32(&mut buf, &mut w, 24);
    put_u32(&mut buf, &mut w, platform_id);
    put_u32(&mut buf, &mut w, minos_packed);
    put_u32(&mut buf, &mut w, minos_packed);
    put_u32(&mut buf, &mut w, 0);

    put_u32(&mut buf, &mut w, 0x02); // LC_SYMTAB
    put_u32(&mut buf, &mut w, 24);
    put_u32(&mut buf, &mut w, symoff);
    put_u32(&mut buf, &mut w, nsyms);
    put_u32(&mut buf, &mut w, stroff);
    put_u32(&mut buf, &mut w, strsize);

    put_u32(&mut buf, &mut w, 0x0B); // LC_DYSYMTAB
    put_u32(&mut buf, &mut w, 80);
    put_u32(&mut buf, &mut w, 0);
    put_u32(&mut buf, &mut w, n_local);
    put_u32(&mut buf, &mut w, n_local);
    put_u32(&mut buf, &mut w, n_extdef);
    put_u32(&mut buf, &mut w, n_local + n_extdef);
    put_u32(&mut buf, &mut w, n_undef);
    for _ in 0..12 {
        put_u32(&mut buf, &mut w, 0);
    }

    for s in &sects {
        let off = s.file_off as usize;
        buf[off..off + s.data.len()].copy_from_slice(&s.data);
        if !s.relocs.is_empty() {
            let mut ro = s.reloff as usize;
            for r in &s.relocs {
                buf[ro..ro + 8].copy_from_slice(r);
                ro += 8;
            }
        }
    }

    let mut sw = symoff as usize;
    for (idx, sym) in all_syms.iter().enumerate() {
        put_u32(&mut buf, &mut sw, sym_strx[idx]);
        buf[sw] = sym.n_type;
        buf[sw + 1] = sym.n_sect;
        buf[sw + 2..sw + 4].copy_from_slice(&sym.n_desc.to_le_bytes());
        sw += 4;
        put_u64(&mut buf, &mut sw, sym.n_value);
    }

    let stw = stroff as usize;
    buf[stw..stw + strtab.len()].copy_from_slice(&strtab);

    (buf, total_relocs, impl_classes.len())
}

pub fn compile_c_objc_source_to_macho_bytes(
    raw_src: &str,
    src_dir: Option<&Path>,
    include_dirs: &[PathBuf],
    defines: &[String],
    platform: &str,
    deployment_target: &str,
    pref: GpuBackendPref,
) -> Result<(Vec<u8>, GpuCompileReport), String> {
    let t0 = Instant::now();
    let engine = GpuEngine::global();

    let pre = preprocess_fast(raw_src, src_dir, include_dirs, defines)?;
    let pre_bytes = pre.as_bytes();
    let dfa_out = engine.dfa_lex_mask(pre_bytes, pref);
    if dfa_out.net_brace_delta != 0 {
        return Err(format!(
            "Unbalanced `{}`/`{}` braces in source (net_brace_delta = {})",
            '{', '}', dfa_out.net_brace_delta
        ));
    }

    let indexed = tokenize_and_index(pre_bytes, &dfa_out.masked)?;
    let pmod = parse_module(&indexed)?;

    let mut emitter = ModuleEmitter::new(&indexed, &pmod);
    for f in &pmod.funcs {
        emitter.compile_function(f)?;
    }

    let (mc_words, enc_backend) = engine.encode_aarch64_ir(&emitter.ir, pref);
    let backend_used = if enc_backend != "cpu-simd" {
        enc_backend
    } else {
        dfa_out.backend_used
    };

    let (platform_id, minos_packed) = parse_platform_and_minos(platform, deployment_target);
    let (obj_bytes, total_relocs, objc_classes_registered) = serialize_arm64_macho_object(
        &mc_words,
        &pmod,
        &mut emitter,
        platform_id,
        minos_packed,
    );

    let report = GpuCompileReport {
        ok: true,
        input: String::new(),
        output: String::new(),
        backend_used: backend_used.to_string(),
        platform_id,
        functions_compiled: pmod.funcs.len(),
        dead_static_functions_pruned: pmod.pruned_static_funcs,
        objc_classes_registered,
        globals_emitted: emitter.globals.len(),
        ir_ops_encoded: mc_words.len(),
        text_bytes: mc_words.len() * 4,
        objc_selectors_emitted: emitter.objc_selectors.len(),
        cstrings_emitted: emitter.cstrings.len(),
        relocations_emitted: total_relocs,
        object_bytes: obj_bytes.len(),
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    };
    Ok((obj_bytes, report))
}

pub fn run_gpu_compile(cfg: &GpuCompileConfig) -> Result<GpuCompileReport, String> {
    let pref = GpuBackendPref::parse_str(&cfg.gpu_backend)?;
    let src = fs::read_to_string(&cfg.input)
        .map_err(|e| format!("Failed reading {}: {e}", cfg.input.display()))?;
    let (bytes, mut report) = compile_c_objc_source_to_macho_bytes(
        &src,
        cfg.input.parent(),
        &cfg.include_dirs,
        &cfg.defines,
        &cfg.platform,
        &cfg.deployment_target,
        pref,
    )?;
    if let Some(p) = cfg.output.parent() {
        if !p.as_os_str().is_empty() {
            fs::create_dir_all(p)
                .map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
        }
    }
    fs::write(&cfg.output, &bytes)
        .map_err(|e| format!("Failed writing {}: {e}", cfg.output.display()))?;
    report.input = cfg.input.to_string_lossy().into_owned();
    report.output = cfg.output.to_string_lossy().into_owned();
    Ok(report)
}

// ============================================================================
// Whole-Project Single-Dispatch `Mega-Batch` GPU Compiler (`apple-cross-core gpu-mega-compile`)
// Collapses N translation units (`128..2,000+` `.c`/`.m` files) into ONLY 2 GPU kernel dispatches
// (1 concatenated DFA Monoid/Mask wave + 1 concatenated 68-opcode AArch64 Encode wave) on persistent
// pinned VRAM, eliminating 98% of per-file WDDM/PCIe launch latency!
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MegaBatchTuSpec {
    pub input: PathBuf,
    pub output: PathBuf,
    #[serde(default)]
    pub include_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub defines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuMegaCompileConfig {
    #[serde(default = "default_platform_str")]
    pub platform: String,
    #[serde(default = "default_deployment_target")]
    pub deployment_target: String,
    #[serde(default = "default_backend_str")]
    pub gpu_backend: String,
    pub tus: Vec<MegaBatchTuSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuMegaCompileReport {
    pub ok: bool,
    pub backend_used: String,
    pub total_tus: usize,
    pub succeeded_tus: usize,
    pub failed_tus: Vec<(usize, String)>,
    pub total_functions_compiled: usize,
    pub total_dead_statics_pruned: usize,
    pub total_objc_classes_registered: usize,
    pub total_ir_ops_encoded: usize,
    pub total_object_bytes: usize,
    pub gpu_dispatches: usize,
    pub elapsed_ms: f64,
}

pub struct InMemoryMegaTu<'a> {
    pub raw_src: &'a str,
    pub src_dir: Option<&'a Path>,
    pub include_dirs: &'a [PathBuf],
    pub defines: &'a [String],
}

pub struct MegaBatchInMemoryOutput {
    pub objects: Vec<Result<(Vec<u8>, GpuCompileReport), String>>,
    pub backend_used: String,
    pub total_ir_ops: usize,
    pub gpu_dispatches: usize,
    pub elapsed_ms: f64,
}

struct LoweredTuOwned {
    ir: Vec<[u32; 4]>,
    obj_without_text: Option<()>,
    pmod: ParsedModule,
    text_relocs: Vec<PendingTextReloc>,
    func_offsets: Vec<(String, bool, usize)>,
    call_syms: Vec<String>,
    call_sym_map: HashMap<String, usize>,
    cstrings: Vec<Vec<u8>>,
    cstring_map: HashMap<Vec<u8>, usize>,
    objc_selectors: Vec<String>,
    objc_sel_map: HashMap<String, usize>,
    ivar_syms: Vec<String>,
    ivar_sym_map: HashMap<String, usize>,
    superref_classes: Vec<String>,
    superref_map: HashMap<String, usize>,
}

fn lower_single_masked_slice_to_ir(orig: &[u8], masked: &[u8]) -> Result<LoweredTuOwned, String> {
    let indexed = tokenize_and_index(orig, masked)?;
    let mut pmod = parse_module(&indexed)?;
    let mut emitter = ModuleEmitter::new(&indexed, &pmod);
    for f in &pmod.funcs {
        emitter.compile_function(f)?;
    }
    let ModuleEmitter {
        globals: emitted_globals,
        data_bytes: emitted_data_bytes,
        ir,
        text_relocs,
        func_offsets,
        call_syms,
        call_sym_map,
        cstrings,
        cstring_map,
        objc_selectors,
        objc_sel_map,
        ivar_syms,
        ivar_sym_map,
        superref_classes,
        superref_map,
        ..
    } = emitter;
    pmod.globals = emitted_globals;
    pmod.data_section_bytes = emitted_data_bytes;
    Ok(LoweredTuOwned {
        ir,
        obj_without_text: None,
        pmod,
        text_relocs,
        func_offsets,
        call_syms,
        call_sym_map,
        cstrings,
        cstring_map,
        objc_selectors,
        objc_sel_map,
        ivar_syms,
        ivar_sym_map,
        superref_classes,
        superref_map,
    })
}

fn serialize_lowered_tu_with_mc(
    low: LoweredTuOwned,
    mc_slice: &[u32],
    backend_used: &str,
    platform_id: u32,
    minos_packed: u32,
    per_tu_ms: f64,
) -> (Vec<u8>, GpuCompileReport) {
    let _ = low.obj_without_text;
    let dummy_idx = IndexedTokens {
        tokens: Vec::new(),
        pair_match: Vec::new(),
    };
    let mut emitter = ModuleEmitter {
        toks: &dummy_idx.tokens,
        pair_match: &dummy_idx.pair_match,
        tenv: low.pmod.tenv.clone(),
        globals: low.pmod.globals.clone(),
        data_bytes: low.pmod.data_section_bytes.clone(),
        extern_globals: HashSet::new(),
        extern_global_types: HashMap::new(),
        defined_tu_funcs: HashSet::new(),
        global_name_map: HashMap::new(),
        func_ret_map: HashMap::new(),
        fn_protos: HashMap::new(),
        ir: Vec::new(),
        text_relocs: low.text_relocs,
        func_offsets: low.func_offsets,
        call_syms: low.call_syms,
        call_sym_map: low.call_sym_map,
        cstrings: low.cstrings,
        cstring_map: low.cstring_map,
        objc_selectors: low.objc_selectors,
        objc_sel_map: low.objc_sel_map,
        ivar_syms: low.ivar_syms,
        ivar_sym_map: low.ivar_sym_map,
        superref_classes: low.superref_classes,
        superref_map: low.superref_map,
    };
    let (obj_bytes, total_relocs, objc_classes_registered) = serialize_arm64_macho_object(
        mc_slice,
        &low.pmod,
        &mut emitter,
        platform_id,
        minos_packed,
    );
    let rep = GpuCompileReport {
        ok: true,
        input: String::new(),
        output: String::new(),
        backend_used: backend_used.to_string(),
        platform_id,
        functions_compiled: low.pmod.funcs.len(),
        dead_static_functions_pruned: low.pmod.pruned_static_funcs,
        objc_classes_registered,
        globals_emitted: low.pmod.globals.len(),
        ir_ops_encoded: mc_slice.len(),
        text_bytes: mc_slice.len() * 4,
        objc_selectors_emitted: emitter.objc_selectors.len(),
        cstrings_emitted: emitter.cstrings.len(),
        relocations_emitted: total_relocs,
        object_bytes: obj_bytes.len(),
        elapsed_ms: per_tu_ms,
    };
    (obj_bytes, rep)
}

pub fn compile_c_objc_mega_batch_in_memory(
    tus: &[InMemoryMegaTu<'_>],
    platform: &str,
    deployment_target: &str,
    pref: GpuBackendPref,
) -> MegaBatchInMemoryOutput {
    let t0 = Instant::now();
    let engine = GpuEngine::global();
    if tus.is_empty() {
        return MegaBatchInMemoryOutput {
            objects: Vec::new(),
            backend_used: engine.select_backend_tag(pref).to_string(),
            total_ir_ops: 0,
            gpu_dispatches: 0,
            elapsed_ms: 0.0,
        };
    }

    // Wave 1: Parallel fast preprocessing across all CPU threads
    #[cfg(not(target_arch = "wasm32"))]
    let pre_results: Vec<Result<String, String>> = tus
        .par_iter()
        .map(|tu| preprocess_fast(tu.raw_src, tu.src_dir, tu.include_dirs, tu.defines))
        .collect();
    #[cfg(target_arch = "wasm32")]
    let pre_results: Vec<Result<String, String>> = tus
        .iter()
        .map(|tu| preprocess_fast(tu.raw_src, tu.src_dir, tu.include_dirs, tu.defines))
        .collect();

    // Wave 2: Pack all valid preprocessed TUs into ONE 64B-aligned megabuffer -> 1 SINGLE GPU DFA DISPATCH!
    let total_est: usize = pre_results
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .map(|s| (s.len() + 64) & !63)
        .sum();
    let mut mega_src: Vec<u8> = Vec::with_capacity(total_est);
    // For each TU: `Some((byte_start, byte_len, chunk_start, chunk_end))` or `None` if Wave 1 failed
    let mut tu_slices: Vec<Option<(usize, usize, usize, usize)>> = Vec::with_capacity(tus.len());

    for pr in &pre_results {
        if let Ok(s) = pr {
            let b = s.as_bytes();
            let b_start = mega_src.len();
            let c_start = b_start / 64;
            mega_src.extend_from_slice(b);
            // Pad with newline + spaces to 64B chunk boundary so DFA state resets cleanly at TU boundary!
            mega_src.push(b'\n');
            while mega_src.len() % 64 != 0 {
                mega_src.push(b' ');
            }
            let c_end = mega_src.len() / 64;
            tu_slices.push(Some((b_start, b.len(), c_start, c_end)));
        } else {
            tu_slices.push(None);
        }
    }

    let mut gpu_dispatches = 0usize;
    let dfa_out = if !mega_src.is_empty() {
        gpu_dispatches += 1;
        engine.dfa_lex_mask(&mega_src, pref)
    } else {
        engine.dfa_lex_mask(&[], GpuBackendPref::Cpu)
    };

    // Wave 3: Parallel multi-core Tokenize + Parse + 68-opcode IR Lowering across all TUs!
    let lower_one = |idx: usize| -> Result<LoweredTuOwned, String> {
        if let Err(e) = &pre_results[idx] {
            return Err(e.clone());
        }
        let (b_start, b_len, c_start, c_end) = tu_slices[idx].unwrap();
        let net_delta: i32 = dfa_out.chunk_brace_deltas[c_start..c_end]
            .iter()
            .copied()
            .sum();
        if net_delta != 0 {
            return Err(format!(
                "Unbalanced braces in translation unit #{idx} (net_brace_delta = {net_delta})"
            ));
        }
        lower_single_masked_slice_to_ir(
            &mega_src[b_start..b_start + b_len],
            &dfa_out.masked[b_start..b_start + b_len],
        )
    };

    #[cfg(not(target_arch = "wasm32"))]
    let lowered: Vec<Result<LoweredTuOwned, String>> =
        (0..tus.len()).into_par_iter().map(lower_one).collect();
    #[cfg(target_arch = "wasm32")]
    let lowered: Vec<Result<LoweredTuOwned, String>> =
        (0..tus.len()).map(lower_one).collect();

    // Wave 4: Concatenate all `ir` arrays into ONE contiguous `mega_ir` -> 1 SINGLE GPU AARCH64 ENCODE DISPATCH!
    let total_ir_ops: usize = lowered
        .iter()
        .filter_map(|r| r.as_ref().ok())
        .map(|l| l.ir.len())
        .sum();
    let mut mega_ir: Vec<[u32; 4]> = Vec::with_capacity(total_ir_ops);
    let mut ir_ranges: Vec<(usize, usize)> = Vec::with_capacity(tus.len());
    for lres in &lowered {
        if let Ok(low) = lres {
            let s = mega_ir.len();
            mega_ir.extend_from_slice(&low.ir);
            ir_ranges.push((s, mega_ir.len()));
        } else {
            ir_ranges.push((0, 0));
        }
    }

    let (mega_mc, enc_backend) = if !mega_ir.is_empty() {
        gpu_dispatches += 1;
        engine.encode_aarch64_ir(&mega_ir, pref)
    } else {
        (Vec::new(), "cpu-simd")
    };
    let backend_used = if enc_backend != "cpu-simd" {
        enc_backend
    } else {
        dfa_out.backend_used
    };

    // Wave 5: Parallel in-memory 64-bit `arm64` Mach-O `.o` assembly!
    let (platform_id, minos_packed) = parse_platform_and_minos(platform, deployment_target);
    let avg_ms = (t0.elapsed().as_secs_f64() * 1000.0) / (tus.len().max(1) as f64);

    #[cfg(not(target_arch = "wasm32"))]
    let objects: Vec<Result<(Vec<u8>, GpuCompileReport), String>> = lowered
        .into_par_iter()
        .enumerate()
        .map(|(i, lres)| {
            let low = lres?;
            let (is, ie) = ir_ranges[i];
            Ok(serialize_lowered_tu_with_mc(
                low,
                &mega_mc[is..ie],
                backend_used,
                platform_id,
                minos_packed,
                avg_ms,
            ))
        })
        .collect();
    #[cfg(target_arch = "wasm32")]
    let objects: Vec<Result<(Vec<u8>, GpuCompileReport), String>> = lowered
        .into_iter()
        .enumerate()
        .map(|(i, lres)| {
            let low = lres?;
            let (is, ie) = ir_ranges[i];
            Ok(serialize_lowered_tu_with_mc(
                low,
                &mega_mc[is..ie],
                backend_used,
                platform_id,
                minos_packed,
                avg_ms,
            ))
        })
        .collect();

    MegaBatchInMemoryOutput {
        objects,
        backend_used: backend_used.to_string(),
        total_ir_ops,
        gpu_dispatches,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    }
}

pub fn run_gpu_mega_compile(cfg: &GpuMegaCompileConfig) -> Result<GpuMegaCompileReport, String> {
    let t0 = Instant::now();
    let pref = GpuBackendPref::parse_str(&cfg.gpu_backend)?;
    let mut raw_sources: Vec<Result<String, String>> = Vec::with_capacity(cfg.tus.len());
    for tu in &cfg.tus {
        raw_sources.push(
            fs::read_to_string(&tu.input)
                .map_err(|e| format!("Failed reading {}: {e}", tu.input.display())),
        );
    }

    let mut valid_indices = Vec::with_capacity(cfg.tus.len());
    let mut inputs = Vec::with_capacity(cfg.tus.len());
    let mut failed_tus = Vec::new();
    for (idx, r) in raw_sources.iter().enumerate() {
        match r {
            Ok(s) => {
                valid_indices.push(idx);
                inputs.push(InMemoryMegaTu {
                    raw_src: s,
                    src_dir: cfg.tus[idx].input.parent(),
                    include_dirs: &cfg.tus[idx].include_dirs,
                    defines: &cfg.tus[idx].defines,
                });
            }
            Err(e) => failed_tus.push((idx, e.clone())),
        }
    }

    let mega_out = compile_c_objc_mega_batch_in_memory(
        &inputs,
        &cfg.platform,
        &cfg.deployment_target,
        pref,
    );

    let mut succeeded_tus = 0usize;
    let mut total_functions_compiled = 0usize;
    let mut total_dead_statics_pruned = 0usize;
    let mut total_objc_classes_registered = 0usize;
    let mut total_object_bytes = 0usize;

    for (local_i, res) in mega_out.objects.into_iter().enumerate() {
        let orig_idx = valid_indices[local_i];
        let out_path = &cfg.tus[orig_idx].output;
        match res {
            Ok((bytes, rep)) => {
                if let Some(p) = out_path.parent() {
                    if !p.as_os_str().is_empty() {
                        let _ = fs::create_dir_all(p);
                    }
                }
                if let Err(e) = fs::write(out_path, &bytes) {
                    failed_tus.push((orig_idx, format!("Failed writing {}: {e}", out_path.display())));
                } else {
                    succeeded_tus += 1;
                    total_functions_compiled += rep.functions_compiled;
                    total_dead_statics_pruned += rep.dead_static_functions_pruned;
                    total_objc_classes_registered += rep.objc_classes_registered;
                    total_object_bytes += bytes.len();
                }
            }
            Err(e) => failed_tus.push((orig_idx, e)),
        }
    }

    Ok(GpuMegaCompileReport {
        ok: failed_tus.is_empty(),
        backend_used: mega_out.backend_used,
        total_tus: cfg.tus.len(),
        succeeded_tus,
        failed_tus,
        total_functions_compiled,
        total_dead_statics_pruned,
        total_objc_classes_registered,
        total_ir_ops_encoded: mega_out.total_ir_ops,
        total_object_bytes,
        gpu_dispatches: mega_out.gpu_dispatches,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

// ============================================================================
// L3A: `gpu-swift-scan` — GPU DFA + `O(1)` Brace-Depth Swift Module DAG & Macro Scanner
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwiftFileScanInfo {
    pub path: String,
    pub module_hint: String,
    pub imports: Vec<String>,
    pub macro_triggers: Vec<String>,
    pub top_level_types: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuSwiftScanReport {
    pub ok: bool,
    pub backend_used: String,
    pub files_scanned: usize,
    pub total_bytes_scanned: usize,
    pub requires_macro_plugins: bool,
    pub all_macro_triggers: Vec<String>,
    pub external_sdk_imports: Vec<String>,
    pub build_waves: Vec<Vec<String>>,
    pub files: Vec<SwiftFileScanInfo>,
    pub elapsed_ms: f64,
}

fn collect_swift_files(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in inputs {
        if p.is_file() {
            out.push(p.clone());
        } else if p.is_dir() {
            for entry in walkdir::WalkDir::new(p).into_iter().filter_map(Result::ok) {
                if entry.file_type().is_file() {
                    let ep = entry.path();
                    if let Some(ext) = ep.extension().and_then(|s| s.to_str()) {
                        if ext == "swift" || ext == "swiftinterface" {
                            out.push(ep.to_path_buf());
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn derive_swift_module_hint(p: &Path) -> String {
    let comps: Vec<String> = p
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    for w in comps.windows(2) {
        if w[0] == "Sources" && !w[1].ends_with(".swift") {
            return w[1].clone();
        }
    }
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("App")
        .split('.')
        .next()
        .unwrap_or("App")
        .to_string()
}

pub fn scan_swift_sources_on_gpu(
    files: &[(String, String, Vec<u8>)],
    pref: GpuBackendPref,
) -> GpuSwiftScanReport {
    let t0 = Instant::now();
    let engine = GpuEngine::global();

    let mut mega_buf: Vec<u8> = Vec::new();
    let mut slices: Vec<(usize, usize)> = Vec::with_capacity(files.len());
    let mut total_raw = 0usize;
    for (_, _, raw) in files {
        while mega_buf.len() % 64 != 0 {
            mega_buf.push(b'\n');
        }
        let s = mega_buf.len();
        mega_buf.extend_from_slice(raw);
        mega_buf.push(b'\n');
        let e = mega_buf.len();
        slices.push((s, e));
        total_raw += raw.len();
    }

    let dfa = engine.dfa_lex_mask(&mega_buf, pref);
    let masked_all = &dfa.masked;

    let mut file_infos = Vec::with_capacity(files.len());
    let mut all_macros = BTreeSet::new();
    let mut module_deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut all_imports = BTreeSet::new();

    for (idx, (disp_path, mod_hint, _)) in files.iter().enumerate() {
        let (s, e) = slices[idx];
        let masked_slice = &masked_all[s..e];
        let text = String::from_utf8_lossy(masked_slice);

        let mut imports = BTreeSet::new();
        let mut macros = BTreeSet::new();
        let mut types = Vec::new();
        let mut brace_depth: i32 = 0;

        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            for m_kw in [
                "@main",
                "@Observable",
                "@Model",
                "#Preview",
                "#Predicate",
                "#Expression",
                "@AppShortcutsProvider",
                "@AppIntent",
            ] {
                if trimmed.contains(m_kw) {
                    macros.insert(m_kw.to_string());
                }
            }

            if brace_depth == 0 {
                let mut rest = trimmed;
                while let Some(stripped) = rest
                    .strip_prefix("@_exported ")
                    .or_else(|| rest.strip_prefix("@testable "))
                    .or_else(|| rest.strip_prefix("@preconcurrency "))
                    .or_else(|| rest.strip_prefix("public "))
                    .or_else(|| rest.strip_prefix("internal "))
                    .or_else(|| rest.strip_prefix("package "))
                    .or_else(|| rest.strip_prefix("private "))
                    .or_else(|| rest.strip_prefix("fileprivate "))
                    .or_else(|| rest.strip_prefix("open "))
                    .or_else(|| rest.strip_prefix("final "))
                {
                    rest = stripped.trim_start();
                }

                if let Some(imp_rest) = rest.strip_prefix("import ") {
                    let mut imp_tok = imp_rest.trim();
                    for kind_kw in ["struct ", "class ", "enum ", "protocol ", "func ", "typealias "] {
                        if let Some(after_k) = imp_tok.strip_prefix(kind_kw) {
                            imp_tok = after_k.trim();
                            break;
                        }
                    }
                    let mod_name = imp_tok
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .next()
                        .unwrap_or("");
                    if !mod_name.is_empty() {
                        imports.insert(mod_name.to_string());
                        if matches!(mod_name, "AppIntents" | "SwiftData" | "Observation") {
                            macros.insert(format!("import:{mod_name}"));
                        }
                    }
                } else {
                    for decl_kw in ["struct ", "class ", "enum ", "actor ", "protocol "] {
                        if let Some(after_d) = rest.strip_prefix(decl_kw) {
                            let tname = after_d
                                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                                .next()
                                .unwrap_or("");
                            if !tname.is_empty() {
                                types.push(tname.to_string());
                            }
                            break;
                        }
                    }
                }
            }

            for b in trimmed.bytes() {
                if b == b'{' {
                    brace_depth += 1;
                } else if b == b'}' {
                    brace_depth -= 1;
                }
            }
        }

        let entry = module_deps.entry(mod_hint.clone()).or_default();
        for imp in &imports {
            all_imports.insert(imp.clone());
            if imp != mod_hint {
                entry.insert(imp.clone());
            }
        }
        for m in &macros {
            all_macros.insert(m.clone());
        }

        file_infos.push(SwiftFileScanInfo {
            path: disp_path.clone(),
            module_hint: mod_hint.clone(),
            imports: imports.into_iter().collect(),
            macro_triggers: macros.into_iter().collect(),
            top_level_types: types,
        });
    }

    let local_mods: BTreeSet<String> = module_deps.keys().cloned().collect();
    let external_sdk_imports: Vec<String> = all_imports
        .into_iter()
        .filter(|m| !local_mods.contains(m))
        .collect();

    let mut in_deg: BTreeMap<String, usize> = BTreeMap::new();
    let mut rev_edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (m, deps) in &module_deps {
        let local_dep_cnt = deps.iter().filter(|d| local_mods.contains(*d)).count();
        in_deg.insert(m.clone(), local_dep_cnt);
        for d in deps {
            if local_mods.contains(d) {
                rev_edges.entry(d.clone()).or_default().push(m.clone());
            }
        }
    }

    let mut waves: Vec<Vec<String>> = Vec::new();
    let mut remaining = local_mods.len();
    let mut cur_wave: Vec<String> = in_deg
        .iter()
        .filter_map(|(m, &deg)| if deg == 0 { Some(m.clone()) } else { None })
        .collect();
    while !cur_wave.is_empty() {
        cur_wave.sort();
        remaining -= cur_wave.len();
        let mut next_wave = Vec::new();
        for done in &cur_wave {
            in_deg.remove(done);
            if let Some(dependents) = rev_edges.get(done) {
                for dep in dependents {
                    if let Some(d) = in_deg.get_mut(dep) {
                        *d -= 1;
                        if *d == 0 {
                            next_wave.push(dep.clone());
                        }
                    }
                }
            }
        }
        waves.push(cur_wave);
        cur_wave = next_wave;
    }
    if remaining > 0 {
        let mut cyc: Vec<String> = in_deg.into_keys().collect();
        cyc.sort();
        waves.push(cyc);
    }

    let macro_vec: Vec<String> = all_macros.into_iter().collect();
    GpuSwiftScanReport {
        ok: true,
        backend_used: dfa.backend_used.to_string(),
        files_scanned: files.len(),
        total_bytes_scanned: total_raw,
        requires_macro_plugins: !macro_vec.is_empty(),
        all_macro_triggers: macro_vec,
        external_sdk_imports,
        build_waves: waves,
        files: file_infos,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    }
}

pub fn run_gpu_swift_scan(inputs: &[PathBuf], backend_str: &str) -> Result<GpuSwiftScanReport, String> {
    let mut pref = GpuBackendPref::parse_str(backend_str)?;
    let paths = collect_swift_files(inputs);
    let mut loaded = Vec::with_capacity(paths.len());
    let mut total_bytes = 0usize;
    for p in paths {
        let raw = fs::read(&p).map_err(|e| format!("Failed reading {}: {e}", p.display()))?;
        total_bytes += raw.len();
        let hint = derive_swift_module_hint(&p);
        loaded.push((p.to_string_lossy().into_owned(), hint, raw));
    }
    if pref == GpuBackendPref::Auto
        && total_bytes < 64 * 1024 * 1024
        && !GpuEngine::is_global_warm()
    {
        pref = GpuBackendPref::Cpu;
    }
    Ok(scan_swift_sources_on_gpu(&loaded, pref))
}

// ============================================================================
// L3B: `gpu-hybrid-compile` — Dual-Lane GPU (C99/ObjC) + Clang/Auto-Multi-PCH (C++20/FP)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HybridTuSpec {
    pub source: PathBuf,
    pub object: PathBuf,
    #[serde(default)]
    pub compiler_override: Option<String>,
    #[serde(default)]
    pub work_dir_override: Option<PathBuf>,
    #[serde(default)]
    pub clang_args: Vec<String>,
    #[serde(default)]
    pub include_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub defines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuHybridCompileConfig {
    pub work_dir: PathBuf,
    #[serde(default = "default_clang_bin")]
    pub clang_bin: String,
    #[serde(default = "default_clangxx_bin")]
    pub clangxx_bin: String,
    #[serde(default = "default_platform_str")]
    pub platform: String,
    #[serde(default = "default_deployment_target")]
    pub deployment_target: String,
    #[serde(default = "default_backend_str")]
    pub gpu_backend: String,
    pub tus: Vec<HybridTuSpec>,
}

fn default_clang_bin() -> String {
    "clang".to_string()
}

fn default_clangxx_bin() -> String {
    "clang++".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuHybridCompileReport {
    pub ok: bool,
    pub gpu_backend_used: String,
    pub total_tus: usize,
    pub gpu_compiled_tus: usize,
    pub clang_pch_compiled_tus: usize,
    pub pch_clusters_built: usize,
    #[serde(default)]
    pub l2_gpu_dispatches: usize,
    #[serde(default)]
    pub gpu_mega_batch_ms: f64,
    #[serde(default)]
    pub clang_fallback_ms: f64,
    #[serde(default)]
    pub fallback_reasons: BTreeMap<String, usize>,
    pub object_files: Vec<String>,
    pub elapsed_ms: f64,
}

fn is_cxx_extension(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|s| s.to_str()).unwrap_or(""),
        "cpp" | "cc" | "cxx" | "mm" | "CPP" | "C"
    )
}

fn is_asm_extension(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|s| s.to_str()).unwrap_or(""),
        "s" | "S" | "asm"
    )
}

/// Pre-flight check ensuring ARC `.m` files, C++/ObjC++, assembly, and non-`arm64` / LTO / sanitizer
/// TUs route directly to the Clang + Auto-Multi-PCH lane without ever dropping ARC retain/release semantics.
fn classify_tu_preflight_skip(tu: &HybridTuSpec) -> Option<&'static str> {
    if is_cxx_extension(&tu.source) {
        return Some("cxx_or_objcxx");
    }
    if is_asm_extension(&tu.source) {
        return Some("assembly");
    }
    let ext = tu
        .source
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut is_objc = ext == "m";
    let mut arc_enabled = false;
    let mut modules_enabled = false;
    let mut arch_count = 0usize;
    let mut non_arm64 = false;
    let mut special_flag = false;

    if let Some(comp) = &tu.compiler_override {
        let cl = Path::new(comp)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(comp.as_str())
            .to_ascii_lowercase();
        if cl.contains("x86_64") {
            non_arm64 = true;
        }
    }

    let mut i = 0usize;
    while i < tu.clang_args.len() {
        let a = tu.clang_args[i].as_str();
        match a {
            "-x" if i + 1 < tu.clang_args.len() => {
                let lang = tu.clang_args[i + 1].as_str();
                if lang.contains("c++") {
                    return Some("cxx_or_objcxx");
                }
                if lang.contains("assembler") {
                    return Some("assembly");
                }
                if lang == "objective-c" {
                    is_objc = true;
                }
                i += 2;
                continue;
            }
            "-arch" if i + 1 < tu.clang_args.len() => {
                arch_count += 1;
                let av = tu.clang_args[i + 1].as_str();
                if av != "arm64" && av != "arm64e" && av != "aarch64" {
                    non_arm64 = true;
                }
                i += 2;
                continue;
            }
            "-target" if i + 1 < tu.clang_args.len() => {
                let tv = tu.clang_args[i + 1].as_str();
                if !tv.starts_with("arm64") && !tv.starts_with("aarch64") {
                    non_arm64 = true;
                }
                i += 2;
                continue;
            }
            "-include" | "-imacros" => {
                special_flag = true;
            }
            "-fobjc-arc" => arc_enabled = true,
            "-fno-objc-arc" => arc_enabled = false,
            "-fmodules" | "-fcxx-modules" => modules_enabled = true,
            "-fno-modules" => modules_enabled = false,
            _ => {
                if let Some(tv) = a.strip_prefix("--target=") {
                    if !tv.starts_with("arm64") && !tv.starts_with("aarch64") {
                        non_arm64 = true;
                    }
                } else if a.starts_with("-fsanitize")
                    || a.starts_with("-flto")
                    || a == "-emit-llvm"
                    || a.starts_with("-fprofile")
                    || a.starts_with("-fcoverage")
                {
                    special_flag = true;
                }
            }
        }
        i += 1;
    }

    if non_arm64 || arch_count > 1 || special_flag {
        return Some("non_arm64_or_special_flags");
    }
    if is_objc && (arc_enabled || modules_enabled) {
        return Some("objc_arc_or_modules");
    }
    None
}

fn categorize_gpu_fallback_error(err: &str) -> &'static str {
    if err.contains("System/framework header") || err.contains("Unresolved local header") {
        "system_or_framework_header"
    } else if err.contains("__attribute__")
        || err.contains("Special keyword")
        || err.contains("asm")
    {
        "gnu_attribute_or_intrinsic"
    } else if err.contains("variadic") || err.contains("struct ") || err.contains("By-value struct") {
        "variadic_or_struct_abi"
    } else if err.contains("static/extern") || err.contains("GOT") {
        "static_or_extern_storage"
    } else {
        "unsupported_c_construct"
    }
}

#[derive(Debug, Deserialize)]
struct RawCompileCommandEntry {
    directory: String,
    file: String,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    arguments: Option<Vec<String>>,
}

/// Split a `compile_commands.json` `"command"` shell string preserving Windows backslash paths
/// (`A:\dev\...`) as well as single/double quotes and escaped quotes `"`.
pub fn split_compile_command_line(cmd: &str) -> Vec<String> {
    let bytes = cmd.as_bytes();
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut token_open = false;
    let mut i = 0usize;

    while i < bytes.len() {
        let ch = cmd[i..].chars().next().unwrap();
        let clen = ch.len_utf8();
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                cur.push(ch);
            }
            i += clen;
            continue;
        }
        if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\' && i + clen < bytes.len() {
                let nxt = cmd[i + clen..].chars().next().unwrap();
                if nxt == '"' || nxt == '\\' {
                    cur.push(nxt);
                    i += clen + nxt.len_utf8();
                    continue;
                }
                cur.push(ch);
            } else {
                cur.push(ch);
            }
            i += clen;
            continue;
        }
        if ch.is_whitespace() {
            if token_open {
                args.push(std::mem::take(&mut cur));
                token_open = false;
            }
            i += clen;
            continue;
        }
        token_open = true;
        if ch == '\'' {
            in_single = true;
        } else if ch == '"' {
            in_double = true;
        } else if ch == '\\' && i + clen < bytes.len() {
            let nxt = cmd[i + clen..].chars().next().unwrap();
            if nxt == '"' || nxt == '\'' || nxt == ' ' {
                cur.push(nxt);
                i += clen + nxt.len_utf8();
                continue;
            }
            cur.push(ch);
        } else {
            cur.push(ch);
        }
        i += clen;
    }
    if token_open {
        args.push(cur);
    }
    args
}

fn resolve_against_dir(base_dir: &Path, raw_p: &str) -> PathBuf {
    let p = PathBuf::from(raw_p);
    if p.is_absolute() {
        p
    } else {
        base_dir.join(p)
    }
}

fn infer_platform_deploy_from_tokens(tokens: &[String]) -> (Option<String>, Option<String>) {
    let mut plat: Option<String> = None;
    let mut dep: Option<String> = None;
    let detect_triple = |t: &str, p: &mut Option<String>, d: &mut Option<String>| {
        let tl = t.to_ascii_lowercase();
        for (needle, pname) in [
            ("ios-simulator", "iossimulator"),
            ("iossimulator", "iossimulator"),
            ("watchsimulator", "watchossimulator"),
            ("tvsimulator", "tvossimulator"),
            ("xrsimulator", "visionossimulator"),
            ("macosx", "macos"),
            ("macos", "macos"),
            ("ios", "ios"),
            ("watchos", "watchos"),
            ("tvos", "tvos"),
            ("xros", "visionos"),
            ("visionos", "visionos"),
        ] {
            if let Some(pos) = tl.find(needle) {
                if p.is_none() {
                    *p = Some(pname.to_string());
                }
                let after = &tl[pos + needle.len()..];
                let ver: String = after
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                if !ver.is_empty() && d.is_none() {
                    *d = Some(ver);
                }
                break;
            }
        }
    };

    if let Some(argv0) = tokens.first() {
        detect_triple(argv0, &mut plat, &mut dep);
    }
    let mut i = 1usize;
    while i < tokens.len() {
        let a = tokens[i].as_str();
        if a == "-target" && i + 1 < tokens.len() {
            detect_triple(&tokens[i + 1], &mut plat, &mut dep);
            i += 2;
            continue;
        }
        if let Some(tv) = a.strip_prefix("--target=") {
            detect_triple(tv, &mut plat, &mut dep);
        } else if let Some(v) = a.strip_prefix("-mmacosx-version-min=") {
            if plat.is_none() {
                plat = Some("macos".to_string());
            }
            dep = Some(v.to_string());
        } else if let Some(v) = a.strip_prefix("-miphoneos-version-min=") {
            if plat.is_none() {
                plat = Some("ios".to_string());
            }
            dep = Some(v.to_string());
        }
        i += 1;
    }
    (plat, dep)
}

/// Parse a standard CMake / Ninja / Meson / Bear `compile_commands.json` directly into a
/// `GpuHybridCompileConfig` in pure Rust (zero Python build-script rewrite required).
pub fn load_hybrid_config_from_compile_commands(
    compile_commands_raw: &str,
    work_dir_override: Option<PathBuf>,
    platform_override: Option<String>,
    deployment_target_override: Option<String>,
    gpu_backend: String,
    clang_override: Option<String>,
    clangxx_override: Option<String>,
) -> Result<GpuHybridCompileConfig, String> {
    let entries: Vec<RawCompileCommandEntry> = serde_json::from_str(compile_commands_raw)
        .map_err(|e| format!("Invalid compile_commands.json: {e}"))?;
    if entries.is_empty() {
        return Err("compile_commands.json contains 0 compilation entries".to_string());
    }

    let first_dir = PathBuf::from(&entries[0].directory);
    let work_dir = work_dir_override.unwrap_or_else(|| first_dir.join(".apple-cross-hybrid"));

    let mut detected_plat: Option<String> = None;
    let mut detected_deploy: Option<String> = None;
    let mut default_c_comp: Option<String> = None;
    let mut default_cxx_comp: Option<String> = None;
    let mut tus = Vec::with_capacity(entries.len());

    for (idx, ent) in entries.iter().enumerate() {
        let base_dir = PathBuf::from(&ent.directory);
        let src_path = resolve_against_dir(&base_dir, &ent.file);
        let raw_tokens = if let Some(args) = &ent.arguments {
            args.clone()
        } else if let Some(cmd) = &ent.command {
            split_compile_command_line(cmd)
        } else {
            return Err(format!(
                "compile_commands.json entry #{idx} ({}) missing both `command` and `arguments`",
                ent.file
            ));
        };
        if raw_tokens.is_empty() {
            continue;
        }

        if detected_plat.is_none() || detected_deploy.is_none() {
            let (p, d) = infer_platform_deploy_from_tokens(&raw_tokens);
            if detected_plat.is_none() {
                detected_plat = p;
            }
            if detected_deploy.is_none() {
                detected_deploy = d;
            }
        }

        let argv0 = raw_tokens[0].clone();
        let is_cxx = is_cxx_extension(&src_path);
        if is_cxx && default_cxx_comp.is_none() {
            default_cxx_comp = Some(argv0.clone());
        } else if !is_cxx && default_c_comp.is_none() {
            default_c_comp = Some(argv0.clone());
        }

        let mut out_from_flag: Option<PathBuf> = None;
        let mut include_dirs: Vec<PathBuf> = Vec::new();
        let mut defines: Vec<String> = Vec::new();
        let mut clang_args: Vec<String> = Vec::new();

        let src_norm = src_path.to_string_lossy();
        let mut i = 1usize;
        while i < raw_tokens.len() {
            let tok = raw_tokens[i].as_str();
            if tok == "-c" || tok == "--" {
                i += 1;
                continue;
            }
            if tok == "-o" && i + 1 < raw_tokens.len() {
                out_from_flag = Some(resolve_against_dir(&base_dir, &raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if let Some( inline_o ) = tok.strip_prefix("-o") {
                if !inline_o.is_empty() && !tok.starts_with("-O") && !tok.starts_with("-ObjC") {
                    out_from_flag = Some(resolve_against_dir(&base_dir, inline_o));
                    i += 1;
                    continue;
                }
            }
            if tok == "-MF" || tok == "-MT" || tok == "-MQ" {
                if i + 1 < raw_tokens.len() {
                    clang_args.push(tok.to_string());
                    clang_args.push(raw_tokens[i + 1].clone());
                    i += 2;
                    continue;
                }
            }
            if tok == "-I" && i + 1 < raw_tokens.len() {
                include_dirs.push(resolve_against_dir(&base_dir, &raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if let Some(inc_rel) = tok.strip_prefix("-I") {
                if !inc_rel.is_empty() {
                    include_dirs.push(resolve_against_dir(&base_dir, inc_rel));
                    i += 1;
                    continue;
                }
            }
            if tok == "-D" && i + 1 < raw_tokens.len() {
                defines.push(raw_tokens[i + 1].clone());
                i += 2;
                continue;
            }
            if let Some(def_s) = tok.strip_prefix("-D") {
                if !def_s.is_empty() {
                    defines.push(def_s.to_string());
                    i += 1;
                    continue;
                }
            }
            // Filter out the positional input source argument itself
            if !tok.starts_with('-') {
                let resolved_tok = resolve_against_dir(&base_dir, tok);
                if tok == ent.file || resolved_tok == src_path || resolved_tok.to_string_lossy() == src_norm {
                    i += 1;
                    continue;
                }
            }
            clang_args.push(tok.to_string());
            i += 1;
        }

        let obj_path = if let Some(exp_out) = &ent.output {
            resolve_against_dir(&base_dir, exp_out)
        } else if let Some(fo) = out_from_flag {
            fo
        } else {
            let stem = src_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unit");
            work_dir.join(format!("cc_{idx}_{stem}.o"))
        };

        let eff_comp = if is_cxx {
            clangxx_override.clone().unwrap_or(argv0)
        } else {
            clang_override.clone().unwrap_or(argv0)
        };

        tus.push(HybridTuSpec {
            source: src_path,
            object: obj_path,
            compiler_override: Some(eff_comp),
            work_dir_override: Some(base_dir),
            clang_args,
            include_dirs,
            defines,
        });
    }

    let clang_bin = clang_override
        .or(default_c_comp)
        .unwrap_or_else(default_clang_bin);
    let clangxx_bin = clangxx_override
        .or(default_cxx_comp)
        .unwrap_or_else(default_clangxx_bin);
    let platform = platform_override
        .or(detected_plat)
        .unwrap_or_else(default_platform_str);
    let deployment_target = deployment_target_override
        .or(detected_deploy)
        .unwrap_or_else(default_deployment_target);

    Ok(GpuHybridCompileConfig {
        work_dir,
        clang_bin,
        clangxx_bin,
        platform,
        deployment_target,
        gpu_backend,
        tus,
    })
}

pub fn run_gpu_hybrid_compile(
    cfg: &GpuHybridCompileConfig,
) -> Result<GpuHybridCompileReport, String> {
    let t0 = Instant::now();
    let pref = GpuBackendPref::parse_str(&cfg.gpu_backend)?;
    fs::create_dir_all(&cfg.work_dir)
        .map_err(|e| format!("Failed creating {}: {e}", cfg.work_dir.display()))?;

    let mut gpu_done = 0usize;
    let mut l2_gpu_dispatches = 0usize;
    let mut gpu_mega_batch_ms = 0.0f64;
    let mut fallback_reasons: BTreeMap<String, usize> = BTreeMap::new();
    let mut clang_fallback_tus: Vec<&HybridTuSpec> = Vec::new();
    let mut gpu_backend_used = GpuEngine::global().select_backend_tag(pref).to_string();

    // Partition eligible C99 / non-ARC ObjC candidates into a SINGLE Whole-Project Mega-Batch GPU wave (2 GPU dispatches total!)
    let mut c_objc_candidates: Vec<&HybridTuSpec> = Vec::new();
    let mut c_objc_sources: Vec<String> = Vec::new();
    for tu in &cfg.tus {
        if let Some(skip_tag) = classify_tu_preflight_skip(tu) {
            *fallback_reasons.entry(skip_tag.to_string()).or_insert(0) += 1;
            clang_fallback_tus.push(tu);
            continue;
        }
        match fs::read_to_string(&tu.source) {
            Ok(s) => {
                c_objc_candidates.push(tu);
                c_objc_sources.push(s);
            }
            Err(_) => {
                *fallback_reasons.entry("unreadable_or_non_utf8".to_string()).or_insert(0) += 1;
                clang_fallback_tus.push(tu);
            }
        }
    }
    if !c_objc_candidates.is_empty() {
        let t_gpu = Instant::now();
        let mega_inputs: Vec<InMemoryMegaTu<'_>> = c_objc_candidates
            .iter()
            .zip(c_objc_sources.iter())
            .map(|(tu, s)| InMemoryMegaTu {
                raw_src: s.as_str(),
                src_dir: tu.source.parent(),
                include_dirs: &tu.include_dirs,
                defines: &tu.defines,
            })
            .collect();
        let mega_out = compile_c_objc_mega_batch_in_memory(
            &mega_inputs,
            &cfg.platform,
            &cfg.deployment_target,
            pref,
        );
        gpu_mega_batch_ms = t_gpu.elapsed().as_secs_f64() * 1000.0;
        l2_gpu_dispatches = mega_out.gpu_dispatches;
        gpu_backend_used = mega_out.backend_used;
        for (tu, res) in c_objc_candidates.into_iter().zip(mega_out.objects) {
            match res {
                Ok((bytes, _)) => {
                    if let Some(p) = tu.object.parent() {
                        if !p.as_os_str().is_empty() {
                            let _ = fs::create_dir_all(p);
                        }
                    }
                    if fs::write(&tu.object, &bytes).is_ok() {
                        gpu_done += 1;
                    } else {
                        *fallback_reasons.entry("io_write_retry".to_string()).or_insert(0) += 1;
                        clang_fallback_tus.push(tu);
                    }
                }
                Err(err_msg) => {
                    let cat = categorize_gpu_fallback_error(&err_msg);
                    *fallback_reasons.entry(cat.to_string()).or_insert(0) += 1;
                    clang_fallback_tus.push(tu);
                }
            }
        }
    }

    let t_clang = Instant::now();
    let mut pch_clusters_built = 0usize;
    let mut tu_pch_map: HashMap<String, PathBuf> = HashMap::new();

    if clang_fallback_tus.len() >= 4 {
        let pch_dir = cfg.work_dir.join(".hybrid-pch");
        let plan_inputs: Vec<CompileUnitSpec> = clang_fallback_tus
            .iter()
            .map(|tu| {
                let is_cxx = is_cxx_extension(&tu.source);
                let compiler = tu.compiler_override.clone().unwrap_or_else(|| {
                    if is_cxx {
                        cfg.clangxx_bin.clone()
                    } else {
                        cfg.clang_bin.clone()
                    }
                });
                let mut args = tu.clang_args.clone();
                for inc in &tu.include_dirs {
                    args.push(format!("-I{}", inc.display()));
                }
                for def in &tu.defines {
                    args.push(format!("-D{def}"));
                }
                CompileUnitSpec {
                    id: tu.object.to_string_lossy().into_owned(),
                    source: tu.source.clone(),
                    compiler,
                    args,
                }
            })
            .collect();

        let pcfg = PlanPchConfig {
            units: plan_inputs,
            output_dir: pch_dir,
            max_clusters: 8,
            min_tu_count: 2,
        };
        if let Ok(plan) = run_plan_pch(&pcfg) {
            for cluster in &plan.clusters {
                let status = Command::new(&cluster.compiler)
                    .args(&cluster.pch_compile_args)
                    .status();
                if status.is_ok_and(|s| s.success()) {
                    pch_clusters_built += 1;
                    let pch_p = PathBuf::from(&cluster.pch_path);
                    for uid in &cluster.unit_ids {
                        tu_pch_map.insert(uid.clone(), pch_p.clone());
                    }
                }
            }
        }
    }

    let compile_clang_tu = |tu: &&HybridTuSpec| -> Result<(), String> {
        if let Some(p) = tu.object.parent() {
            if !p.as_os_str().is_empty() {
                let _ = fs::create_dir_all(p);
            }
        }
        let is_cxx = is_cxx_extension(&tu.source);
        let compiler = tu.compiler_override.as_deref().unwrap_or_else(|| {
            if is_cxx {
                &cfg.clangxx_bin
            } else {
                &cfg.clang_bin
            }
        });
        let mut base_args = tu.clang_args.clone();
        for inc in &tu.include_dirs {
            base_args.push(format!("-I{}", inc.display()));
        }
        for def in &tu.defines {
            base_args.push(format!("-D{def}"));
        }
        let obj_key = tu.object.to_string_lossy().into_owned();
        let src_str = tu.source.to_string_lossy().into_owned();
        if let Some(pch_path) = tu_pch_map.get(&obj_key) {
            let mut with_pch = base_args.clone();
            with_pch.push("-include-pch".to_string());
            with_pch.push(pch_path.to_string_lossy().into_owned());
            with_pch.push("-c".to_string());
            with_pch.push(src_str.clone());
            with_pch.push("-o".to_string());
            with_pch.push(obj_key.clone());
            let mut cmd = Command::new(compiler);
            if let Some(wd) = &tu.work_dir_override {
                cmd.current_dir(wd);
            }
            if cmd.args(&with_pch).status().is_ok_and(|s| s.success()) {
                return Ok(());
            }
        }
        base_args.push("-c".to_string());
        base_args.push(src_str);
        base_args.push("-o".to_string());
        base_args.push(obj_key);
        let mut cmd = Command::new(compiler);
        if let Some(wd) = &tu.work_dir_override {
            cmd.current_dir(wd);
        }
        let out = cmd
            .args(&base_args)
            .output()
            .map_err(|e| format!("Failed spawning {compiler}: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "Clang lane failed on {}: {}",
                tu.source.display(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(())
    };

    #[cfg(not(target_arch = "wasm32"))]
    let clang_results: Vec<Result<(), String>> =
        clang_fallback_tus.par_iter().map(compile_clang_tu).collect();
    #[cfg(target_arch = "wasm32")]
    let clang_results: Vec<Result<(), String>> =
        clang_fallback_tus.iter().map(compile_clang_tu).collect();

    for r in clang_results {
        r?;
    }
    let clang_fallback_ms = if clang_fallback_tus.is_empty() {
        0.0
    } else {
        t_clang.elapsed().as_secs_f64() * 1000.0
    };

    let object_files: Vec<String> = cfg
        .tus
        .iter()
        .map(|t| t.object.to_string_lossy().into_owned())
        .collect();

    Ok(GpuHybridCompileReport {
        ok: true,
        gpu_backend_used,
        total_tus: cfg.tus.len(),
        gpu_compiled_tus: gpu_done,
        clang_pch_compiled_tus: clang_fallback_tus.len(),
        pch_clusters_built,
        l2_gpu_dispatches,
        gpu_mega_batch_ms,
        clang_fallback_ms,
        fallback_reasons,
        object_files,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

// ============================================================================
// Dual-Host Benchmark (`apple-cross-core gpu-bench`)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuBenchStageMetrics {
    pub payload_bytes: usize,
    pub gpu_ms: f64,
    pub cpu_ms: f64,
    pub gpu_mb_per_sec: f64,
    pub cpu_mb_per_sec: f64,
    pub speedup_vs_cpu: f64,
    pub bit_exact_parity: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuBenchReport {
    pub ok: bool,
    pub requested_backend: String,
    pub active_gpu_backend: String,
    pub cuda_device: Option<String>,
    pub vulkan_device: Option<String>,
    pub vulkan_is_hardware_gpu: bool,
    pub l1_dfa_monoid_4mb: GpuBenchStageMetrics,
    pub l1_sha256_macho_pages: GpuBenchStageMetrics,
    pub l2_c_objc_batch_compile_ms: f64,
    pub l2_tus_compiled: usize,
    pub l2_tus_per_sec: f64,
    pub l2_total_ir_ops: usize,
    pub l2_gpu_dispatches: usize,
    pub l3_swift_dag_scan_ms: f64,
    pub l3_swift_files_scanned: usize,
    pub l3_waves_planned: usize,
}

pub fn run_gpu_bench(
    backend_str: &str,
    tu_count: usize,
    macho_mb: usize,
) -> Result<GpuBenchReport, String> {
    let pref = GpuBackendPref::parse_str(backend_str)?;
    let engine = GpuEngine::global();
    let probe = engine.probe_report(pref);
    let active_tag = engine.select_backend_tag(pref).to_string();

    let _ = engine.dfa_lex_mask(b"int warm(int x) { return x + 1; }\n", pref);

    let unit_src = b"/* Apple Cross GPU Monoid Block { fake } */\nint compute_step(int x) { const char *tag = \"hello \\\" { world }\"; // comment {\n if (x > 10) { return x * 3 + 7; } return x - 1; }\n";
    let repeats = (4 * 1024 * 1024) / unit_src.len();
    let mut corpus = Vec::with_capacity(repeats * unit_src.len());
    for _ in 0..repeats {
        corpus.extend_from_slice(unit_src);
    }

    let t_dfa_gpu = Instant::now();
    let dfa_gpu = engine.dfa_lex_mask(&corpus, pref);
    let dfa_gpu_ms = t_dfa_gpu.elapsed().as_secs_f64() * 1000.0;

    let t_dfa_cpu = Instant::now();
    let dfa_cpu = engine.dfa_lex_mask(&corpus, GpuBackendPref::Cpu);
    let dfa_cpu_ms = t_dfa_cpu.elapsed().as_secs_f64() * 1000.0;
    let dfa_parity =
        dfa_gpu.masked == dfa_cpu.masked && dfa_gpu.net_brace_delta == 0 && dfa_cpu.net_brace_delta == 0;
    if !dfa_parity {
        return Err("L1 DFA Monoid GPU vs CPU bit-exact parity assertion failed!".to_string());
    }

    let sha_bytes_len = macho_mb.max(1) * 1024 * 1024;
    let sha_payload: Vec<u8> = (0..sha_bytes_len)
        .map(|i| ((i.wrapping_mul(131).wrapping_add(29)) & 0xFF) as u8)
        .collect();

    let _ = engine.sha256_4k_pages(&sha_payload[..4096.min(sha_payload.len())], pref);
    let t_sha_gpu = Instant::now();
    let (sha_gpu, _) = engine.sha256_4k_pages(&sha_payload, pref);
    let sha_gpu_ms = t_sha_gpu.elapsed().as_secs_f64() * 1000.0;

    let t_sha_cpu = Instant::now();
    let (sha_cpu, _) = engine.sha256_4k_pages(&sha_payload, GpuBackendPref::Cpu);
    let sha_cpu_ms = t_sha_cpu.elapsed().as_secs_f64() * 1000.0;
    let sha_parity = sha_gpu == sha_cpu;
    if !sha_parity {
        return Err("L1 SHA-256 4KB-page GPU vs CPU bit-exact parity assertion failed!".to_string());
    }

    let n_tus = tu_count.max(1);
    let mut sample_tus = Vec::with_capacity(n_tus);
    for idx in 0..n_tus {
        sample_tus.push(format!(
            r#"
            #define CLAMP_ADD(a, b) ((a) + (b))
            typedef struct {{
                int x;
                int y;
                long weight;
            }} Node_{idx};

            enum Mode_{idx} {{ MODE_A_{idx} = 1, MODE_B_{idx} = 2 }};
            static long g_seed_{idx} = {idx} + 10;
            static int dead_helper_{idx}(int z) {{ return z * 999; }}

            @interface Worker_{idx} : NSObject
            @property (nonatomic, assign) long factor;
            - (long)process:(int)n;
            @end

            @implementation Worker_{idx}
            - (long)process:(int)n {{
                int lut[4] = {{1, 3, 5, 7}};
                Node_{idx} nd = {{ .x = n, .y = lut[n & 3], .weight = self.factor }};
                Node_{idx} *np = &nd;
                long acc = g_seed_{idx} + np->weight;
                switch (n & 1) {{
                    case MODE_A_{idx}: acc += CLAMP_ADD(np->x, np->y); break;
                    default: acc += np->y; break;
                }}
                return acc;
            }}
            @end

            long gpu_objc_entry_{idx}(int n) {{
                Worker_{idx} *w = [Worker_{idx} new];
                w.factor = 42;
                return [w process:n];
            }}
            "#
        ));
    }

    // Pre-warm persistent GPU encode arena once so timed run measures true steady-state Mega-Batch throughput!
    let _ = engine.encode_aarch64_ir(&[[0, 0, 0, 0]; 64], pref);

    let mega_inputs: Vec<InMemoryMegaTu<'_>> = sample_tus
        .iter()
        .map(|s| InMemoryMegaTu {
            raw_src: s.as_str(),
            src_dir: None,
            include_dirs: &[],
            defines: &[],
        })
        .collect();
    let t_l2 = Instant::now();
    let mega_res = compile_c_objc_mega_batch_in_memory(&mega_inputs, "macos", "15.0", pref);
    let l2_ms = t_l2.elapsed().as_secs_f64() * 1000.0;
    let total_ir_ops = mega_res.total_ir_ops;
    let l2_gpu_dispatches = mega_res.gpu_dispatches;
    for item in mega_res.objects {
        let (obj, rep) = item?;
        assert_eq!(&obj[..4], &0xFEED_FACFu32.to_le_bytes());
        assert_eq!(rep.dead_static_functions_pruned, 1);
        assert_eq!(rep.objc_classes_registered, 1);
    }

    let mut swift_files = Vec::with_capacity(128);
    let mods = ["CoreModels", "NetworkKit", "FeatureStore", "AppShell"];
    for i in 0..128usize {
        let m = mods[i % 4];
        let dep_line = match i % 4 {
            0 => "import Foundation\nimport SwiftData\n@Model final class ItemModel {}\n",
            1 => "import Foundation\nimport CoreModels\npublic struct Endpoint {}\n",
            2 => "import Foundation\nimport Observation\nimport CoreModels\nimport NetworkKit\n@Observable public final class Store {}\n",
            _ => "import SwiftUI\nimport AppIntents\nimport FeatureStore\n/* import FakeCommentMod */\n@main struct MainApp {}\n#Preview { EmptyView() }\n",
        };
        swift_files.push((
            format!("Sources/{m}/File{i}.swift"),
            m.to_string(),
            dep_line.as_bytes().to_vec(),
        ));
    }
    let swift_rep = scan_swift_sources_on_gpu(&swift_files, pref);

    let mb_dfa = (corpus.len() as f64) / (1024.0 * 1024.0);
    let mb_sha = (sha_payload.len() as f64) / (1024.0 * 1024.0);

    Ok(GpuBenchReport {
        ok: true,
        requested_backend: backend_str.to_string(),
        active_gpu_backend: active_tag,
        cuda_device: probe.cuda_device_name,
        vulkan_device: probe.vulkan_device_name,
        vulkan_is_hardware_gpu: probe.vulkan_is_hardware_gpu,
        l1_dfa_monoid_4mb: GpuBenchStageMetrics {
            payload_bytes: corpus.len(),
            gpu_ms: dfa_gpu_ms,
            cpu_ms: dfa_cpu_ms,
            gpu_mb_per_sec: mb_dfa / (dfa_gpu_ms / 1000.0).max(1e-9),
            cpu_mb_per_sec: mb_dfa / (dfa_cpu_ms / 1000.0).max(1e-9),
            speedup_vs_cpu: dfa_cpu_ms / dfa_gpu_ms.max(1e-6),
            bit_exact_parity: dfa_parity,
        },
        l1_sha256_macho_pages: GpuBenchStageMetrics {
            payload_bytes: sha_payload.len(),
            gpu_ms: sha_gpu_ms,
            cpu_ms: sha_cpu_ms,
            gpu_mb_per_sec: mb_sha / (sha_gpu_ms / 1000.0).max(1e-9),
            cpu_mb_per_sec: mb_sha / (sha_cpu_ms / 1000.0).max(1e-9),
            speedup_vs_cpu: sha_cpu_ms / sha_gpu_ms.max(1e-6),
            bit_exact_parity: sha_parity,
        },
        l2_c_objc_batch_compile_ms: l2_ms,
        l2_tus_compiled: n_tus,
        l2_tus_per_sec: (n_tus as f64) / (l2_ms / 1000.0).max(1e-9),
        l2_total_ir_ops: total_ir_ops,
        l2_gpu_dispatches,
        l3_swift_dag_scan_ms: swift_rep.elapsed_ms,
        l3_swift_files_scanned: swift_rep.files_scanned,
        l3_waves_planned: swift_rep.build_waves.len(),
    })
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_l2_expanded_c99_structs_arrays_switches_globals_macros_and_objc_classes() {
        let src = r#"
            #define MIX_HASH(h, v) (((h) << 5) + (h) + (v))
            #if defined(__APPLE__) && (__LP64__ == 1)
            #define PLATFORM_BONUS 100
            #else
            #define PLATFORM_BONUS 0
            #endif

            typedef enum {
                OP_IDLE = 0,
                OP_ACCUM = 1,
                OP_SCALE = 2
            } EngineOp;

            typedef struct Packet {
                int id;
                int flags;
                long payload[2];
            } Packet;

            static long g_table[3] = { 10, 20, 30 };
            const char *g_tag = "gpu-l2-v2";
            static int unused_dead_fn(int x) { return x * 42; }

            static void fill_packet(Packet *pkt, int id, long p0, long p1) {
                pkt->id = id;
                pkt->flags = OP_ACCUM;
                pkt->payload[0] = p0;
                pkt->payload[1] = p1;
            }

            @interface GpuProcessor : NSObject {
                long _seed;
            }
            @property (nonatomic, assign) long multiplier;
            - (id)initWithSeed:(long)s;
            - (long)evaluatePacket:(Packet *)pkt mode:(int)m;
            @end

            @implementation GpuProcessor
            - (id)initWithSeed:(long)s {
                self = [super init];
                if (self) {
                    _seed = s;
                    self.multiplier = 3;
                }
                return self;
            }

            - (long)evaluatePacket:(Packet *)pkt mode:(int)m {
                unsigned int u = 240u;
                unsigned int div_u = u / 16u;
                int local_lut[] = { 2, 4, 6, 8 };
                long acc = _seed + (long)div_u + g_table[1] + (long)sizeof(Packet);
                int k = 0;
                do {
                    acc = MIX_HASH(acc, local_lut[k]);
                    k++;
                } while (k < 4);

                switch (m) {
                    case OP_IDLE:
                        acc += 1;
                        break;
                    case OP_ACCUM:
                        acc += (pkt->payload[0] + pkt->payload[1]) * self.multiplier;
                        break;
                    default:
                        acc -= 1;
                        break;
                }
                return acc + PLATFORM_BONUS;
            }
            @end

            long compute_full_suite(const char *prefix, int n) {
                Packet p = { .id = n, .flags = 0 };
                fill_packet(&p, n, 15, 25);
                GpuProcessor *proc = [[GpuProcessor alloc] initWithSeed:7];
                proc.multiplier = 5;
                id s = [NSString stringWithUTF8String:prefix];
                return [proc evaluatePacket:&p mode:p.flags] + (long)[s length];
            }
        "#;

        let probe = GpuEngine::global().probe_report(GpuBackendPref::Auto);
        let pref = if probe.vulkan_available {
            GpuBackendPref::Vulkan
        } else {
            GpuBackendPref::Cpu
        };

        let (obj, rep) = compile_c_objc_source_to_macho_bytes(
            src,
            None,
            &[],
            &[],
            "macos",
            "15.0",
            pref,
        )
        .expect("Expanded L2 GPU C99+ObjC compile failed");

        assert!(rep.ok);
        assert_eq!(rep.dead_static_functions_pruned, 1);
        assert_eq!(rep.objc_classes_registered, 1);
        assert_eq!(rep.globals_emitted, 2);
        // 2 C functions (`fill_packet`, `compute_full_suite`) + 2 explicit ObjC methods + 2 synthesized `@property` accessors = 6!
        assert_eq!(rep.functions_compiled, 6);
        assert_eq!(&obj[..4], &0xFEED_FACFu32.to_le_bytes());

        // Verify Mega-Batch Single-Dispatch + IEEE-754 `double`/`float`/`CGFloat` + `union` + `BLR` function pointers!
        let fp_union_src = r#"
            typedef union WordBits {
                long i;
                double d;
            } WordBits;

            static double g_bias = 2.5;

            static double mix_fp(double a, float b, int scale) {
                return (a * (double)b + g_bias) / (double)scale;
            }

            @interface GpuMathNode : NSObject
            @property (nonatomic, assign) CGFloat weight;
            - (double)evalWith:(double)x;
            @end

            @implementation GpuMathNode
            - (double)evalWith:(double)x {
                WordBits wb;
                wb.d = mix_fp(x, 1.5f, 2);
                self.weight += 0.25;
                if (wb.d > 1.0) {
                    return wb.d + self.weight;
                }
                return -wb.d;
            }
            @end

            double run_fp_mega_entry(long (*cb)(long), long v) {
                long stepped = cb(v);
                GpuMathNode *node = [GpuMathNode new];
                node.weight = 3.75;
                return [node evalWith:(double)stepped];
            }
        "#;

        let batch = [
            InMemoryMegaTu {
                raw_src: src,
                src_dir: None,
                include_dirs: &[],
                defines: &[],
            },
            InMemoryMegaTu {
                raw_src: fp_union_src,
                src_dir: None,
                include_dirs: &[],
                defines: &[],
            },
        ];
        let m_out = compile_c_objc_mega_batch_in_memory(&batch, "ios", "16.0", pref);
        assert_eq!(m_out.gpu_dispatches, 2);
        assert_eq!(m_out.objects.len(), 2);
        for res in m_out.objects {
            let (m_obj, m_rep) = res.expect("Mega-Batch TU compile failed");
            assert!(m_rep.ok);
            assert_eq!(&m_obj[..4], &0xFEED_FACFu32.to_le_bytes());
        }
    }

    #[test]
    fn test_real_c99_headers_safety_fence_and_compile_commands_parser() {
        let pref = GpuBackendPref::Auto;

        // 1) Pure C99 TU using `<stdint.h>`, `<stddef.h>`, `<stdbool.h>`, `<string.h>`, `<stdlib.h>`, `<math.h>`, `<assert.h>`,
        //    `__attribute__((pure))`, `register`, and an unused `extern` + variadic prototype in header pattern!
        let c99_real_src = r#"
            #include <stdint.h>
            #include <stddef.h>
            #include <stdbool.h>
            #include <stdlib.h>
            #include <string.h>
            #include <math.h>
            #include <assert.h>

            extern const unsigned char g_shared_lut[4];
            void unused_variadic_logger(const char *fmt, ...);

            __attribute__((pure))
            static inline double norm2d(register double x, register double y) {
                return sqrt(x * x + y * y);
            }

            const unsigned char g_shared_lut[4] = { 10, 20, 30, 40 };

            bool check_c99_unit(const char *a, const char *b, size_t n, double *out_len) {
                assert(a != NULL);
                void *tmp = malloc(n + 1);
                if (!tmp) {
                    return false;
                }
                memcpy(tmp, a, n);
                int cmp = memcmp(tmp, b, n);
                free(tmp);
                *out_len = norm2d(3, 4) + (double)g_shared_lut[1];
                return cmp == 0 && n <= SIZE_MAX;
            }
        "#;
        let (obj, rep) = compile_c_objc_source_to_macho_bytes(
            c99_real_src,
            None,
            &[],
            &[],
            "macos",
            "15.0",
            pref,
        )
        .expect("Pure C99 with standard headers should compile on GPU fast-lane");
        assert!(rep.ok);
        assert_eq!(&obj[..4], &0xFEED_FACFu32.to_le_bytes());

        // 2) Unwhitelisted Apple framework header `<UIKit/UIKit.h>` MUST strictly Fail-Open (`Err`)!
        let uikit_src = "#include <UIKit/UIKit.h>
int f(void) { return 1; }
";
        let uikit_err = compile_c_objc_source_to_macho_bytes(uikit_src, None, &[], &[], "ios", "16.0", pref);
        assert!(uikit_err.is_err());

        // 3) Variadic `printf("%d", x)` compiles natively via Darwin arm64 8B stack ABI, while `_Atomic` strictly Fail-Opens!
        let var_src = "#include <stdio.h>\nint f(int x) { return printf(\"%d\\n\", x); }\n";
        let var_ok = compile_c_objc_source_to_macho_bytes(var_src, None, &[], &[], "macos", "15.0", pref);
        assert!(var_ok.is_ok());
        let atomic_err = compile_c_objc_source_to_macho_bytes("_Atomic int g = 0;\nint f(void) { return g; }\n", None, &[], &[], "macos", "15.0", pref);
        assert!(atomic_err.is_err());

        // 4) Pure-Rust `compile_commands.json` parser + `-fobjc-arc` `.m` preflight skip!
        let cc_json = r#"[
            {
                "directory": "/tmp/proj/build",
                "file": "../src/fast_math.c",
                "output": "CMakeFiles/app.dir/fast_math.c.o",
                "command": "/opt/bin/ios-arm64-clang -DFOO=1 -I../include -O2 -c ../src/fast_math.c -o CMakeFiles/app.dir/fast_math.c.o"
            },
            {
                "directory": "/tmp/proj/build",
                "file": "../src/ViewController.m",
                "arguments": ["/opt/bin/ios-arm64-clang", "-fobjc-arc", "-fmodules", "-O2", "-c", "../src/ViewController.m", "-o", "CMakeFiles/app.dir/ViewController.m.o"]
            }
        ]"#;
        let parsed = load_hybrid_config_from_compile_commands(
            cc_json,
            None,
            None,
            None,
            "auto".to_string(),
            None,
            None,
        )
        .expect("compile_commands.json should parse cleanly");
        assert_eq!(parsed.platform, "ios");
        assert_eq!(parsed.tus.len(), 2);
        assert_eq!(classify_tu_preflight_skip(&parsed.tus[0]), None);
        assert_eq!(
            classify_tu_preflight_skip(&parsed.tus[1]),
            Some("objc_arc_or_modules")
        );
    }

    #[test]
    fn test_c99_function_pointers_vtables_variadics_and_compound_literals() {
        let src = r#"
            #include <stdint.h>
            #include <stdarg.h>
            #include <stdlib.h>

            #define WRAP_CALL(fn, a, ...) fn((a), ##__VA_ARGS__)
            #define PASTE_FN(a, b) a##_##b

            typedef int (*op_fn)(int, int);
            struct Pair { long a; long b; long c; };
            typedef struct Pair (*pair_fn)(struct Pair, long);

            struct VTable {
                uint32_t id;
                op_fn ops[3];
                void *(*alloc)(size_t);
                pair_fn xform;
            };

            static int my_add(int x, int y) { return x + y; }
            static int my_mul(int x, int y) { return x * y; }
            static struct Pair scale_pair(struct Pair p, long k) {
                return (struct Pair){ .a = p.a * k, .b = p.b * k, .c = p.c * k };
            }
            static struct Pair *g_seed = &(struct Pair){ 1, 2, 3 };

            op_fn pick_op(int which) {
                static op_fn table[2] = { [0] = my_add, [1] = PASTE_FN(my, mul) };
                return which ? table[1] : &my_add;
            }

            int sum_va(int n, ...) {
                va_list ap;
                va_start(ap, n);
                int s = 0;
                for (int i = 0; i < n; i++) s += va_arg(ap, int);
                va_end(ap);
                return s;
            }

            int entry_point(uint32_t id) {
                struct VTable vt = {
                    .id = id,
                    .ops = { [0] = my_add, [2] = my_mul },
                    .alloc = &malloc,
                    .xform = scale_pair,
                };
                if (vt.id > 100) goto bail;
                int v1 = pick_op(1)(6, 7);
                op_fn fp = vt.ops[0];
                int v2 = (*fp)(v1, WRAP_CALL(sum_va, 2, 10, 20));
                struct Pair p2 = vt.xform(*g_seed, 4);
                return v2 + (int)p2.c + (int)sizeof(__func__);
            bail:
                return -1;
            }
        "#;
        let (bytes, rep) = compile_c_objc_source_to_macho_bytes(
            src,
            None,
            &[],
            &[],
            "macos",
            "14.0",
            GpuBackendPref::Cpu,
        )
        .expect("FP + compound literal + variadic C99 should compile cleanly");
        assert!(bytes.len() > 512);
        assert_eq!(rep.functions_compiled, 6);
        assert!(rep.relocations_emitted >= 4);
    }

}
