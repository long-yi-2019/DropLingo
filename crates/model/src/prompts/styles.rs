pub(super) struct Style {
    pub rule: &'static str,
    pub short: &'static str,
    pub en: &'static str,
    pub ja: &'static str,
    pub caution: &'static str,
}

pub(super) fn preset(label: &str) -> &'static Style {
    match label {
        "忠于原文" => &Style {
            rule: "忠于原文。保留重复、停顿、反问、语域和意象。为中文语序做必要调整，不概括或替作者解释。",
            short: "忠于原文，保留重复和停顿。",
            en: "“I told you. I told you twice.”译“我说过。我说过两次。”",
            ja: "「待って、待ってよ」译“等等，等等啊。”",
            caution: "不要为求简洁删掉有意的重复。",
        },
        "轻小说风格" => &Style {
            rule: "轻小说风格。用句长、留白和标点表现节奏。对白鲜活，独白贴近人物视角。克制使用感叹词，不添加原文没有的卖萌腔或心理描写。",
            short: "轻小说风格，注意节奏，不加戏。",
            en: "“Great. Another Monday.”译“真好。又是周一。”",
            ja: "「まさか、ここで？」译“不会吧，偏偏在这儿？”",
            caution: "不要为了活泼擅加动作或流行语。",
        },
        "保留日式称谓" => &Style {
            rule: "保留日式称谓。尊重原有称呼的亲疏差异，如学园场景下的前辈、老师、君、酱。随关系变化调整称呼。未出现的敬称不要添加。",
            short: "保留日式称谓，如前辈，勿擅加敬称。",
            en: "“Wait, Senpai!”译“等等，前辈！”",
            ja: "「先輩、また明日」译“前辈，明天见。”",
            caution: "不确定性别时不要把前辈指定为学长或学姐。",
        },
        _ => &Style {
            rule: "自然流畅。对白用地道口语，旁白清晰凝练。允许调整语序和省略中文里多余的代词，保留语气强弱。",
            short: "自然流畅，对话口语化。",
            en: "“I'm all ears.”译“我听着呢。”",
            ja: "「無理しないでね」译“别勉强自己啊。”",
            caution: "勿逐词硬译或弱化拒绝、否定。",
        },
    }
}
