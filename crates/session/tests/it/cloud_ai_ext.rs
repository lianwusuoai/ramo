use super::*;

#[test]
fn ai_agent_modes() {
    let mut s = Session::blank();
    // 审计依据：模板拼接冒充回答是模拟结果；未配置 provider 必须明确报错。
    let err = run(&mut s, "ai.agent", json!({ "prompt": "总结当前结构" })).unwrap_err();
    assert!(err.to_string().contains("ai.provider") || err.to_string().contains("提供方"));
    // 配置真实进程适配器后对话真实往返
    ok(
        &mut s,
        "ai.provider",
        json!({
            "action": "configure",
            "protocol": "command",
            "command": fake_process(),
            "args": ["emit", "{\"text\":\"真实模型回答\"}"],
            "timeoutMs": 4000
        }),
    );
    let ag = ok(&mut s, "ai.agent", json!({ "prompt": "总结当前结构" }));
    assert_eq!(ag["open"], true);
    assert_eq!(ag["reply"], "真实模型回答");
    assert_eq!(ag["modelUsed"], true);

    let disc = ok(&mut s, "ai.agent.discussion", json!({ "enabled": true }));
    assert_eq!(disc["discussionMode"], true);
    assert_eq!(disc["canMutateMap"], false);

    let idea = ok(
        &mut s,
        "ai.agent.idea",
        json!({ "enabled": true, "mood": "playful" }),
    );
    assert_eq!(idea["enabled"], true);
    assert_eq!(idea["mood"], "playful");
    assert!(run(&mut s, "ai.agent.idea", json!({ "mood": "unknown" })).is_err());

    let depth = ok(&mut s, "ai.agent.depth", json!({ "mode": "deep" }));
    assert_eq!(depth["mode"], "deep");
    let toggled = ok(&mut s, "ai.agent.depth", json!({}));
    assert_eq!(toggled["mode"], "fast");
    assert!(run(&mut s, "ai.agent.depth", json!({ "mode": "turbo" })).is_err());
}
