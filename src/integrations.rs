//! Windows Settings is the only caller. No access to browser cookies, chats, or page IPC.
//! Every operation ends in a preview. An explicit user action hands reviewed topics to the page.

use crate::http;
use serde_json::{Value, json};
use std::collections::HashSet;

type Reply = Result<Value, &'static str>;

fn string<'a>(v: &'a Value, field: &str) -> &'a str {
    v[field].as_str().unwrap_or("").trim()
}

pub fn run(v: &Value) -> Value {
    let op = string(v, "op");
    let result = match op {
        "meta" => recent_media(string(v, "token")),
        "models" => models().map(|names| json!(names)),
        "curate" | "note" | "caption" => generate(op, string(v, "model"), string(v, "input")),
        _ => Err("Unknown tool."),
    };
    match result {
        Ok(data) => json!({"op": op, "data": data}),
        Err(error) => json!({"op": op, "error": error}),
    }
}

fn meta_get(path: &str, token: &str) -> Reply {
    let response = http::instagram(path, token)
        .map_err(|_| "Could not reach Meta. Check your connection and retry.")?;
    match response.status {
        200 => serde_json::from_slice(&response.body)
            .map_err(|_| "Meta returned an unreadable response."),
        400 | 401 | 403 => Err(
            "Check the token, its expiry and instagram_business_basic access for your professional account.",
        ),
        429 => Err("Meta’s request limit was reached. Try again later."),
        _ => Err("Meta could not load these posts. Try again later."),
    }
}

fn recent_media(token: &str) -> Reply {
    if !(10..=4096).contains(&token.len()) || !token.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("Enter a valid Instagram user access token.");
    }
    let user = meta_get("/v27.0/me?fields=user_id,username,media_count", token)?;
    let account = user["data"].get(0).unwrap_or(&user);
    let id = account["user_id"]
        .as_u64()
        .map(|n| n.to_string())
        .unwrap_or_else(|| string(account, "user_id").to_owned());
    if id.is_empty() || id.len() > 32 || !id.bytes().all(|c| c.is_ascii_digit()) {
        return Err("Meta did not return a professional account ID.");
    }
    let path = format!("/v27.0/{id}/media?fields=media_type,caption,permalink,timestamp&limit=12");
    let media = meta_get(&path, token)?;
    media_preview(account, &media)
}

// Project a small allowlist. In particular, paging URLs can contain credentials.
fn media_preview(account: &Value, media: &Value) -> Reply {
    let items = media["data"]
        .as_array()
        .ok_or("Meta did not return a media list.")?;
    let posts: Vec<_> = items
        .iter()
        .take(12)
        .map(|p| {
            let link = string(p, "permalink");
            let path = link
                .strip_prefix("https://www.instagram.com")
                .filter(|path| {
                    ["/reel/", "/p/", "/tv/"]
                        .iter()
                        .any(|prefix| path.starts_with(prefix))
                        && path.len() <= 120
                        && path
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
                });
            json!({
                "path": path,
                "kind": string(p, "media_type").chars().take(24).collect::<String>(),
                "caption": string(p, "caption").chars().take(2200).collect::<String>(),
                "date": string(p, "timestamp").chars().take(10).collect::<String>(),
            })
        })
        .collect();
    Ok(json!({
        "username": string(account, "username").chars().take(40).collect::<String>(),
        "count": account["media_count"].as_u64(), "posts": posts
    }))
}

fn ollama(body: Option<&[u8]>) -> Reply {
    let response = http::ollama(body).map_err(|e| match e {
        http::HttpError::Timeout => "Ollama took too long. Try a smaller model.",
        _ => "Start Ollama on this PC, then find models again.",
    })?;
    if response.status != 200 {
        return Err("Ollama could not complete the request. Try a different installed model.");
    }
    serde_json::from_slice(&response.body).map_err(|_| "Ollama returned an unreadable response.")
}

fn models() -> Result<Vec<String>, &'static str> {
    let response = ollama(None)?;
    let names: Vec<_> = response["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["remote_host"].is_null() && m["remote_model"].is_null())
        .map(|m| string(m, "name"))
        .filter(|s| !s.is_empty() && s.len() <= 150 && !s.to_ascii_lowercase().contains("cloud"))
        .take(100)
        .map(str::to_owned)
        .collect();
    if names.is_empty() {
        Err("Install a local chat model in Ollama, then find models again.")
    } else {
        Ok(names)
    }
}

fn generate(op: &str, model: &str, input: &str) -> Reply {
    if input.is_empty() || input.chars().count() > 2400 {
        return Err("Enter between 1 and 2,400 characters.");
    }
    if !models()?.iter().any(|s| s == model) {
        return Err("Choose an installed model. Find models again if the list has changed.");
    }
    let task = match op {
        "curate" => {
            "Turn the user's feed preferences into JSON with exactly three arrays of short, specific keywords or hashtags: more, less, hide. Prefer terms likely in captions. Include close synonyms when useful. Use hide only for topics explicitly requested to be completely hidden. Use empty arrays for unspecified preferences. No account names, sentences or explanations. Up to 12 keywords per list, each under 48 characters."
        }
        "note" => {
            "Write a single Instagram Note in the user's language. Use at most 60 characters. Return just the Note, no quotation marks or explanation."
        }
        _ => {
            "Write one concise Instagram caption based on the user's brief, in their language. Preserve facts. Return the caption alone, no explanation."
        }
    };
    let mut body = json!({
        "model":model, "stream":false, "options":{"num_predict": 512},
        "messages":[{"role":"system","content":task},{"role":"user","content":input}]
    });
    if op == "curate" {
        let list = json!({"type":"array", "items":{"type":"string"}});
        body["format"] = json!({"type":"object", "required":["more","less","hide"],
            "properties":{"more":list,"less":list,"hide":list}, "additionalProperties":false});
    }
    let response = ollama(Some(body.to_string().as_bytes()))?;
    let output = string(&response["message"], "content");
    if op == "curate" {
        return topics(
            &serde_json::from_str(output)
                .map_err(|_| "The model did not return topics. Try a different model.")?,
        );
    }
    if output.is_empty() {
        return Err("The model returned no text. Try again.");
    }
    Ok(json!(
        output
            .chars()
            .take(if op == "note" { 60 } else { 2200 })
            .collect::<String>()
    ))
}

pub fn topics(v: &Value) -> Reply {
    let mut result = json!({});
    let mut seen = HashSet::new();
    for key in ["more", "less", "hide"] {
        let entries = v[key].as_array().ok_or("Expected three lists of topics.")?;
        let clean: Vec<_> = entries
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| {
                !s.is_empty()
                    && !s.contains('@')
                    && !s.chars().any(char::is_control)
                    && s.chars().count() <= 48
                    && seen.insert(s.to_lowercase())
            })
            .take(12)
            .collect();
        result[key] = json!(clean);
    }
    if seen.is_empty() {
        Err("No usable topics found. Try naming a few specific interests.")
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_requests_do_not_start_network_work() {
        for bad in [
            json!({"op":"other"}),
            json!({"op":"meta","token":"abc\r\nInjected: 1"}),
            json!({"op":"caption","input":"  "}),
        ] {
            assert!(run(&bad)["error"].is_string());
        }
    }

    #[test]
    fn topic_limits_and_deduplication() {
        let raw = json!({"more":["Art"," art ", "@person", true, "a".repeat(49)], "less":["Art"," ads "], "hide":(0..20).map(|n| n.to_string()).collect::<Vec<_>>(), "action":"quit"});
        let clean = topics(&raw).unwrap();
        assert_eq!(clean["more"], json!(["Art"]));
        assert_eq!(clean["less"], json!(["ads"]));
        assert_eq!(clean["hide"].as_array().unwrap().len(), 12);
        assert!(clean.get("action").is_none());
        assert!(topics(&json!({"more":[],"less":[],"hide":[]})).is_err());
    }

    #[test]
    fn meta_preview_drops_paging_and_untrusted_links() {
        let media = json!({"paging":{"next":"secret"},"data":[
            {"permalink":"https://www.instagram.com/p/Post_1/","caption":"abc"},
            {"permalink":"https://www.instagram.com.example/p/abc/"},
            {"permalink":"https://www.instagram.com/p/abc/?token=secret"}
        ]});
        let preview = media_preview(&json!({"username":"artist"}), &media).unwrap();
        assert!(!preview.to_string().contains("secret"));
        assert_eq!(preview["posts"][0]["path"], "/p/Post_1/");
        assert!(preview["posts"][1]["path"].is_null());
        assert!(preview["posts"][2]["path"].is_null());
    }
}
