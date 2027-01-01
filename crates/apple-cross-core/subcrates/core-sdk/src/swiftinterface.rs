// SPDX-License-Identifier: Apache-2.0
//! Zero-regex `.swiftinterface` rewriter for synthesizing Apple mobile/embedded
//! SDKs (`iOS`, `watchOS`, `tvOS`, `visionOS`, and their Simulators) from
//! Apple CLT `MacOSX.sdk` MacCatalyst/macOS Swift module interfaces.

use core_macho::constants::{VISIONOS_REALITYKIT_SWIFTUI_OVERLAY, VISIONOS_SWIFTUI_SPATIAL_OVERLAY};
use crate::tbd::strip_iossupport_and_flatten_versions;
use aho_corasick::AhoCorasick;
use memchr::memmem;
use std::collections::HashSet;
use std::sync::OnceLock;

const WRAPPER_MACRO_NAMES: &[&str] = &[
    "State",
    "Binding",
    "Environment",
    "StateObject",
    "ObservedObject",
    "EnvironmentObject",
    "FocusState",
    "AppStorage",
    "SceneStorage",
    "Namespace",
    "ScaledMetric",
    "GestureState",
    "Bindable",
    "FocusedValue",
    "FocusedBinding",
    "FocusedObject",
    "AccessibilityFocusState",
    "FetchRequest",
    "SectionedFetchRequest",
    "PhysicalMetric",
];

const UNSUPPORTED_EXP_FEATURES: &[&str] = &[
    "VariadicGenerics",
    "NestedProtocols",
    "GlobalActorInferenceCutoff",
    "ModuleInterfaceExportAs",
];

const AVAIL_KEYWORDS: &[&str] = &[
    "deprecated",
    "obsoleted",
    "introduced",
    "renamed",
    "unavailable",
    "message",
    "noasync",
    "anyAppleOS",
];

const GC_INPUT_EXCLUDES: &[&str] = &[
    "GCInputSteeringWheel",
    "GCInputShifter",
    "GCInputPedalAccelerator",
    "GCInputPedalBrake",
    "GCInputPedalClutch",
    "GCInputLeftPaddle",
    "GCInputRightPaddle",
];

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn gc_input_excludes_ac() -> &'static AhoCorasick {
    static AC: OnceLock<AhoCorasick> = OnceLock::new();
    AC.get_or_init(|| AhoCorasick::new(GC_INPUT_EXCLUDES).expect("valid GC_INPUT_EXCLUDES"))
}

fn xros_arview_ac() -> &'static AhoCorasick {
    static AC: OnceLock<AhoCorasick> = OnceLock::new();
    AC.get_or_init(|| {
        AhoCorasick::new([
            "ARMeshAnchor",
            "ARView",
            "__ARView",
            "ARViewDelegatePrivate",
            "__ARViewDelegatePrivate",
            "ARViewBase",
            "__ARViewBase",
        ])
        .expect("valid xros arview patterns")
    })
}

fn embedded_av_mk_ac() -> &'static AhoCorasick {
    static AC: OnceLock<AhoCorasick> = OnceLock::new();
    AC.get_or_init(|| {
        AhoCorasick::new([
            "AVCaption",
            "AVMutableCaption",
            "AVLegibleMediaOptionsMenuController",
            "AVCaptureEvent",
            "MKSelectionAccessory",
            "LookAroundPreview",
            "MKLookAround",
            "lookAroundViewer",
        ])
        .expect("valid embedded av/mk patterns")
    })
}

fn security_macos_types_ac() -> &'static AhoCorasick {
    static AC: OnceLock<AhoCorasick> = OnceLock::new();
    AC.get_or_init(|| {
        AhoCorasick::new([
            "Security::SecTask",
            "Security.SecTask",
            "Security::SecStaticCode",
            "Security.SecStaticCode",
            "Security::SecCode,",
            "Security.SecCode,",
        ])
        .expect("valid security macos type patterns")
    })
}

fn contains_word(haystack: &str, word: &str) -> bool {
    let hb = haystack.as_bytes();
    let wb = word.as_bytes();
    if wb.is_empty() || hb.len() < wb.len() {
        return false;
    }
    for idx in memmem::find_iter(hb, wb) {
        let left_ok = idx == 0 || !is_ident_char(hb[idx - 1]);
        let right_idx = idx + wb.len();
        let right_ok = right_idx == hb.len() || !is_ident_char(hb[right_idx]);
        if left_ok && right_ok {
            return true;
        }
    }
    false
}

pub fn ver_tuple(ver_str: &str) -> (u32, u32, u32) {
    let mut parts = [0u32; 3];
    let mut idx = 0;
    for p in ver_str.split('.') {
        if idx >= 3 {
            break;
        }
        if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(v) = p.parse::<u32>() {
                parts[idx] = v;
                idx += 1;
            
            }
        }
    }
    (parts[0], parts[1], parts[2])
}

fn format_ver_tuple(ver: (u32, u32, u32)) -> String {
    if ver.2 > 0 {
        format!("{}.{}.{}", ver.0, ver.1, ver.2)
    } else {
        format!("{}.{}", ver.0, ver.1)
    }
}

fn strip_quoted_strings(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        if in_str {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_str = false;
            }
            i += 1;
        } else if bytes[i] == b'"' {
            in_str = true;
            i += 1;
        } else {
            // Preserve UTF-8 safely
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn map_macos_to_ios_tuple(mac_ver_str: &str, avail_os: &str) -> (u32, u32, u32) {
    let (maj, min_, _patch) = ver_tuple(mac_ver_str);
    if avail_os == "visionOS" {
        if maj >= 26 {
            return (maj, min_, 0);
        }
        if maj >= 15 {
            return (2, 0, 0);
        }
        return (1, 0, 0);
    }
    if avail_os == "watchOS" {
        if maj >= 26 {
            return (maj, min_, 0);
        }
        if maj >= 11 {
            return (maj.saturating_sub(4), min_, 0).max((7, 0, 0));
        }
        return (9, 0, 0);
    }
    match maj {
        11 => (14, min_, 0),
        12 => (15, min_, 0),
        13 => (16, min_, 0),
        14 => (17, min_, 0),
        15 => (18, min_, 0),
        m if m >= 26 => (m, min_, 0),
        _ => (13, 0, 0),
    }
}

fn split_leading_attrs(line: &str) -> (&str, &str) {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i >= n || bytes[i] != b'@' {
        return ("", line);
    }
    while i < n && bytes[i] == b'@' {
        i += 1;
        if i >= n || !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            return ("", line);
        }
        while i < n && is_ident_char(bytes[i]) {
            i += 1;
        }
        if i < n && bytes[i] == b'(' {
            let mut depth = 1usize;
            i += 1;
            let mut in_str = false;
            while i < n && depth > 0 {
                let b = bytes[i];
                if in_str {
                    if b == b'\\' && i + 1 < n {
                        i += 2;
                        continue;
                    }
                    if b == b'"' {
                        in_str = false;
                    }
                } else if b == b'"' {
                    in_str = true;
                } else if b == b'(' {
                    depth += 1;
                } else if b == b')' {
                    depth -= 1;
                }
                i += 1;
            }
        }
        while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
    }
    (&line[..i], &line[i..])
}

fn is_pure_attr_line(line: &str) -> bool {
    let (attr_prefix, rest) = split_leading_attrs(line);
    let rest_s = rest.trim_start();
    !attr_prefix.trim().is_empty() && (rest_s.is_empty() || rest_s.starts_with("//"))
}

fn paren_delta_outside_strings(line: &str) -> i32 {
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut delta = 0i32;
    let mut i = 0;
    let mut in_str = false;
    while i < n {
        let b = bytes[i];
        if in_str {
            if b == b'\\' && i + 1 < n {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            break;
        }
        if b == b'"' {
            in_str = true;
        } else if b == b'(' {
            delta += 1;
        } else if b == b')' {
            delta -= 1;
        }
        i += 1;
    }
    delta
}

fn pop_preceding_attrs(out_lines: &mut Vec<String>) {
    while let Some(last) = out_lines.last() {
        if is_pure_attr_line(last) {
            out_lines.pop();
            continue;
        }
        if last.trim_end().ends_with(')') {
            let mut depth = 0i32;
            let mut idx = out_lines.len() as isize - 1;
            let mut matched = false;
            while idx >= 0 {
                let cur = &out_lines[idx as usize];
                depth += paren_delta_outside_strings(cur);
                if cur.trim_start().starts_with('@') && depth == 0 {
                    matched = true;
                    break;
                }
                if depth >= 0 {
                    break;
                }
                idx -= 1;
            }
            if matched {
                out_lines.truncate(idx as usize);
                continue;
            }
        }
        break;
    }
}

fn is_top_level_decl_start(line: &str) -> bool {
    let mut parts = line.split_whitespace();
    let Some(vis) = parts.next() else {
        return false;
    };
    if !matches!(
        vis,
        "public" | "internal" | "private" | "fileprivate" | "open" | "package"
    ) {
        return false;
    }
    let Some(kw) = parts.next() else {
        return false;
    };
    matches!(
        kw,
        "struct"
            | "class"
            | "enum"
            | "protocol"
            | "func"
            | "var"
            | "let"
            | "typealias"
            | "extension"
            | "actor"
            | "macro"
    )
}

fn has_swiftui_wrapper_macro_decl(line: &str) -> bool {
    let mut pos = 0;
    while let Some(rel) = line[pos..].find("macro") {
        let idx = pos + rel;
        let left_ok = idx == 0 || !is_ident_char(line.as_bytes()[idx - 1]);
        let after = idx + 5;
        let right_ok = after < line.len() && line.as_bytes()[after].is_ascii_whitespace();
        if left_ok && right_ok {
            let rest = line[after..].trim_start();
            let rest = rest.strip_prefix('`').unwrap_or(rest);
            let name_len = rest
                .bytes()
                .take_while(|&b| is_ident_char(b))
                .count();
            let name = &rest[..name_len];
            if WRAPPER_MACRO_NAMES.contains(&name) {
                return true;
            }
        }
        pos = after;
    }
    false
}

fn strip_swiftui_wrapper_macros(lines: Vec<String>) -> Vec<String> {
    let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());
    let n = lines.len();
    let mut i = 0;
    while i < n {
        let line = &lines[i];
        if line.trim_start().starts_with("//") || !has_swiftui_wrapper_macro_decl(line) {
            out_lines.push(line.clone());
            i += 1;
            continue;
        }
        let max_j = (i + 11).min(n - 1);
        let mut j = i;
        let mut seen_eq = false;
        let mut paren_depth = 0i32;
        while j <= max_j {
            let cur = &lines[j];
            if j > i {
                let s = cur.trim_start();
                if s.starts_with('}')
                    || s.starts_with("#endif")
                    || s.starts_with("#else")
                    || is_top_level_decl_start(cur)
                {
                    j -= 1;
                    break;
                }
            }
            if !seen_eq && strip_quoted_strings(cur).contains('=') {
                seen_eq = true;
                if let Some(eq_idx) = cur.find('=') {
                    paren_depth += paren_delta_outside_strings(&cur[eq_idx + 1..]);
                }
            } else if seen_eq {
                paren_depth += paren_delta_outside_strings(cur);
            }
            if seen_eq && paren_depth <= 0 {
                break;
            }
            j += 1;
        }
        let end_idx = j.min(n - 1);
        let joined = lines[i..=end_idx].join("\n");
        if joined.contains("SwiftUIMacros") || joined.contains("externalMacro") {
            pop_preceding_attrs(&mut out_lines);
            i = end_idx + 1;
            continue;
        }
        out_lines.push(line.clone());
        i += 1;
    }
    out_lines
}

fn scan_braces_outside_strings(line: &str) -> Vec<u8> {
    let mut braces = Vec::new();
    let bytes = line.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    let mut in_str = false;
    let mut in_block_comment = false;
    while i < n {
        let b = bytes[i];
        if in_block_comment {
            if b == b'*' && i + 1 < n && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_str {
            if b == b'\\' && i + 1 < n {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            break;
        }
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'"' {
            in_str = true;
        } else if b == b'{' || b == b'}' {
            braces.push(b);
        }
        i += 1;
    }
    braces
}

fn sanitize_swift_module_flags(flags: &str) -> String {
    let mut s = flags.to_string();
    // Strip unsupported experimental features
    for feat in UNSUPPORTED_EXP_FEATURES {
        loop {
            let needle = "-enable-experimental-feature";
            let mut found_range: Option<(usize, usize)> = None;
            let mut cursor = 0;
            while let Some(rel) = s[cursor..].find(needle) {
                let start = cursor + rel;
                let after = start + needle.len();
                let ws = s[after..]
                    .bytes()
                    .take_while(|b| b.is_ascii_whitespace())
                    .count();
                if ws > 0 && s[after + ws..].starts_with(feat) {
                    let end = after + ws + feat.len();
                    if end == s.len() || !is_ident_char(s.as_bytes()[end]) {
                        let lead_start = s[..start]
                            .trim_end_matches(|c: char| c.is_ascii_whitespace())
                            .len();
                        found_range = Some((lead_start, end));
                        break;
                    }
                }
                cursor = after;
            }
            if let Some((a, b)) = found_range {
                s.replace_range(a..b, "");
            } else {
                break;
            }
        }
    }

    // Replace `-enable-experimental-feature NonEscapableTypes` -> `NonescapableTypes`
    s = s.replace(
        "-enable-experimental-feature NonEscapableTypes",
        "-enable-experimental-feature NonescapableTypes",
    );

    // Replace standalone `-O` with `-Onone` unless `-parse-stdlib` present
    if !s.contains("-parse-stdlib") {
        let mut out = String::with_capacity(s.len() + 8);
        let bytes = s.as_bytes();
        let n = bytes.len();
        let mut i = 0;
        while i < n {
            if bytes[i] == b'-'
                && i + 1 < n
                && bytes[i + 1] == b'O'
                && (i == 0 || bytes[i - 1].is_ascii_whitespace())
                && (i + 2 == n || bytes[i + 2].is_ascii_whitespace())
            {
                out.push_str("-Onone");
                i += 2;
            } else {
                let ch = s[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        s = out;
    }
    s
}

fn strip_flag_with_arg(flags: &str, flag_name: &str) -> String {
    let mut s = flags.to_string();
    loop {
        let mut found: Option<(usize, usize)> = None;
        let mut cursor = 0;
        while let Some(rel) = s[cursor..].find(flag_name) {
            let start = cursor + rel;
            if start > 0 && s.as_bytes()[start - 1].is_ascii_whitespace() {
                let after = start + flag_name.len();
                let ws = s[after..]
                    .bytes()
                    .take_while(|b| b.is_ascii_whitespace())
                    .count();
                if ws > 0 {
                    let arg_start = after + ws;
                    let arg_len = s[arg_start..]
                        .bytes()
                        .take_while(|b| !b.is_ascii_whitespace())
                        .count();
                    if arg_len > 0 {
                        let lead = s[..start]
                            .trim_end_matches(|c: char| c.is_ascii_whitespace())
                            .len();
                        found = Some((lead, arg_start + arg_len));
                        break;
                    }
                }
            }
            cursor = start + flag_name.len();
        }
        if let Some((a, b)) = found {
            s.replace_range(a..b, "");
        } else {
            break;
        }
    }
    s
}

fn rewrite_target_in_flags(
    flags: &str,
    out_arch: &str,
    llvm_sys: &str,
    fallback_ver: &str,
    env_suffix: &str,
    min_floor: (u32, u32, u32),
) -> (String, usize) {
    let mut out = String::with_capacity(flags.len() + 32);
    let mut count = 0usize;
    let mut cursor = 0;
    let needle = "-target";

    while let Some(rel) = flags[cursor..].find(needle) {
        let start = cursor + rel;
        let after = start + needle.len();
        if after >= flags.len() {
            break;
        }
        let sep_byte = flags.as_bytes()[after];
        let val_start = if sep_byte == b'=' {
            after + 1
        } else if sep_byte.is_ascii_whitespace() {
            let ws = flags[after..]
                .bytes()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
            after + ws
        } else {
            out.push_str(&flags[cursor..after]);
            cursor = after;
            continue;
        };

        let tok_len = flags[val_start..]
            .bytes()
            .take_while(|b| !b.is_ascii_whitespace())
            .count();
        let tok = &flags[val_start..val_start + tok_len];

        if let Some(apple_idx) = tok.find("-apple-") {
            let after_apple = &tok[apple_idx + "-apple-".len()..];
            let os_list = ["macosx", "macos", "ios", "tvos", "watchos", "xros"];
            if let Some(&os_name) = os_list.iter().find(|&&o| after_apple.starts_with(o)) {
                let rem = &after_apple[os_name.len()..];
                let ver_len = rem
                    .bytes()
                    .take_while(|&b| b.is_ascii_digit() || b == b'.')
                    .count();
                let ver = rem[..ver_len].trim_end_matches('.');
                let tail = &rem[ver_len..];
                if tail.is_empty() || tail == "-macabi" || tail == "-simulator" {
                    let eff_ver = if os_name != llvm_sys
                        || ver.is_empty()
                        || ver_tuple(ver) < min_floor
                    {
                        fallback_ver
                    } else {
                        ver
                    };
                    out.push_str(&flags[cursor..val_start]);
                    out.push_str(out_arch);
                    out.push_str("-apple-");
                    out.push_str(llvm_sys);
                    out.push_str(eff_ver);
                    out.push_str(env_suffix);
                    count += 1;
                    cursor = val_start + tok_len;
                    continue;
                }
            }
        }
        out.push_str(&flags[cursor..val_start + tok_len]);
        cursor = val_start + tok_len;
    }
    out.push_str(&flags[cursor..]);
    (out, count)
}

fn find_os_ver_token(text: &str, os_name: &str) -> Option<(usize, usize, String)> {
    let bytes = text.as_bytes();
    let mut cursor = 0;
    while let Some(rel) = text[cursor..].find(os_name) {
        let start = cursor + rel;
        let left_ok = start == 0 || !is_ident_char(bytes[start - 1]);
        let after_os = start + os_name.len();
        if left_ok && after_os < bytes.len() && bytes[after_os].is_ascii_whitespace() {
            let ws = text[after_os..]
                .bytes()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
            let v_start = after_os + ws;
            if v_start < bytes.len() && bytes[v_start].is_ascii_digit() {
                let mut v_end = v_start;
                while v_end < bytes.len()
                    && (bytes[v_end].is_ascii_digit() || bytes[v_end] == b'.')
                {
                    v_end += 1;
                }
                while v_end > v_start && bytes[v_end - 1] == b'.' {
                    v_end -= 1;
                }
                let right_ok = v_end == bytes.len() || !is_ident_char(bytes[v_end]);
                if right_ok {
                    return Some((start, v_end, text[v_start..v_end].to_string()));
                }
            }
        }
        cursor = after_os;
    }
    None
}

fn for_each_available_attr<F>(text: &str, mut f: F) -> String
where
    F: FnMut(&str) -> String,
{
    let needle = "@available(";
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    while let Some(rel) = text[cursor..].find(needle) {
        let start = cursor + rel;
        let inner_start = start + needle.len();
        let bytes = text.as_bytes();
        let mut i = inner_start;
        let mut in_str = false;
        let mut found_close = None;
        while i < bytes.len() {
            let b = bytes[i];
            if in_str {
                if b == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    in_str = false;
                }
            } else if b == b'"' {
                in_str = true;
            } else if b == b'(' {
                // Nested parens not valid in simple @available(...)
                break;
            } else if b == b')' {
                found_close = Some(i);
                break;
            }
            i += 1;
        }
        if let Some(close_idx) = found_close {
            out.push_str(&text[cursor..start]);
            let inner = &text[inner_start..close_idx];
            out.push_str(&f(inner));
            cursor = close_idx + 1;
        } else {
            out.push_str(&text[cursor..inner_start]);
            cursor = inner_start;
        }
    }
    out.push_str(&text[cursor..]);
    out
}

fn has_star_wildcard(stripped: &str) -> bool {
    stripped.split(',').any(|p| p.trim() == "*")
}

fn is_os_unavail_inner(stripped: &str, avail_os: &str) -> bool {
    let trimmed = stripped.trim_start();
    if let Some(rest) = trimmed.strip_prefix(avail_os) {
        let rest_t = rest.trim_start();
        if rest_t.starts_with(',') && contains_word(rest_t, "unavailable") {
            return true;
        }
    }
    false
}

type ScopeAvailEntry = (bool, Option<(u32, u32, u32)>);

fn normalize_ios_availability(lines: Vec<String>, avail_os: &str) -> Vec<String> {
    let mut scope_stack: Vec<ScopeAvailEntry> = Vec::new();
    let mut pending_attrs: Vec<String> = Vec::new();
    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    let floor_tuple = match avail_os {
        "visionOS" => (1, 0, 0),
        "watchOS" => (9, 0, 0),
        _ => (13, 0, 0),
    };

    let rewrite_attr_text =
        |text: &str, eff_base_min: Option<(u32, u32, u32)>| -> (String, Option<(u32, u32, u32)>) {
            let mut best_min = eff_base_min;
            let rewritten = for_each_available_attr(text, |inner| {
                let stripped = strip_quoted_strings(inner);
                if !has_star_wildcard(&stripped) {
                    return format!("@available({inner})");
                }
                if AVAIL_KEYWORDS.iter().any(|kw| contains_word(&stripped, kw)) {
                    return format!("@available({inner})");
                }
                if contains_word(&stripped, avail_os) {
                    return format!("@available({inner})");
                }

                let (mapped, target_os_key) = if (avail_os == "iOS" || avail_os == "tvOS")
                    && find_os_ver_token(&stripped, "macCatalyst").is_some()
                {
                    let (_, _, v) = find_os_ver_token(&stripped, "macCatalyst").unwrap();
                    (ver_tuple(&v), "macCatalyst")
                } else if let Some((_, _, v)) = find_os_ver_token(&stripped, "macOS") {
                    (map_macos_to_ios_tuple(&v, avail_os), "macOS")
                } else if let Some((_, _, v)) = find_os_ver_token(&stripped, "iOS") {
                    let (ios_maj, ios_min, _) = ver_tuple(&v);
                    let mapped_v = if avail_os == "visionOS" {
                        if ios_maj >= 26 {
                            (ios_maj, ios_min, 0)
                        } else if ios_maj >= 18 {
                            (2, 0, 0)
                        } else {
                            (1, 0, 0)
                        }
                    } else if avail_os == "watchOS" {
                        if ios_maj >= 26 {
                            (ios_maj, ios_min, 0)
                        } else {
                            (ios_maj.saturating_sub(7), ios_min, 0).max((9, 0, 0))
                        }
                    } else {
                        (ios_maj, ios_min, 0)
                    };
                    (mapped_v, "iOS")
                } else {
                    return format!("@available({inner})");
                };

                let mut eff_tuple = mapped.max(floor_tuple);
                if let Some(bm) = eff_base_min {
                    eff_tuple = eff_tuple.max(bm);
                }
                if best_min.is_none_or(|b| eff_tuple > b) {
                    best_min = Some(eff_tuple);
                }

                if let Some((_s, e, _)) = find_os_ver_token(inner, target_os_key) {
                    let os_clause = format!(", {avail_os} {}", format_ver_tuple(eff_tuple));
                    let mut new_inner = String::with_capacity(inner.len() + os_clause.len());
                    new_inner.push_str(&inner[..e]);
                    new_inner.push_str(&os_clause);
                    new_inner.push_str(&inner[e..]);
                    format!("@available({new_inner})")
                } else {
                    format!("@available({inner})")
                }
            });
            (rewritten, best_min)
        };

    for line in lines {
        let stripped_line = line.trim();
        if stripped_line.is_empty()
            || stripped_line.starts_with("//")
            || stripped_line.starts_with("#if")
            || stripped_line.starts_with("#else")
            || stripped_line.starts_with("#elseif")
            || stripped_line.starts_with("#endif")
        {
            result.append(&mut pending_attrs);
            result.push(line);
            continue;
        }

        let (attr_prefix, rest) = split_leading_attrs(&line);
        let rest_stripped = rest.trim_start();
        if !attr_prefix.trim().is_empty()
            && (rest_stripped.is_empty() || rest_stripped.starts_with("//"))
        {
            pending_attrs.push(line);
            continue;
        }

        let mut group_ios_unavail = false;
        let mut group_explicit_ios: Option<(u32, u32, u32)> = None;

        let mut inspect_group_text = |gt: &str| {
            let _ = for_each_available_attr(gt, |inner| {
                let s_inner = strip_quoted_strings(inner);
                if is_os_unavail_inner(&s_inner, avail_os) {
                    group_ios_unavail = true;
                } else {
                    if has_star_wildcard(&s_inner) && !AVAIL_KEYWORDS.iter().any(|kw| contains_word(&s_inner, kw)) {                    if let Some((_, _, v)) = find_os_ver_token(&s_inner, avail_os) {
                        let vt = ver_tuple(&v);
                        if group_explicit_ios.is_none_or(|cur| vt > cur) {
                            group_explicit_ios = Some(vt);
                        }
                    
                    }
                    }
                }
                String::new()
            });
        };

        for pl in &pending_attrs {
            inspect_group_text(pl);
        }
        if !attr_prefix.trim().is_empty() {
            inspect_group_text(attr_prefix);
        }

        let enc_unavail = scope_stack.iter().any(|(u, _)| *u);
        let enc_min_ios = scope_stack.iter().filter_map(|(_, m)| *m).max();
        let eff_unavail = enc_unavail || group_ios_unavail;
        let eff_base_min = match (enc_min_ios, group_explicit_ios) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let mut decl_min_ios = eff_base_min;

        let mut new_attr_prefix = attr_prefix.to_string();
        if !eff_unavail && (!pending_attrs.is_empty() || !attr_prefix.trim().is_empty()) {
            let mut new_pending = Vec::with_capacity(pending_attrs.len());
            for pl in &pending_attrs {
                let (rw, next_min) = rewrite_attr_text(pl, decl_min_ios);
                decl_min_ios = next_min;
                new_pending.push(rw);
            }
            pending_attrs = new_pending;
            if !attr_prefix.trim().is_empty() {
                let (rw, next_min) = rewrite_attr_text(attr_prefix, decl_min_ios);
                decl_min_ios = next_min;
                new_attr_prefix = rw;
            }
        }

        result.append(&mut pending_attrs);
        let full_line = format!("{new_attr_prefix}{rest}");
        let braces = scan_braces_outside_strings(&line);
        result.push(full_line);

        for br in braces {
            if br == b'{' {
                scope_stack.push((eff_unavail, decl_min_ios));
            } else if br == b'}' {
                scope_stack.pop();
            }
        }
    }

    result.append(&mut pending_attrs);
    result
}

fn parse_orig_defined_in(line: &str) -> Option<(&str, &str, &str, &str)> {
    let trimmed_start = line.trim_start();
    let indent_len = line.len() - trimmed_start.len();
    let indent = &line[..indent_len];
    let rest = trimmed_start.strip_prefix("@_originallyDefinedIn(")?;
    let inner = rest.trim_end().strip_suffix(')')?.trim();
    let after_mod = inner.strip_prefix("module:")?.trim_start();
    let after_q1 = after_mod.strip_prefix('"')?;
    let q2 = after_q1.find('"')?;
    let mod_name = &after_q1[..q2];
    let after_q2 = after_q1[q2 + 1..].trim_start().strip_prefix(',')?.trim();
    let mut parts = after_q2.split_whitespace();
    let os_name = parts.next()?;
    let ver_str = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if !os_name.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    if ver_str.is_empty() || !ver_str.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    Some((indent, mod_name, os_name, ver_str))
}

fn parse_ver_pair(ver_str: &str) -> (u32, u32) {
    let (a, b, _) = ver_tuple(ver_str);
    (a, b)
}

fn ensure_originally_defined_in_for_os(lines: Vec<String>, avail_os: &str) -> Vec<String> {
    let (default_intro, target_ver_str, target_ver_tup) = match avail_os {
        "tvOS" => ("13.0", "18.0", (18u32, 0u32)),
        "watchOS" => ("6.0", "11.0", (11u32, 0u32)),
        "visionOS" => ("1.0", "2.0", (2u32, 0u32)),
        _ => return lines,
    };

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 16);
    let mut brace_depth: i32 = 0;
    let mut ext_avail_line_idx: Option<usize> = None;
    let mut i = 0;
    let n = lines.len();

    while i < n {
        let Some((indent_s, mod_s, _, _)) = parse_orig_defined_in(&lines[i]) else {
            let ln = &lines[i];
            let t = ln.trim_start();
            if brace_depth == 0
                && (t.starts_with("extension ")
                    || t.starts_with("public extension ")
                    || t.starts_with("extension\t"))
            {
                ext_avail_line_idx = None;
                let mut k = out.len();
                while k > 0 && out[k - 1].trim_start().starts_with('@') {
                    k -= 1;
                    if out[k].contains("@available(")
                        && out[k].contains(", *)")
                        && !out[k].contains("unavailable")
                    {
                        ext_avail_line_idx = Some(k);
                        break;
                    }
                }
            }
            brace_depth += ln.bytes().filter(|&b| b == b'{').count() as i32
                - ln.bytes().filter(|&b| b == b'}').count() as i32;
            if brace_depth <= 0 {
                brace_depth = 0;
                ext_avail_line_idx = None;
            }
            out.push(ln.clone());
            i += 1;
            continue;
        };

        let indent = indent_s.to_string();
        let mod_name = mod_s.to_string();
        let mut block: Vec<String> = Vec::new();
        let mut seen_oses: HashSet<String> = HashSet::new();
        let mut back_indices: Vec<usize> = Vec::new();
        let mut k = out.len();
        while k > 0 && out[k - 1].trim_start().starts_with('@') {
            k -= 1;
            back_indices.push(k);
        }
        back_indices.reverse();

        while i < n {
            if let Some((_, _, cur_os, _)) = parse_orig_defined_in(&lines[i]) {
                seen_oses.insert(cur_os.to_string());
                block.push(lines[i].clone());
                i += 1;
            } else if lines[i].trim_start().starts_with('@') {
                block.push(lines[i].clone());
                i += 1;
            } else {
                break;
            }
        }

        let avail_only: Vec<String> = back_indices
            .iter()
            .map(|&idx| out[idx].clone())
            .chain(block.iter().cloned())
            .filter(|ln| ln.contains("@available") && !ln.contains("@_originallyDefinedIn"))
            .collect();

        let unavail_pat = format!("{avail_os}, unavailable");
        let has_unavail = avail_only.iter().any(|ln| ln.contains(&unavail_pat));
        let mut os_avail_matches: Vec<(u32, u32)> = Vec::new();
        for aln in &avail_only {
            if !aln.contains("unavailable") {
                if let Some((_, _, v)) = find_os_ver_token(aln, avail_os) {
                    os_avail_matches.push(parse_ver_pair(&v));
                
                }
            }
        }

        if has_unavail {
            block.retain(|bln| {
                !matches!(parse_orig_defined_in(bln), Some((_, _, o, _)) if o == avail_os)
            });
            out.extend(block);
            continue;
        }

        if os_avail_matches.is_empty() {
            let mut patched_avail = false;
            for &idx_o in &back_indices {
                if out[idx_o].contains("@available(")
                    && out[idx_o].contains(", *)")
                    && !out[idx_o].contains("unavailable")
                {
                    out[idx_o] = out[idx_o].replacen(
                        ", *)",
                        &format!(", {avail_os} {default_intro}, *)"),
                        1,
                    );
                    patched_avail = true;
                    break;
                }
            }
            if !patched_avail {
                for bln in &mut block {
                    if bln.contains("@available(")
                        && bln.contains(", *)")
                        && !bln.contains("unavailable")
                    {
                        *bln = bln.replacen(
                            ", *)",
                            &format!(", {avail_os} {default_intro}, *)"),
                            1,
                        );
                        patched_avail = true;
                        break;
                    }
                }
            }
            if !patched_avail {
                block.insert(0, format!("{indent}@available({avail_os} {default_intro}, *)"));
            }
            os_avail_matches.push(parse_ver_pair(default_intro));
        }

        if brace_depth > 0 {
            if let Some(ext_idx) = ext_avail_line_idx {
                if find_os_ver_token(&out[ext_idx], avail_os).is_none() && out[ext_idx].contains(", *)") {
                    out[ext_idx] = out[ext_idx].replacen(
                        ", *)",
                        &format!(", {avail_os} {default_intro}, *)"),
                        1,
                    );
                
                }
            }
        }

        let padded_intro = *os_avail_matches.iter().min().unwrap();
        let mut cleaned_block: Vec<String> = Vec::with_capacity(block.len() + 1);
        let mut kept_avail_os = false;
        for bln in block {
            if let Some((_, _, o, v)) = parse_orig_defined_in(&bln) {
                if o == avail_os {
                    if parse_ver_pair(v) <= padded_intro {
                        continue;
                    }
                    kept_avail_os = true;
                
                }
            }
            cleaned_block.push(bln);
        }
        let mut block = cleaned_block;

        if !kept_avail_os
            && padded_intro < target_ver_tup
            && (seen_oses.contains("iOS") || seen_oses.contains("macOS"))
        {
            let mut last_orig_idx = 0usize;
            for (idx_b, bln) in block.iter().enumerate() {
                if parse_orig_defined_in(bln).is_some() {
                    last_orig_idx = idx_b;
                }
            }
            let insert_pos = (last_orig_idx + 1).min(block.len());
            block.insert(
                insert_pos,
                format!(
                    "{indent}@_originallyDefinedIn(module: \"{mod_name}\", {avail_os} {target_ver_str})"
                ),
            );
        }

        out.extend(block);
    }
    out
}

fn strip_back_deployed(line: &str) -> String {
    if !line.contains("@backDeployed") {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0;
    while let Some(rel) = line[cursor..].find("@backDeployed") {
        let start = cursor + rel;
        let after = start + "@backDeployed".len();
        let ws = line[after..]
            .bytes()
            .take_while(|b| b.is_ascii_whitespace())
            .count();
        if after + ws < line.len() && line.as_bytes()[after + ws] == b'(' {
            if let Some(close_rel) = line[after + ws + 1..].find(')') {
                let mut end = after + ws + 1 + close_rel + 1;
                while end < line.len() && line.as_bytes()[end].is_ascii_whitespace() {
                    end += 1;
                }
                out.push_str(&line[cursor..start]);
                cursor = end;
                continue;
            
            }
        }
        out.push_str(&line[cursor..after]);
        cursor = after;
    }
    out.push_str(&line[cursor..]);
    out
}

fn strip_os_unavailable_attr(line: &str, os_name: &str) -> String {
    if !line.contains("@available") || !line.contains("unavailable") {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0;
    while let Some(rel) = line[cursor..].find("@available(") {
        let start = cursor + rel;
        let inner_start = start + "@available(".len();
        if let Some(close_rel) = line[inner_start..].find(')') {
            let inner = &line[inner_start..inner_start + close_rel];
            if is_os_unavail_inner(inner, os_name) {
                let mut end = inner_start + close_rel + 1;
                while end < line.len() && line.as_bytes()[end].is_ascii_whitespace() {
                    end += 1;
                }
                out.push_str(&line[cursor..start]);
                cursor = end;
                continue;
            }
        }
        out.push_str(&line[cursor..inner_start]);
        cursor = inner_start;
    }
    out.push_str(&line[cursor..]);
    out
}

fn align_watch8_in_line(line: &str) -> String {
    if !line.contains("@available(") || !line.contains("watchOS") {
        return line.to_string();
    }
    for_each_available_attr(line, |inner| {
        if let Some((_, _, ios_v)) = find_os_ver_token(inner, "iOS") {
            let (ios_maj, ios_min, _) = ver_tuple(&ios_v);
            if (17..=18).contains(&ios_maj) {
                if let Some((ws, we, wv)) = find_os_ver_token(inner, "watchOS") {
                    let (wmaj, _, _) = ver_tuple(&wv);
                    if (1..=8).contains(&wmaj) {
                        let new_wmaj = (ios_maj.saturating_sub(7)).max(10);
                        let mut new_inner = String::with_capacity(inner.len() + 4);
                        new_inner.push_str(&inner[..ws]);
                        new_inner.push_str(&format!("watchOS {new_wmaj}.{ios_min}"));
                        new_inner.push_str(&inner[we..]);
                        return format!("@available({new_inner})");
                    }
                
                }
            }
        }
        format!("@available({inner})")
    })
}

fn starts_with_word(s: &str, prefix: &str) -> bool {
    if let Some(rest) = s.strip_prefix(prefix) {
        rest.is_empty() || !is_ident_char(rest.as_bytes()[0])
    } else {
        false
    }
}

fn is_skipped_extension_header(line: &str, llvm_sys: &str) -> bool {
    let trimmed = line.trim_start();
    if let Some(after_ext) = trimmed.strip_prefix("extension") {
        if after_ext.starts_with(|c: char| c.is_ascii_whitespace()) {
            let target = after_ext.trim_start();
            if starts_with_word(target, "NSControl.ControlSize")
                || starts_with_word(target, "Foundation.Process")
                || starts_with_word(target, "Foundation::Process")
                || starts_with_word(target, "XPC.XPCPeerRequirement")
                || starts_with_word(target, "XPC::XPCPeerRequirement")
            {
                return true;
            }
            if llvm_sys == "xros"
                && (target.starts_with("ARKit.AR") || target.starts_with("ARKit::AR"))
            {
                let rest = if let Some(r) = target.strip_prefix("ARKit.AR") {
                    r
                } else {
                    target.strip_prefix("ARKit::AR").unwrap_or("")
                };
                if rest
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_uppercase())
                {
                    return true;
                }
            }
        
        }
    }

    let hb = line.as_bytes();
    if llvm_sys == "xros" && xros_arview_ac().is_match(hb) {
        for m in xros_arview_ac().find_overlapping_iter(hb) {
            if m.pattern().as_usize() == 0 {
                return true;
            }
            let left_ok = m.start() == 0 || !is_ident_char(hb[m.start() - 1]);
            let right_ok = m.end() == hb.len() || !is_ident_char(hb[m.end()]);
            if left_ok && right_ok {
                return true;
            }
        }
    }

    if gc_input_excludes_ac().is_match(hb) {
        for m in gc_input_excludes_ac().find_iter(hb) {
            let left_ok = m.start() == 0 || !is_ident_char(hb[m.start() - 1]);
            let right_ok = m.end() == hb.len() || !is_ident_char(hb[m.end()]);
            if left_ok && right_ok {
                return true;
            }
        }
    }

    if matches!(llvm_sys, "watchos" | "tvos" | "xros") {
        for m in embedded_av_mk_ac().find_iter(hb) {
            match m.pattern().as_usize() {
                0..=3 => return true,
                4 if llvm_sys == "watchos" => return true,
                5..=7 if matches!(llvm_sys, "watchos" | "tvos") => return true,
                _ => {}
            }
        }
    }

    false
}

fn is_swiftui_uiview_rep_extension(trimmed: &str) -> bool {
    let Some(after_ext) = trimmed.strip_prefix("extension") else {
        return false;
    };
    if !after_ext.starts_with(|c: char| c.is_ascii_whitespace()) {
        return false;
    }
    let mut rest = after_ext.trim_start();
    if let Some(r) = rest.strip_prefix("SwiftUI.") {
        rest = r;
    } else if let Some(r) = rest.strip_prefix("SwiftUI::") {
        rest = r;
    }
    for name in ["UIViewControllerRepresentable", "UIViewRepresentable"] {
        if let Some(after) = rest.strip_prefix(name) {
            if after.is_empty() || !is_ident_char(after.as_bytes()[0]) {
                return true;
            
            }
        }
    }
    false
}

fn parse_swift_flags_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    let indent_len = line.len() - trimmed.len();
    let after_slashes = trimmed.strip_prefix("//")?.trim_start();
    let kw_end = if after_slashes.starts_with("swift-module-flags-ignorable:") {
        "swift-module-flags-ignorable:".len()
    } else if after_slashes.starts_with("swift-module-flags:") {
        "swift-module-flags:".len()
    } else {
        return None;
    };
    let prefix_len = indent_len + (line.len() - indent_len - after_slashes.len()) + kw_end;
    Some((&line[..prefix_len], &line[prefix_len..]))
}

/// Rewrite a MacCatalyst/macOS `.swiftinterface` header for iOS, watchOS, tvOS,
/// visionOS, or their Simulators. Output is strictly pure LF (`\n`).
#[allow(clippy::too_many_arguments)]
pub fn rewrite_swiftinterface_for_ios(
    content: &str,
    out_arch: &str,
    ios_version: &str,
    simulator: bool,
    min_ios_version: &str,
    llvm_sys: &str,
    avail_os: &str,
    fw_stem: &str,
) -> String {
    let normalized: std::borrow::Cow<'_, str> = if memchr::memchr(b'\r', content.as_bytes()).is_some() {
        std::borrow::Cow::Owned(content.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        std::borrow::Cow::Borrowed(content)
    };

    let env_suffix = if simulator { "-simulator" } else { "" };
    let fallback_ver = if ios_version.is_empty() {
        min_ios_version
    } else {
        ios_version
    };
    let min_floor = match llvm_sys {
        "xros" => (1, 0, 0),
        "watchos" => (9, 0, 0),
        _ => (13, 0, 0),
    };

    let approx_lines = memchr::memchr_iter(b'\n', normalized.as_bytes()).count() + 17;
    let mut out_lines: Vec<String> = Vec::with_capacity(approx_lines);
    let mut skip_ext = false;
    let mut skip_brace_depth: i32 = 0;

    #[inline]
    fn brace_delta_fast(bytes: &[u8]) -> i32 {
        let mut d = 0i32;
        for pos in memchr::memchr2_iter(b'{', b'}', bytes) {
            if bytes[pos] == b'{' {
                d += 1;
            } else {
                d -= 1;
            }
        }
        d
    }

    for line in normalized.lines() {
        if skip_ext {
            skip_brace_depth += brace_delta_fast(line.as_bytes());
            if skip_brace_depth <= 0 {
                skip_ext = false;
            }
            continue;
        }

        if is_skipped_extension_header(line, llvm_sys) {
            pop_preceding_attrs(&mut out_lines);
            skip_brace_depth = brace_delta_fast(line.as_bytes());
            if skip_brace_depth > 0 {
                skip_ext = true;
            }
            continue;
        }

        if line.contains("NSControl.ControlSize") {
            let t = line.trim_start();
            if t.starts_with("public ") && t.contains("init") && t.contains('(') {
                pop_preceding_attrs(&mut out_lines);
                continue;
            }
        }

        if memchr::memchr(b'{', line.as_bytes()).is_none()
            && security_macos_types_ac().is_match(line.as_bytes())
        {
            pop_preceding_attrs(&mut out_lines);
            continue;
        }

        if let Some((prefix, flags_raw)) = parse_swift_flags_line(line) {
            let (mut flags, count) = rewrite_target_in_flags(
                flags_raw,
                out_arch,
                llvm_sys,
                fallback_ver,
                env_suffix,
                min_floor,
            );
            if count == 0 && !prefix.contains("-ignorable") {
                flags = format!(" -target {out_arch}-apple-{llvm_sys}{fallback_ver}{env_suffix}{flags}");
            }
            flags = strip_flag_with_arg(&flags, "-target-arch-variant");
            flags = strip_flag_with_arg(&flags, "-target-variant");
            flags = sanitize_swift_module_flags(&flags);
            flags = strip_iossupport_and_flatten_versions(&flags);
            out_lines.push(format!("{prefix}{flags}"));
        } else {
            out_lines.push(line.to_string());
        }
    }

    out_lines = strip_swiftui_wrapper_macros(out_lines);

    if matches!(llvm_sys, "watchos" | "tvos" | "xros")
        && memchr::memmem::find(normalized.as_bytes(), b"@backDeployed").is_some()
    {
        for ln in &mut out_lines {
            if ln.contains("@backDeployed") {
                *ln = strip_back_deployed(ln);
            }
        }
    }

    if llvm_sys == "watchos" && fw_stem == "SwiftUI" {
        let mut joined = collapse_watchos_nav_bar_getter(&out_lines.join("\n"));
        if !joined.contains("import WatchKit") {
            joined = joined.replacen(
                "import Swift\n",
                "import Swift\n@_exported import WatchKit\n",
                1,
            );
        }
        out_lines = joined.lines().map(|s| s.to_string()).collect();
    }

    if llvm_sys == "watchos" {
        let mut fixed_w = Vec::with_capacity(out_lines.len());
        let mut recent_ios_unavail = false;
        for mut ln in out_lines {
            let s_ln = ln.trim().to_string();
            if s_ln.contains("@available(") && is_os_unavail_inner(&s_ln.replace("@available(", ""), "iOS") {
                recent_ios_unavail = true;
            }
            if fw_stem == "UIKit" && !recent_ios_unavail {
                ln = strip_os_unavailable_attr(&ln, "watchOS");
            } else if fw_stem == "SwiftUI" && is_swiftui_uiview_rep_extension(&s_ln) {
                fixed_w.push("@available(watchOS, unavailable)".to_string());
            }
            ln = align_watch8_in_line(&ln);
            if !s_ln.is_empty() && !s_ln.starts_with('@') {
                recent_ios_unavail = false;
            }
            if !ln.trim().is_empty() {
                fixed_w.push(ln);
            }
        }
        out_lines = fixed_w;
    }

    if llvm_sys == "tvos" && fw_stem == "UIKit" {
        let mut fixed_tv = Vec::with_capacity(out_lines.len());
        let mut recent_ios_unavail = false;
        for mut ln in out_lines {
            let s_ln = ln.trim().to_string();
            if s_ln.contains("@available(") && is_os_unavail_inner(&s_ln.replace("@available(", ""), "iOS") {
                recent_ios_unavail = true;
            }
            if !recent_ios_unavail {
                ln = strip_os_unavailable_attr(&ln, "tvOS");
            }
            if !s_ln.is_empty() && !s_ln.starts_with('@') {
                recent_ios_unavail = false;
            }
            if !ln.trim().is_empty() {
                fixed_tv.push(ln);
            }
        }
        out_lines = fixed_tv;
    }

    out_lines = normalize_ios_availability(out_lines, avail_os);
    out_lines = ensure_originally_defined_in_for_os(out_lines, avail_os);

    // F11: Ensure iPhoneOS / Apple SDK AVFAudio swiftinterface re-exports CoreAudio
    if fw_stem == "AVFAudio" && !normalized.contains("@_exported import CoreAudio") {
        out_lines.push("@_exported import CoreAudio".to_string());
    }

    if llvm_sys == "xros" && fw_stem == "SwiftUI" && !normalized.contains("struct PreviewWindowStyle")
    {
        out_lines.push(VISIONOS_SWIFTUI_SPATIAL_OVERLAY.trim().to_string());
    }
    if llvm_sys == "xros"
        && fw_stem == "_RealityKit_SwiftUI"
        && !normalized.contains("struct RealityViewContent ")
    {
        out_lines.push(VISIONOS_REALITYKIT_SWIFTUI_OVERLAY.trim().to_string());
    }

    let mut res = out_lines.join("\n");
    if normalized.ends_with('\n') {
        res.push('\n');
    }
    res
}

/// Collapse single-line or multi-line watchOS SwiftUI `get { .navigationBarLeading }`
/// / `get { .navigationBarTrailing }` getter bodies to `get`, matching Python's
/// `re.sub(r"get\s*\{\s*\.navigationBar(?:Leading|Trailing)\s*\}", "get", ...)`.
fn collapse_watchos_nav_bar_getter(input: &str) -> String {
    let bytes = input.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut last = 0usize;
    let mut i = 0usize;

    while i + 3 <= n {
        if &bytes[i..i + 3] == b"get" {
            let left_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if left_ok {
                let mut j = i + 3;
                while j < n && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < n && bytes[j] == b'{' {
                    j += 1;
                    while j < n && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    let rest = &input[j..];
                    let matched_len = if rest.starts_with(".navigationBarLeading") {
                        Some(".navigationBarLeading".len())
                    } else if rest.starts_with(".navigationBarTrailing") {
                        Some(".navigationBarTrailing".len())
                    } else {
                        None
                    };
                    if let Some(mlen) = matched_len {
                        j += mlen;
                        while j < n && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if j < n && bytes[j] == b'}' {
                            out.push_str(&input[last..i]);
                            out.push_str("get");
                            i = j + 1;
                            last = i;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }

    if last == 0 {
        return input.to_string();
    }
    out.push_str(&input[last..]);
    out
}

/// Ultra-fast (< 0.05ms) slice/simulator target splice over an already-rewritten canonical
/// `(llvm_sys, avail_os, os_ver, fw_stem)` `.swiftinterface` body.
/// Because `out_arch` and `simulator` ONLY affect `// swift-module-flags*` lines, this avoids
/// re-running all 7 multi-hundred-thousand-line AST/availability passes 4x across arm64/arm64e/sim.
pub fn retarget_swiftinterface_flags_only(
    canonical_body: &str,
    out_arch: &str,
    ios_version: &str,
    simulator: bool,
    min_ios_version: &str,
    llvm_sys: &str,
) -> String {
    let env_suffix = if simulator { "-simulator" } else { "" };
    let fallback_ver = if ios_version.is_empty() {
        min_ios_version
    } else {
        ios_version
    };
    let min_floor = match llvm_sys {
        "xros" => (1, 0, 0),
        "watchos" => (9, 0, 0),
        _ => (13, 0, 0),
    };

    let bytes = canonical_body.as_bytes();
    if memchr::memmem::find(bytes, b"swift-module-flags").is_none() {
        return canonical_body.to_string();
    }

    let mut out = String::with_capacity(canonical_body.len() + 64);
    let mut pos = 0usize;
    while pos < bytes.len() {
        let line_end = match memchr::memchr(b'\n', &bytes[pos..]) {
            Some(rel) => pos + rel,
            None => bytes.len(),
        };
        let line = &canonical_body[pos..line_end];
        if memchr::memmem::find(line.as_bytes(), b"swift-module-flags").is_some() {
            if let Some((prefix, flags_raw)) = parse_swift_flags_line(line) {
                let (mut flags, count) = rewrite_target_in_flags(
                    flags_raw,
                    out_arch,
                    llvm_sys,
                    fallback_ver,
                    env_suffix,
                    min_floor,
                );
                if count == 0 && !prefix.contains("-ignorable") {
                    flags =
                        format!(" -target {out_arch}-apple-{llvm_sys}{fallback_ver}{env_suffix}{flags}");
                }
                flags = strip_flag_with_arg(&flags, "-target-arch-variant");
                flags = strip_flag_with_arg(&flags, "-target-variant");
                flags = sanitize_swift_module_flags(&flags);
                flags = strip_iossupport_and_flatten_versions(&flags);
                out.push_str(prefix);
                out.push_str(&flags);
            } else {
                out.push_str(line);
            }
        } else {
            out.push_str(line);
        }
        if line_end < bytes.len() {
            out.push('\n');
            pos = line_end + 1;
        } else {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_target_availability_avfaudio_coreaudio_and_visionos_overlay() {
        let src = "// swift-interface-format-version: 1.0\r\n\
                   // swift-module-flags: -target arm64-apple-ios9.0 -enable-experimental-feature VariadicGenerics -enable-experimental-feature NonEscapableTypes -O\r\n\
                   @available(macOS 15.0, *)\r\n\
                   open class AudioHardwareObject {}\r\n";
        let out = rewrite_swiftinterface_for_ios(
            src,
            "arm64",
            "18.2",
            false,
            "13.0",
            "ios",
            "iOS",
            "AVFAudio",
        );
        assert!(!out.contains('\r'));
        assert!(out.contains("-target arm64-apple-ios18.2"));
        assert!(!out.contains("VariadicGenerics"));
        assert!(out.contains("NonescapableTypes"));
        assert!(out.contains("-Onone"));
        assert!(out.contains("@available(macOS 15.0, iOS 18.0, *)"));
        assert!(out.contains("@_exported import CoreAudio"));

        let xr_out = rewrite_swiftinterface_for_ios(
            "// swift-interface-format-version: 1.0\nimport SwiftUICore\n",
            "arm64",
            "27.3",
            false,
            "2.0",
            "xros",
            "visionOS",
            "SwiftUI",
        );
        assert!(xr_out.contains("@frozen public struct UnitPoint3D"));
        assert!(xr_out.contains("@frozen public struct PreviewWindowStyle"));
    }

    #[test]
    fn originally_defined_in_pairs_tvos_and_visionos() {
        let src = "@available(iOS 15.0, macOS 12.0, *)\n\
                   @_originallyDefinedIn(module: \"SwiftUI\", iOS 18.0)\n\
                   @_originallyDefinedIn(module: \"SwiftUI\", macOS 15.0)\n\
                   extension Text {}\n";
        let lines: Vec<String> = src.lines().map(|s| s.to_string()).collect();
        let tv = ensure_originally_defined_in_for_os(lines.clone(), "tvOS").join("\n");
        assert!(tv.contains("@_originallyDefinedIn(module: \"SwiftUI\", tvOS 18.0)"));
        let xr = ensure_originally_defined_in_for_os(lines, "visionOS").join("\n");
        assert!(xr.contains("visionOS 1.0, *)"));
        assert!(xr.contains("@_originallyDefinedIn(module: \"SwiftUI\", visionOS 2.0)"));
    }

    #[test]
    fn f31_word_boundary_preserves_process_info_while_stripping_process_and_xpc() {
        let sample = "\
// swift-interface-format-version: 1.0
// swift-module-flags: -target arm64-apple-ios18.0-macabi -O
import Swift
extension Foundation::ProcessInfo {
  public struct PowerStateDidChangeMessage : Swift.Sendable {}
}
extension Foundation.ProcessInfo {
  public var thermalState: Swift.Int { get }
}
extension Foundation::Process {
  public func run() throws
}
extension Foundation.Process {
  public func terminate()
}
extension XPC::XPCPeerRequirement {
  public var xpcFlag: Swift.Bool { get }
}
extension XPC::XPCPeerRequirementHelper {
  public var keptHelper: Swift.Bool { get }
}
extension NSControl.ControlSize {
  public var macControl: Swift.Int { get }
}
extension NSControl.ControlSizeStyle {
  public var keptStyle: Swift.Int { get }
}
";
        let out = rewrite_swiftinterface_for_ios(
            sample,
            "arm64",
            "18.0",
            false,
            "13.0",
            "ios",
            "iOS",
            "Foundation",
        );
        // Retained (must NOT match prefix without word boundary)
        assert!(out.contains("extension Foundation::ProcessInfo {"));
        assert!(out.contains("PowerStateDidChangeMessage"));
        assert!(out.contains("extension Foundation.ProcessInfo {"));
        assert!(out.contains("extension XPC::XPCPeerRequirementHelper {"));
        assert!(out.contains("extension NSControl.ControlSizeStyle {"));
        // Stripped (exact word match)
        assert!(!out.contains("extension Foundation::Process {"));
        assert!(!out.contains("extension Foundation.Process {"));
        assert!(!out.contains("public func run() throws"));
        assert!(!out.contains("extension XPC::XPCPeerRequirement {"));
        assert!(!out.contains("extension NSControl.ControlSize {"));
    }

    #[test]
    fn watchos_swiftui_collapses_multiline_navigation_bar_getters() {
        let sample = "\
// swift-interface-format-version: 1.0
// swift-module-flags: -target arm64-apple-ios18.0-macabi
import Swift
extension SwiftUI.ToolbarItemPlacement {
  public static var topBarLeading: SwiftUI.ToolbarItemPlacement {
    get {
        .navigationBarLeading
    }
  }
  public static var topBarTrailing: SwiftUI.ToolbarItemPlacement {
    get {
      .navigationBarTrailing
    }
  }
  public static var inlineLead: SwiftUI.ToolbarItemPlacement { get { .navigationBarLeading } }
  public static var primary: SwiftUI.ToolbarItemPlacement { get { .primaryAction } }
}
";
        let out = rewrite_swiftinterface_for_ios(
            sample,
            "arm64",
            "11.0",
            false,
            "10.0",
            "watchos",
            "watchOS",
            "SwiftUI",
        );
        assert!(out.contains("@_exported import WatchKit"));
        assert!(!out.contains(".navigationBarLeading"));
        assert!(!out.contains(".navigationBarTrailing"));
        assert!(out.contains("get { .primaryAction }"));
        // Verify word-boundary safety: `target { .navigationBarLeading }` is untouched
        assert_eq!(
            collapse_watchos_nav_bar_getter("target { .navigationBarLeading }"),
            "target { .navigationBarLeading }"
        );
    }
}
