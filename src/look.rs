//! Builds the "look" object (see docs/v2-spec.md) that the sidebar, the Instagram page and the
//! Settings window all apply: resolved theme palette, fonts, density, accessibility and the
//! feature switches the page script needs.

use crate::config::Config;
use serde_json::{Value, json};
use std::sync::OnceLock;

pub const THEMES_JS: &str = include_str!("../ui/themes.js");

/// The built-in palettes from ui/themes.js, as JSON objects. That file is a JavaScript literal
/// (unquoted keys, comments, trailing commas); this turns it into JSON once.
pub fn builtin() -> &'static [Value] {
    static CACHE: OnceLock<Vec<Value>> = OnceLock::new();
    CACHE.get_or_init(|| parse_themes_js(THEMES_JS).unwrap_or_default())
}

fn parse_themes_js(src: &str) -> Option<Vec<Value>> {
    let start = src.find('[')?;
    let end = src.rfind(']')?;
    let body = &src[start..=end];
    // Pass 1: drop // comments outside strings, quote bare keys.
    let mut out = String::with_capacity(body.len() + 512);
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    let mut in_str: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_str {
            out.push(if c == '\'' && q == '\'' { '"' } else { c });
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_str = Some(c);
            out.push('"');
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let s = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[s..i].iter().collect();
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if chars.get(j) == Some(&':') {
                out.push('"');
                out.push_str(&word);
                out.push('"');
            } else {
                out.push_str(&word); // true/false/null
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    // Pass 2: remove trailing commas before } or ].
    let mut clean = String::with_capacity(out.len());
    let oc: Vec<char> = out.chars().collect();
    let mut in_s = false;
    for (k, &c) in oc.iter().enumerate() {
        if c == '"' && (k == 0 || oc[k - 1] != '\\') {
            in_s = !in_s;
        }
        if !in_s && c == ',' {
            let next = oc[k + 1..].iter().find(|ch| !ch.is_whitespace());
            if matches!(next, Some('}') | Some(']')) {
                continue;
            }
        }
        clean.push(c);
    }
    serde_json::from_str(&clean).ok()
}

/// The palette object for a theme id (built-in or custom), or None for "follow Instagram".
pub fn palette(cfg: &Config, id: &str) -> Option<Value> {
    if let Some(t) = cfg.custom_themes.iter().find(|t| t.id == id) {
        let mut v = json!({ "id": t.id, "name": t.name, "mode": t.mode });
        for (k, c) in &t.colors {
            v[k] = json!(c);
        }
        let a = t.colors.get("accent").cloned().unwrap_or_default();
        let a2 = t.colors.get("accent2").cloned().unwrap_or_default();
        v["ring"] = json!(format!("linear-gradient(45deg,{a2},{a})"));
        return Some(v);
    }
    builtin().iter().find(|t| t["id"] == id && t.get("mode").is_some()).cloned()
}

pub fn font_stack(font: &str) -> &'static str {
    match font {
        "segoe" => "\"Segoe UI Variable Text\",\"Segoe UI\",system-ui,sans-serif",
        "bahnschrift" => "Bahnschrift,\"Segoe UI\",system-ui,sans-serif",
        "georgia" => "Georgia,\"Times New Roman\",serif",
        "cascadia" => "\"Cascadia Code\",\"Cascadia Mono\",Consolas,monospace",
        "verdana" => "Verdana,Tahoma,sans-serif",
        _ => "-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,Helvetica,Arial,sans-serif",
    }
}

/// Everything the pages need to look and behave the way the user set them up.
pub fn build(cfg: &Config, chat_bg_image: Option<&str>) -> Value {
    let theme = palette(cfg, &cfg.theme);
    let keys: serde_json::Map<String, Value> = cfg.key_map().into_iter().map(|(k, v)| (k, json!(v))).collect();
    json!({
        "themeId": cfg.theme,
        "theme": theme,
        "font": cfg.font,
        "fontStack": font_stack(&cfg.font),
        "fontEverywhere": cfg.font_everywhere,
        "density": cfg.density,
        "radius": cfg.radius,
        "uiScale": cfg.ui_scale,
        "reducedMotion": cfg.reduced_motion,
        "colorblind": cfg.colorblind,
        "highContrast": cfg.high_contrast,
        "underlineLinks": cfg.underline_links,
        "chatBg": {
            "kind": cfg.chat_bg.kind,
            "value": cfg.chat_bg.value,
            "dim": cfg.chat_bg.dim,
            "image": if cfg.chat_bg.kind == "image" { chat_bg_image.map(|s| json!(s)).unwrap_or(Value::Null) } else { Value::Null },
        },
        "focusMode": cfg.focus_mode,
        "messagesOnly": cfg.messages_only,
        "hideNav": cfg.hide_ig_nav,
        "drafts": cfg.drafts,
        "customMenu": cfg.custom_menu,
        "menuItems": cfg.menu_items,
        "videoControls": cfg.video_controls,
        "videoSpeed": cfg.video_speed,
        "keys": keys,
    })
}

/// Ids of every theme in picker order (for "next theme").
pub fn all_ids(cfg: &Config) -> Vec<String> {
    let mut ids: Vec<String> = builtin().iter().filter_map(|t| t["id"].as_str().map(str::to_string)).collect();
    ids.extend(cfg.custom_themes.iter().map(|t| t.id.clone()));
    ids
}

/// (id, name) of every theme, for the palette.
pub fn names(cfg: &Config) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = builtin()
        .iter()
        .filter_map(|t| Some((t["id"].as_str()?.to_string(), t["name"].as_str()?.to_string())))
        .collect();
    v.extend(cfg.custom_themes.iter().map(|t| (t.id.clone(), t.name.clone())));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_theme_parses() {
        let t = builtin();
        assert!(t.len() >= 12, "parsed {} themes", t.len());
        assert_eq!(t[0]["id"], "instagram");
        for th in &t[1..] {
            for k in ["bg", "surface", "hi", "btn", "press", "sep", "text", "sub", "dim", "accent", "accent2", "bubble", "ring", "mode"] {
                assert!(th.get(k).is_some(), "{} misses {k}", th["id"]);
            }
        }
    }

    #[test]
    fn look_resolves_custom_and_builtin() {
        let mut cfg = Config::default();
        assert!(build(&cfg, None)["theme"].is_null());
        cfg.theme = "grape".into();
        assert_eq!(build(&cfg, None)["theme"]["id"], "grape");
        cfg.custom_themes.push(crate::config::CustomTheme {
            id: "custom-x".into(),
            name: "X".into(),
            mode: "light".into(),
            colors: Default::default(),
        });
        cfg.theme = "custom-x".into();
        cfg.sanitize();
        let l = build(&cfg, None);
        assert_eq!(l["theme"]["mode"], "light");
        assert_eq!(l["theme"]["bg"], "#ffffff");
        assert_eq!(l["keys"]["Ctrl+K"], "palette");
    }
}
