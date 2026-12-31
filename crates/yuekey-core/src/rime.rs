use crate::Settings;
use anyhow::{Context, Result, ensure};
use serde_json::json;
use serde_yaml_ng::{Mapping, Value};
use std::path::Path;

fn validate_yaml(value: &Value) -> Result<()> {
    match value {
        Value::Mapping(map) => {
            for (key, v) in map {
                let key = key
                    .as_str()
                    .context("Rime configuration mapping keys must be strings")?;
                ensure!(key != "<<", "Ambiguous YAML merge key");
                validate_yaml(v)?;
            }
        }
        Value::Sequence(values) => {
            for v in values {
                validate_yaml(v)?
            }
        }
        Value::Tagged(_) => anyhow::bail!("Unsupported YAML tag"),
        _ => {}
    }
    Ok(())
}

pub fn parse_yaml(raw: &[u8], path: &Path) -> Result<Mapping> {
    let value: Value = serde_yaml_ng::from_slice(raw)
        .map_err(|e| anyhow::anyhow!("Cannot parse {}: {e}", path.display()))?;
    validate_yaml(&value)?;
    match value {
        Value::Null => Ok(Mapping::new()),
        Value::Mapping(map) => Ok(map),
        _ => anyhow::bail!("Expected a YAML mapping in {}", path.display()),
    }
}

pub fn configure_schema_list(raw: Option<&[u8]>, path: &Path) -> Result<Vec<u8>> {
    let mut doc = parse_yaml(raw.unwrap_or_default(), path)?;
    let patch = doc
        .entry("patch".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()))
        .as_mapping_mut()
        .context("patch must be a mapping")?;
    let mut keys = patch
        .keys()
        .filter_map(Value::as_str)
        .filter(|k| *k == "schema_list" || k.starts_with("schema_list/"));
    let key = keys.next().unwrap_or("schema_list");
    ensure!(
        keys.next().is_none() && matches!(key, "schema_list" | "schema_list/+"),
        "{}: ambiguous schema_list patches",
        path.display()
    );
    let only = serde_yaml_ng::to_value([json!({"schema":"quick_hk"})])?;
    if let Some(entries) = patch.get(key) {
        ensure!(
            entries.as_sequence().is_some_and(|s| s
                .iter()
                .all(|entry| entry.get("schema").is_some_and(Value::is_string))),
            "{}: {key} must be a list of schema mappings",
            path.display()
        );
        if key == "schema_list" && entries == &only {
            return Ok(raw.unwrap_or_default().to_vec());
        }
    }
    patch.remove("schema_list/+");
    patch.insert("schema_list".into(), only);
    Ok(serde_yaml_ng::to_string(&doc)?.into_bytes())
}

pub fn schema_custom(s: &Settings, frontend: &str) -> Vec<u8> {
    let ibus = frontend == "ibus";
    let mut p = json!({
        "menu/page_size":s.page_size,"translator/enable_user_dict":s.learning,
        "translator/enable_sentence":false,"translator/enable_encoder":false,
        "quick_hk/learning":s.learning,"quick_hk/show_candidates":s.show_candidates,
        "quick_hk/switch_key":s.switch_key,"quick_hk/dictation_enabled":s.dictation_enabled&&ibus,
        "quick_hk/dictation_key":s.effective_dictation_key(),
        "switches/@1/reset":u8::from(s.prediction),"switches/@2/reset":u8::from(s.ascii_punctuation),
        "style/horizontal":s.horizontal
    });
    for key in ["Caps_Lock", "Shift_L", "Shift_R", "Control_L", "Control_R"] {
        p["ascii_composer/switch_key"][key] = json!(if key == s.switch_key {
            "commit_code"
        } else {
            "noop"
        });
    }
    if ibus || frontend == "fcitx5" {
        p["predictor/preedit"] = json!(ibus);
    }
    if ibus && s.dictation_enabled {
        p["engine/processors/@before 0"] = json!("quick_hk_dictation");
    }
    if frontend == "windows" {
        for (theme, bg, fg) in [("light", 0xffffff, 0x242120), ("dark", 0x302c29, 0xf7f5f5)] {
            p[format!("preset_color_schemes/yuekey_{theme}")] = json!({
                "name":format!("YueKey {theme}"),"author":"YueKey contributors",
                "back_color":bg,"border_color":bg,"text_color":fg,"candidate_text_color":fg,
                "label_color":fg,"comment_text_color":fg,"hilited_text_color":0xffffff,"hilited_back_color":0xd86607,
                "hilited_candidate_text_color":0xffffff,"hilited_candidate_back_color":0xd86607,
                "hilited_label_color":0xffffff,"hilited_comment_text_color":0xffffff
            });
        }
        let color = format!("yuekey_{}", s.theme);
        let style = json!({
            "schema/icon":"icons/yuekey-hk.ico","schema/ascii_icon":"icons/yuekey-en.ico",
            "style/font_face":"Microsoft JhengHei","style/font_point":s.font_size,"style/label_font_point":s.font_size,
            "style/comment_font_point":s.font_size,"style/color_scheme":color,"style/color_scheme_dark":color,
            "style/inline_preedit":true,"style/preedit_type":"composition",
            "style/layout/type":if s.horizontal{"horizontal"}else{"vertical"},
            "style/vertical_text":false,"style/fullscreen":false,"style/layout/corner_radius":8
        });
        p.as_object_mut()
            .unwrap()
            .extend(style.as_object().unwrap().clone());
    }
    serde_yaml_ng::to_string(&json!({"patch":p}))
        .expect("serializable Rime patch")
        .into_bytes()
}
