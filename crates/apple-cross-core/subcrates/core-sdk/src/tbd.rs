// SPDX-License-Identifier: Apache-2.0
//! Zero-regex, pure-Rust Apple `.tbd` (TAPI v4 YAML & v5 JSON) sanitizer and
//! multi-OS target expander, producing strictly LF-terminated output.

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use memchr::{memchr, memchr_iter, memmem};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

const IOSSUPPORT_PREFIX_PATTERNS: &[&str] = &[
    "/System/Cryptexes/OS/System/iOSSupport/System/Library/",
    "/System/Cryptexes/OS/System/iOSSupport/usr/lib/",
    "/System/Cryptexes/OS/System/iOSSupport/",
    "/System/Cryptexes/OS/System/Library/",
    "/System/Cryptexes/OS/usr/lib/",
    "/System/Cryptexes/OS/",
    "/System/iOSSupport/System/Library/",
    "/System/iOSSupport/usr/lib/",
    "/System/iOSSupport/",
];

const IOSSUPPORT_PREFIX_REPLACEMENTS: &[&str] = &[
    "/System/Library/",
    "/usr/lib/",
    "/",
    "/System/Library/",
    "/usr/lib/",
    "/",
    "/System/Library/",
    "/usr/lib/",
    "/",
];

fn iossupport_ac() -> &'static AhoCorasick {
    static AC: OnceLock<AhoCorasick> = OnceLock::new();
    AC.get_or_init(|| {
        AhoCorasickBuilder::new()
            .match_kind(MatchKind::LeftmostFirst)
            .build(IOSSUPPORT_PREFIX_PATTERNS)
            .expect("valid iossupport prefix patterns")
    })
}

fn fw_versions_finder() -> &'static memmem::Finder<'static> {
    static FINDER: OnceLock<memmem::Finder<'static>> = OnceLock::new();
    FINDER.get_or_init(|| memmem::Finder::new(b".framework/Versions/"))
}

const ARM_CATALYST_OR_MAC: &[&str] = &[
    "arm64-maccatalyst",
    "arm64e-maccatalyst",
    "arm64-macos",
    "arm64e-macos",
];

const X64_CATALYST_OR_MAC: &[&str] = &["x86_64-maccatalyst", "x86_64-macos"];

const ARM_IOS_TARGETS: &[&str] = &[
    "arm64-ios",
    "arm64e-ios",
    "arm64-ios-simulator",
    "arm64-tvos",
    "arm64-tvos-simulator",
    "arm64-watchos",
    "arm64e-watchos",
    "arm64-watchos-simulator",
    "arm64-xros",
    "arm64-xros-simulator",
];

const X64_IOS_TARGETS: &[&str] = &[
    "x86_64-ios-simulator",
    "x86_64-tvos-simulator",
    "x86_64-watchos-simulator",
    "x86_64-xros-simulator",
];

const PRUNABLE_SECTIONS: &[&str] = &[
    "uuids",
    "exports",
    "reexports",
    "reexported-libraries",
    "undefineds",
    "allowable-clients",
    "parent-umbrella",
    "rpaths",
];

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn has_dotted_arch_hint(content: &str) -> bool {
    let bytes = content.as_bytes();
    let n = bytes.len();
    for i in memchr_iter(b'.', bytes) {
        if i == 0 || i + 1 >= n || !is_ident_byte(bytes[i + 1]) {
            continue;
        }
        let mut start = i;
        while start > 0 && is_ident_byte(bytes[start - 1]) {
            start -= 1;
        }
        if start == i {
            continue;
        }
        let prefix = &content[start..i];
        if prefix == "arm64e"
            || prefix == "arm64"
            || prefix == "x86_64"
            || prefix == "armv7"
            || (prefix.len() == 6
                && prefix.starts_with("armv7")
                && prefix.as_bytes()[5].is_ascii_lowercase())
        {
            return true;
        }
    }
    false
}

pub fn is_unknown_tapi_target(token: &str) -> bool {
    let cleaned = token.trim().trim_matches(|c| c == '\'' || c == '"');
    if cleaned.is_empty() {
        return false;
    }
    let bytes = cleaned.as_bytes();
    let Some(dot_pos) = memchr(b'.', bytes) else {
        return false;
    };
    if dot_pos == 0 || dot_pos + 1 >= bytes.len() {
        return false;
    }
    if !bytes[..dot_pos].iter().all(|&b| is_ident_byte(b)) {
        return false;
    }
    let rest = &bytes[dot_pos + 1..];
    let dash_pos = memchr(b'-', rest);
    match dash_pos {
        None => rest.iter().all(|&b| is_ident_byte(b)),
        Some(0) => false,
        Some(dp) => {
            rest[..dp].iter().all(|&b| is_ident_byte(b))
                && rest[dp + 1..]
                    .iter()
                    .all(|&b| is_ident_byte(b) || b == b'.' || b == b'-')
        }
    }
}

fn prune_tbd_v5_json(val: Value) -> Value {
    match val {
        Value::Array(items) => {
            let mut kept = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(ref s) if is_unknown_tapi_target(s) => continue,
                    Value::Object(ref map) => {
                        if let Some(Value::String(t)) = map.get("target") {
                            if is_unknown_tapi_target(t) {
                                continue;
                            
                            }
                        }
                        let had_targets = matches!(
                            map.get("targets"),
                            Some(Value::Array(arr)) if !arr.is_empty()
                        );
                        let pruned = prune_tbd_v5_json(item);
                        if had_targets {
                            if let Value::Object(ref pm) = pruned {
                                let empty_targets = match pm.get("targets") {
                                    Some(Value::Array(arr)) => arr.is_empty(),
                                    _ => true,
                                };
                                if empty_targets {
                                    continue;
                                }
                            
                            }
                        }
                        kept.push(pruned);
                    }
                    other => kept.push(prune_tbd_v5_json(other)),
                }
            }
            Value::Array(kept)
        }
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k, prune_tbd_v5_json(v));
            }
            Value::Object(out)
        }
        other => other,
    }
}

fn line_indent(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

fn skip_yaml_item_children(lines: &[&str], mut idx: usize, item_indent: usize) -> usize {
    while idx < lines.len() {
        let nxt = lines[idx];
        let stripped = nxt.trim();
        if stripped.is_empty() {
            idx += 1;
            continue;
        }
        if stripped.starts_with("---") || stripped == "..." {
            break;
        }
        if line_indent(nxt) <= item_indent {
            break;
        }
        idx += 1;
    }
    idx
}

fn parse_single_target_item(line: &str) -> Option<(usize, &str)> {
    let indent = line_indent(line);
    let rest = &line[indent..];
    let after_dash = rest.strip_prefix('-')?;
    if !after_dash.starts_with(|c: char| c.is_ascii_whitespace()) {
        return None;
    }
    let after_key = after_dash.trim_start().strip_prefix("target:")?;
    if !after_key.starts_with(|c: char| c.is_ascii_whitespace()) {
        return None;
    }
    let val = after_key.trim();
    if val.is_empty() || val.contains('#') {
        return None;
    }
    let unquoted = val.trim_matches(|c| c == '\'' || c == '"');
    if unquoted.is_empty() || unquoted.chars().any(|c| c.is_ascii_whitespace()) {
        return None;
    }
    Some((indent, unquoted))
}

fn parse_block_target_item(line: &str) -> Option<(&str, &str, &str)> {
    let indent = line_indent(line);
    let indent_str = &line[..indent];
    let rest = &line[indent..];
    let after_dash = rest.strip_prefix('-')?;
    if !after_dash.starts_with(|c: char| c.is_ascii_whitespace()) {
        return None;
    }
    let val = after_dash.trim();
    if val.is_empty() || val.contains('#') {
        return None;
    }
    let (quote, inner) = if val.len() >= 2 && val.starts_with('\'') && val.ends_with('\'') {
        ("'", &val[1..val.len() - 1])
    } else if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        ("\"", &val[1..val.len() - 1])
    } else {
        ("", val)
    };
    if inner.is_empty() || inner.chars().any(|c| c.is_ascii_whitespace() || c == '\'' || c == '"') {
        return None;
    }
    Some((indent_str, quote, inner))
}

fn parse_flow_targets_start(line: &str) -> Option<(&str, &str, &str)> {
    let bytes = line.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos < bytes.len() && bytes[pos] == b'-' {
        let mut p2 = pos + 1;
        while p2 < bytes.len() && bytes[p2].is_ascii_whitespace() {
            p2 += 1;
        }
        if p2 > pos + 1 {
            pos = p2;
        }
    }
    let lead = &line[..pos];
    let rem = &line[pos..];
    let kw_len = if rem.starts_with("targets:") {
        "targets:".len()
    } else if rem.starts_with("archs:") {
        "archs:".len()
    } else {
        return None;
    };
    let after_kw = &rem[kw_len..];
    let ws_len = after_kw
        .bytes()
        .take_while(|b| b.is_ascii_whitespace())
        .count();
    let key_part = &rem[..kw_len + ws_len];
    let after_ws = &after_kw[ws_len..];
    let after_bracket = after_ws.strip_prefix('[')?;
    Some((lead, key_part, after_bracket))
}

fn parse_block_section_header(line: &str) -> Option<(usize, &str)> {
    let bytes = line.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos < bytes.len() && bytes[pos] == b'-' {
        let mut p2 = pos + 1;
        while p2 < bytes.len() && bytes[p2].is_ascii_whitespace() {
            p2 += 1;
        }
        if p2 > pos + 1 {
            pos = p2;
        }
    }
    let rem = line[pos..].trim_end();
    if rem == "targets:" {
        Some((pos, "targets"))
    } else if rem == "archs:" {
        Some((pos, "archs"))
    } else {
        None
    }
}

fn is_prunable_section(line: &str) -> Option<usize> {
    let indent = line_indent(line);
    let rem = line[indent..].trim_end();
    let key = rem.strip_suffix(':')?;
    if PRUNABLE_SECTIONS.contains(&key) {
        Some(indent)
    } else {
        None
    }
}

fn sanitize_tbd_yaml_document(doc_lines: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(doc_lines.len());
    let mut idx = 0;
    let total = doc_lines.len();

    while idx < total {
        let line = doc_lines[idx];

        if let Some((item_indent, target_val)) = parse_single_target_item(line) {
            if is_unknown_tapi_target(target_val) {
                idx = skip_yaml_item_children(doc_lines, idx + 1, item_indent);
                continue;
            
            }
        }

        if let Some((_ind, _q, target_val)) = parse_block_target_item(line) {
            if target_val.contains('-') && is_unknown_tapi_target(target_val) {
                idx += 1;
                continue;
            
            }
        }

        if let Some((lead, key_part, rest)) = parse_flow_targets_start(line) {
            let mut end_idx = idx;
            let mut buf_parts = vec![rest];
            while !buf_parts.last().unwrap().contains(']') && (end_idx + 1) < total {
                end_idx += 1;
                buf_parts.push(doc_lines[end_idx]);
            }
            let combined = buf_parts
                .iter()
                .map(|p| p.trim())
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(close_pos) = combined.find(']') {
                let inside = &combined[..close_pos];
                let after = &combined[close_pos + 1..];
                let kept_tokens: Vec<&str> = inside
                    .split(',')
                    .map(|t| t.trim())
                    .filter(|t| !t.is_empty() && !is_unknown_tapi_target(t))
                    .collect();
                let is_seq_item = lead.trim_start_matches(' ').starts_with('-');
                if kept_tokens.is_empty() {
                    if is_seq_item {
                        let item_indent = lead.len() - lead.trim_start_matches(' ').len();
                        idx = skip_yaml_item_children(doc_lines, end_idx + 1, item_indent);
                        continue;
                    }
                    return Vec::new();
                }
                out.push(format!("{lead}{key_part}[ {} ]{after}", kept_tokens.join(", ")));
                idx = end_idx + 1;
                continue;
            }
        }

        out.push(line.to_string());
        idx += 1;
    }

    let mut pruned: Vec<String> = Vec::with_capacity(out.len());
    let n = out.len();
    for i in 0..n {
        let line = &out[i];
        if let Some(sec_indent) = is_prunable_section(line) {
            let mut has_child = false;
            for nxt in &out[i + 1..] {
                let stripped = nxt.trim();
                if stripped.is_empty() {
                    continue;
                }
                if stripped.starts_with("---") || stripped == "..." {
                    break;
                }
                if line_indent(nxt) > sec_indent {
                    has_child = true;
                }
                break;
            }
            if !has_child {
                continue;
            }
        }
        pruned.push(line.clone());
    }
    pruned
}

pub fn sanitize_tbd_content(content: &str) -> String {
    let normalized = if content.contains('\r') {
        content.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        content.to_string()
    };

    if !has_dotted_arch_hint(&normalized) {
        return normalized;
    }

    if normalized.trim_start().starts_with('{') {
        if let Ok(parsed) = serde_json::from_str::<Value>(&normalized) {
            let pruned = prune_tbd_v5_json(parsed);
            if let Ok(mut s) = serde_json::to_string_pretty(&pruned) {
                s.push('\n');
                return s;
            }
        
        }
    }

    let lines: Vec<&str> = normalized.lines().collect();
    let mut docs: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in lines {
        if line.starts_with("---") && !current.is_empty() {
            docs.push(current);
            current = vec![line];
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        docs.push(current);
    }

    let mut sanitized_lines: Vec<String> = Vec::new();
    for doc in &docs {
        let cleaned = sanitize_tbd_yaml_document(doc);
        if !cleaned.is_empty() {
            sanitized_lines.extend(cleaned);
        }
    }

    if sanitized_lines.is_empty() {
        return normalized;
    }
    let mut out = sanitized_lines.join("\n");
    if normalized.ends_with('\n') {
        out.push('\n');
    }
    out
}

pub fn strip_iossupport_and_flatten_versions(input: &str) -> String {
    let ac = iossupport_ac();
    let mut s = if ac.is_match(input) {
        ac.replace_all(input, IOSSUPPORT_PREFIX_REPLACEMENTS)
    } else {
        input.to_string()
    };

    let finder = fw_versions_finder();
    if finder.find(s.as_bytes()).is_none() {
        return s;
    }

    let mut out = String::with_capacity(s.len());
    let mut cursor = 0;
    let needle_len = ".framework/Versions/".len();
    let bytes = s.as_bytes();
    while let Some(rel) = finder.find(&bytes[cursor..]) {
        let start = cursor + rel;
        let ver_start = start + needle_len;
        if let Some(slash_rel) = memchr(b'/', &bytes[ver_start..]) {
            let ver_seg = &bytes[ver_start..ver_start + slash_rel];
            let valid = !ver_seg.is_empty()
                && !ver_seg.iter().any(|&b| {
                    b == b'"'
                        || b == b'\''
                        || b == b','
                        || b == b']'
                        || b == b'}'
                        || b.is_ascii_whitespace()
                });
            if valid {
                out.push_str(&s[cursor..start]);
                out.push_str(".framework/");
                cursor = ver_start + slash_rel + 1;
                continue;
            }
        }
        out.push_str(&s[cursor..ver_start]);
        cursor = ver_start;
    }
    out.push_str(&s[cursor..]);
    s = out;
    s
}

pub fn expand_target_tokens(tokens: &[String]) -> Vec<String> {
    let cleaned: Vec<String> = tokens
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    let mut bare: HashSet<String> = cleaned
        .iter()
        .map(|t| t.trim_matches(|c| c == '\'' || c == '"').to_string())
        .collect();

    let has_arm = bare
        .iter()
        .any(|t| ARM_CATALYST_OR_MAC.contains(&t.as_str()));
    let has_x64 = bare
        .iter()
        .any(|t| X64_CATALYST_OR_MAC.contains(&t.as_str()));

    let mut result = cleaned;
    if has_arm {
        for &extra in ARM_IOS_TARGETS {
            if bare.insert(extra.to_string()) {
                result.push(extra.to_string());
            }
        }
    }
    if has_x64 {
        for &extra in X64_IOS_TARGETS {
            if bare.insert(extra.to_string()) {
                result.push(extra.to_string());
            }
        }
    }
    result
}

fn expand_tbd_json(val: Value) -> Value {
    match val {
        Value::Array(items) => Value::Array(items.into_iter().map(expand_tbd_json).collect()),
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                if k == "targets" {
                    if let Value::Array(ref arr) = v {
                        if arr.iter().all(|x| x.is_string()) {
                            let toks: Vec<String> = arr
                                .iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect();
                            let expanded = expand_target_tokens(&toks)
                                .into_iter()
                                .map(Value::String)
                                .collect();
                            out.insert(k, Value::Array(expanded));
                            continue;
                        
                        }
                    }
                } else {
                    if k == "target_info" {                    if let Value::Array(entries) = v {
                        let mut seen: HashSet<String> = HashSet::new();
                        for e in &entries {
                            if let Some(t) = e.get("target").and_then(|x| x.as_str()) {
                                seen.insert(t.to_string());
                            }
                        }
                        let mut new_entries = entries.clone();
                        for e in &entries {
                            let Some(t_name) = e.get("target").and_then(|x| x.as_str()) else {
                                continue;
                            };
                            let extras: &[&str] = if ARM_CATALYST_OR_MAC.contains(&t_name) {
                                ARM_IOS_TARGETS
                            } else if X64_CATALYST_OR_MAC.contains(&t_name) {
                                X64_IOS_TARGETS
                            } else {
                                &[]
                            };
                            for &extra in extras {
                                if seen.insert(extra.to_string()) {
                                    if let Value::Object(mut obj) = e.clone() {
                                        obj.insert(
                                            "target".to_string(),
                                            Value::String(extra.to_string()),
                                        );
                                        new_entries.push(Value::Object(obj));
                                    
                                    }
                                }
                            }
                        }
                        out.insert(k, Value::Array(new_entries));
                        continue;
                    
                    }
                    }
                }
                out.insert(k, expand_tbd_json(v));
            }
            Value::Object(out)
        }
        other => other,
    }
}

fn expand_tbd_yaml(content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let total = lines.len();
    let mut res = String::with_capacity(content.len() + 512);
    let mut first_line = true;
    let mut push_ln = |s: &str| {
        if !first_line {
            res.push('\n');
        }
        first_line = false;
        res.push_str(s);
    };
    let mut idx = 0;

    while idx < total {
        let line = lines[idx];

        if let Some((lead, key_part, rest)) = parse_flow_targets_start(line) {
            let mut end_idx = idx;
            let mut buf_parts = vec![rest];
            while !buf_parts.last().unwrap().contains(']') && (end_idx + 1) < total {
                end_idx += 1;
                buf_parts.push(lines[end_idx]);
            }
            let combined = buf_parts
                .iter()
                .map(|p| p.trim())
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(close_pos) = combined.find(']') {
                let inside = &combined[..close_pos];
                let after = &combined[close_pos + 1..];
                let tokens: Vec<String> = inside
                    .split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                let expanded = expand_target_tokens(&tokens);
                let formatted = format!("{lead}{key_part}[ {} ]{after}", expanded.join(", "));
                push_ln(&formatted);
                idx = end_idx + 1;
                continue;
            }
        }

        if let Some((sec_indent, _key)) = parse_block_section_header(line) {
            push_ln(line);
            let mut j = idx + 1;
            let mut block_items: Vec<(String, String, String)> = Vec::new();
            while j < total {
                let nxt = lines[j];
                if nxt.trim().is_empty() {
                    push_ln(nxt);
                    j += 1;
                    continue;
                }
                if let Some((item_indent, quote, tok)) = parse_block_target_item(nxt) {
                    if item_indent.len() >= sec_indent {
                        block_items.push((
                            item_indent.to_string(),
                            quote.to_string(),
                            tok.to_string(),
                        ));
                        push_ln(nxt);
                        j += 1;
                        continue;
                    }
                }
                break;
            }
            if !block_items.is_empty() {
                let item_indent = &block_items[0].0;
                let quote = &block_items[0].1;
                let orig_tokens: Vec<String> =
                    block_items.iter().map(|(_, _, t)| t.clone()).collect();
                let expanded = expand_target_tokens(&orig_tokens);
                for extra in &expanded[orig_tokens.len()..] {
                    let formatted = format!("{item_indent}- {quote}{extra}{quote}");
                    push_ln(&formatted);
                }
            }
            idx = j;
            continue;
        }

        push_ln(line);
        idx += 1;
    }

    if content.ends_with('\n') {
        res.push('\n');
    }
    res
}

/// Rewrite a macOS/MacCatalyst `.tbd` stub for iOS/watchOS/tvOS/visionOS & Simulator linking.
/// Guaranteed strictly LF-only (`\n`).
pub fn rewrite_tbd_for_ios(content: &str) -> String {
    let cleaned = sanitize_tbd_content(content);
    let cleaned = strip_iossupport_and_flatten_versions(&cleaned);

    if cleaned.trim_start().starts_with('{') {
        if let Ok(parsed) = serde_json::from_str::<Value>(&cleaned) {
            let expanded = expand_tbd_json(parsed);
            if let Ok(mut s) = serde_json::to_string(&expanded) {
                s.push('\n');
                return s;
            }
        }
        return cleaned;
    }

    expand_tbd_yaml(&cleaned)
}

/// Rewrite `/System/Library/Frameworks/<Parent>.framework/Frameworks/<fw>.framework/<fw>`
/// install names inside bridged PrivateFrameworks `.tbd` files.
pub fn rewrite_private_framework_install_name(content: &str, fw_name: &str) -> String {
    let needle = format!(".framework/Frameworks/{fw_name}.framework/{fw_name}");
    if !content.contains(&needle) {
        return content.to_string();
    }
    let replacement = format!("/System/Library/PrivateFrameworks/{fw_name}.framework/{fw_name}");
    let prefix = "/System/Library/Frameworks/";
    let mut out = String::with_capacity(content.len());
    let mut cursor = 0;
    while let Some(rel) = content[cursor..].find(prefix) {
        let start = cursor + rel;
        let after_prefix = start + prefix.len();
        if let Some(end_rel) = content[after_prefix..].find(&needle) {
            let parent_fw = &content[after_prefix..after_prefix + end_rel];
            if !parent_fw.is_empty() && !parent_fw.contains('/') {
                out.push_str(&content[cursor..start]);
                out.push_str(&replacement);
                cursor = after_prefix + end_rel + needle.len();
                continue;
            }
        }
        out.push_str(&content[cursor..after_prefix]);
        cursor = after_prefix;
    }
    out.push_str(&content[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_tbd_sanitizes_flattens_and_expands_all_targets_pure_lf() {
        let raw = "--- !tapi-tbd\r\n\
                   tbd-version:     4\r\n\
                   targets:         [ x86_64-macos, arm64-macos, arm64e-maccatalyst, arm64e.x1-maccatalyst ]\r\n\
                   install-name:    '/System/iOSSupport/System/Library/Frameworks/UIKit.framework/Versions/A/UIKit'\r\n\
                   exports:\r\n\
                     - targets:     [ arm64e-maccatalyst, x86_64-maccatalyst ]\r\n\
                       symbols:     [ _UIApplicationMain ]\r\n\
                   ...\r\n";
        let out = rewrite_tbd_for_ios(raw);
        assert!(!out.contains('\r'));
        assert!(!out.contains("/System/iOSSupport"));
        assert!(!out.contains("/Versions/A/"));
        assert!(out.contains("'/System/Library/Frameworks/UIKit.framework/UIKit'"));
        assert!(!out.contains("arm64e.x1-maccatalyst"));
        for tgt in [
            "arm64-ios",
            "arm64e-ios",
            "arm64-ios-simulator",
            "x86_64-ios-simulator",
            "arm64-watchos",
            "arm64-tvos",
            "arm64-xros",
        ] {
            assert!(out.contains(tgt), "missing {tgt} in:\n{out}");
        }
    }

    #[test]
    fn json_v5_tbd_sanitizes_and_expands() {
        let raw = r#"{
  "tapi_tbd_version": 5,
  "main_library": {
    "install_names": [
      {"name": "/System/Cryptexes/OS/System/iOSSupport/System/Library/Frameworks/WebKit.framework/Versions/A/WebKit"}
    ],
    "target_info": [
      {"target": "arm64-maccatalyst", "min_deployment": "15.0"},
      {"target": "x86_64-maccatalyst", "min_deployment": "15.0"},
      {"target": "arm64e.x1-maccatalyst", "min_deployment": "15.0"}
    ]
  }
}"#;
        let out = rewrite_tbd_for_ios(raw);
        assert!(!out.contains('\r'));
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            parsed["main_library"]["install_names"][0]["name"],
            "/System/Library/Frameworks/WebKit.framework/WebKit"
        );
        let targets: HashSet<&str> = parsed["main_library"]["target_info"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["target"].as_str())
            .collect();
        assert!(!targets.contains("arm64e.x1-maccatalyst"));
        assert!(targets.contains("arm64-ios"));
        assert!(targets.contains("x86_64-ios-simulator"));
        assert!(targets.contains("arm64-xros"));
    }
}
