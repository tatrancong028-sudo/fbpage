use std::path::Path;

use serde::Deserialize;

use crate::normalize::fold;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeywordRules {
    pub spam: Vec<String>,
    pub insult: Vec<String>,
    pub complaint: Vec<String>,
    pub competitor_names: Vec<String>,
    pub competitor_attack: Vec<String>,
    pub price_comparison: Vec<String>,
    pub off_topic: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct KeywordFile {
    #[serde(default)]
    spam: Vec<String>,
    #[serde(default)]
    insult: Vec<String>,
    #[serde(default)]
    complaint: Vec<String>,
    #[serde(default)]
    competitor_names: Vec<String>,
    #[serde(default)]
    competitor_attack: Vec<String>,
    #[serde(default)]
    price_comparison: Vec<String>,
    #[serde(default)]
    off_topic: Vec<String>,
}

impl KeywordRules {
    pub fn from_json_str(text: &str) -> Result<Self, String> {
        let file: KeywordFile = serde_json::from_str(text).map_err(|err| err.to_string())?;
        Ok(Self {
            spam: clean(&file.spam),
            insult: clean(&file.insult),
            complaint: clean(&file.complaint),
            competitor_names: clean(&file.competitor_names),
            competitor_attack: clean(&file.competitor_attack),
            price_comparison: clean(&file.price_comparison),
            off_topic: clean(&file.off_topic),
        })
    }

    pub fn load_path(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|err| format!("khong doc duoc {}: {err}", path.display()))?;
        Self::from_json_str(&text)
    }
}

fn clean(list: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in list {
        let folded = fold(item);
        if folded.chars().count() < 2 {
            continue;
        }
        if !out.contains(&folded) {
            out.push(folded);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_file_folds_both_spellings() {
        let rules = KeywordRules::from_json_str(include_str!("../keywords.json")).unwrap();
        assert!(rules.complaint.contains(&"hang loi".to_string()));
        assert!(rules.insult.contains(&"ngu".to_string()));
        assert!(rules.price_comparison.contains(&"re hon".to_string()));
        assert!(rules.off_topic.contains(&"thoi tiet".to_string()));
        assert!(!rules.spam.is_empty());
        assert!(!rules.competitor_names.is_empty());
        assert!(!rules.competitor_attack.is_empty());
    }
}
