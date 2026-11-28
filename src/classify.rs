use crate::keywords::KeywordRules;
use crate::model::{
    Class, COMPETITOR_ATTACK, COMPETITOR_UNCLEAR, COMPLAINT, INSULT, OFF_TOPIC, OTHER_LANGUAGE,
    PRICE_COMPARISON, SPAM, SURE, UNCERTAIN, UNMATCHED, UNSURE,
};
use crate::normalize::{contains_phrase, fold, has_foreign_url, has_phone, mostly_non_latin};

pub fn classify(rules: &KeywordRules, message: &str) -> Class {
    let folded = fold(message);
    let spam_word = any(&folded, &rules.spam);
    let insult = any(&folded, &rules.insult);
    let complaint = any(&folded, &rules.complaint);
    let price = any(&folded, &rules.price_comparison);
    let name = any(&folded, &rules.competitor_names);
    let attack = any(&folded, &rules.competitor_attack);
    let off_topic = any(&folded, &rules.off_topic);
    let strong_spam = has_phone(message) || has_foreign_url(message);
    let competitor_attack = name && attack;

    if strong_spam {
        return hide(SPAM);
    }
    let soft_hide = complaint || insult || spam_word || competitor_attack;
    if (price || off_topic) && soft_hide {
        return wait(UNCERTAIN, UNSURE);
    }
    if price {
        return wait(PRICE_COMPARISON, SURE);
    }
    if complaint {
        return hide(COMPLAINT);
    }
    if spam_word {
        return hide(SPAM);
    }
    if competitor_attack {
        return hide(COMPETITOR_ATTACK);
    }
    if insult {
        return hide(INSULT);
    }
    if name {
        return wait(COMPETITOR_UNCLEAR, UNSURE);
    }
    if off_topic {
        return wait(OFF_TOPIC, SURE);
    }
    if mostly_non_latin(message) {
        return wait(OTHER_LANGUAGE, UNSURE);
    }
    wait(UNMATCHED, UNSURE)
}

fn any(folded: &str, phrases: &[String]) -> bool {
    phrases.iter().any(|phrase| contains_phrase(folded, phrase))
}

fn hide(category: &'static str) -> Class {
    Class {
        category,
        confidence: SURE,
        hide: true,
    }
}

fn wait(category: &'static str, confidence: &'static str) -> Class {
    Class {
        category,
        confidence,
        hide: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keywords::KeywordRules;

    fn rules() -> KeywordRules {
        KeywordRules::from_json_str(include_str!("../keywords.json")).unwrap()
    }

    fn expect(message: &str, category: &str, hide: bool) {
        let class = classify(&rules(), message);
        assert_eq!(class.category, category, "{message}");
        assert_eq!(class.hide, hide, "{message}");
    }

    #[test]
    fn starter_rules_match_the_policy() {
        expect("Hàng lỗi, giao chậm", "complaint", true);
        expect("hang loi", "complaint", true);
        expect("đồ ngu", "insult", true);
        expect("do ngu", "insult", true);
        expect("this is stupid", "insult", true);
        expect("I want a refund", "complaint", true);
        expect("hàng lỗi đồ ngu", "complaint", true);
        expect("ib giá 0901234567", "spam", true);
        expect("vào zalo mình", "spam", true);
        expect("xem http://evil.example/a", "spam", true);
        expect("sao bên hangdoitau rẻ hơn", "price_comparison", false);
        expect("cheaper than hangdoitau", "price_comparison", false);
        expect("hangdoitau", "competitor_unclear", false);
        expect("hangdoitau kéo khách", "competitor_attack", true);
        expect("thời tiết hôm nay đẹp", "off_topic", false);
        expect("hom nay an gi vay", "off_topic", false);
        expect("thanks for the update", "unmatched", false);
        expect("这个产品不好用啊", "other_language", false);
        expect("rẻ hơn mà hàng lỗi", "uncertain", false);
        expect("thời tiết tệ quá", "uncertain", false);
        expect("người tốt", "unmatched", false);
        expect("https://www.facebook.com/mypage", "unmatched", false);
        expect("đừng mua", "unmatched", false);
    }
}
