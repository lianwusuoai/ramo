use super::*;

/// 英文界面从任何模板新建，内容里都不能混进中文；繁体用繁体。
#[test]
fn templates_are_filled_in_the_interface_language() {
    let cjk = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let mut s = Session::blank();
    for (command, list, param) in [
        ("file.newFromTemplate", "templates", "template"),
        ("file.newFromLibrary", "items", "item"),
    ] {
        let all = ok(&mut s, command, json!({ "list": true }));
        for entry in all[list].as_array().unwrap() {
            for language in ["en", "de"] {
                s.set_system_language(language);
                let args = json!({ param: entry["id"], "discardChanges": true });
                ok(&mut s, command, args);
                let text = tree(&mut s, 0);
                assert!(!cjk(&text), "{} {language}：{text}", entry["id"]);
            }
        }
    }
    s.set_system_language("zh-TW");
    let args = json!({ "template": "project-plan", "discardChanges": true });
    ok(&mut s, "file.newFromTemplate", args);
    assert!(tree(&mut s, 0).contains("目標與範圍"));
}

#[test]
fn new_from_template_and_library_build_structured_maps() {
    let mut s = Session::blank();

    let list = ok(&mut s, "file.newFromTemplate", json!({ "list": true }));
    assert!(list["templates"].as_array().unwrap().len() >= 9);

    let created = ok(
        &mut s,
        "file.newFromTemplate",
        json!({ "template": "project-plan", "title": "Q4 发布计划" }),
    );
    assert_eq!(created["template"], "project-plan");
    assert!(created["topics"].as_u64().unwrap() >= 8);
    assert_eq!(
        ok(&mut s, "doc.outline", json!({}))[0]["title"],
        "Q4 发布计划"
    );

    // 脏文档未传 discardChanges 时拒绝替换
    let r = root(&mut s, 0);
    add(&mut s, &r, "未保存改动");
    assert_eq!(
        run(
            &mut s,
            "file.newFromLibrary",
            json!({ "item": "decision-tree" })
        )
        .unwrap_err()
        .code(),
        "unsaved"
    );

    let lib_list = ok(&mut s, "file.newFromLibrary", json!({ "list": true }));
    assert!(lib_list["items"].as_array().unwrap().len() >= 5);

    let lib = ok(
        &mut s,
        "file.newFromLibrary",
        json!({ "item": "decision-tree", "discardChanges": true }),
    );
    assert_eq!(lib["item"], "decision-tree");
    assert!(lib["topics"].as_u64().unwrap() >= 8);
}

#[test]
fn file_cache_and_version_history_roundtrip() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "初版分支");
    let snap = ok(
        &mut s,
        "file.fileCache",
        json!({ "action": "snapshot", "title": "备份1" }),
    );
    let cache_id = snap["id"].as_str().unwrap().to_string();
    assert_eq!(
        ok(&mut s, "file.fileCache", json!({ "action": "list" }))["count"],
        1
    );

    let ver = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "create", "label": "里程碑 v1" }),
    );
    let ver_id = ver["id"].as_str().unwrap().to_string();

    add(&mut s, &r, "后续分支");
    assert_eq!(s.doc().live_count(), 3);

    // 恢复缓存
    let restored = ok(
        &mut s,
        "file.fileCache",
        json!({ "action": "restore", "id": cache_id, "discardChanges": true }),
    );
    assert_eq!(restored["topics"], 2);
    assert_eq!(
        ok(&mut s, "file.fileCache", json!({ "action": "clear" }))["cleared"],
        1
    );

    // 恢复版本历史
    let v_restored = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "restore", "version": ver_id, "discardChanges": true }),
    );
    assert_eq!(v_restored["topics"], 2);
    assert_eq!(
        ok(&mut s, "file.versionHistory", json!({ "action": "list" }))["count"],
        1
    );
}

#[test]
fn set_password_open_encrypted_undo_redo_and_readonly() {
    let dir = TempDir::new("encrypted");
    let path = dir.path("secret.xmind");

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "机密条目");

    let set = ok(
        &mut s,
        "file.setPassword",
        json!({ "password": "alpha-123", "hint": "希腊字母" }),
    );
    assert_eq!(set["protected"], true);
    assert_eq!(set["hint"], "希腊字母");

    // 撤销与重做密码设置
    ok(&mut s, "edit.undo", json!({}));
    assert!(s.doc().sheets()[0].extra.get("extensions").is_none());
    ok(&mut s, "edit.redo", json!({}));

    ok(&mut s, "file.saveAs", json!({ "path": path }));

    // 打开加密文件：先读提示、再输错密码、再输对密码
    let mut reader = Session::blank();
    let hint = ok(
        &mut reader,
        "file.openEncrypted",
        json!({ "path": path, "hintOnly": true }),
    );
    assert_eq!(hint["encrypted"], true);
    assert_eq!(hint["hint"], "希腊字母");

    assert!(
        run(
            &mut reader,
            "file.openEncrypted",
            json!({ "path": path, "password": "wrong" })
        )
        .is_err()
    );

    let opened = ok(
        &mut reader,
        "file.openEncrypted",
        json!({ "path": path, "password": "alpha-123" }),
    );
    assert_eq!(opened["unlocked"], true);
    assert_eq!(opened["topics"], 2);

    // 移除密码需校验旧密码
    assert!(run(&mut reader, "file.setPassword", json!({ "remove": true })).is_err());
    let removed = ok(
        &mut reader,
        "file.setPassword",
        json!({ "currentPassword": "alpha-123", "remove": true }),
    );
    assert_eq!(removed["protected"], false);

    // 只读文件拒绝 setPassword
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "file.setPassword", json!({ "password": "123" }))
            .unwrap_err()
            .code(),
        "read-only"
    );
}

#[test]
fn encrypted_package_hides_plaintext_and_encrypts_attachments_until_unlocked() {
    let dir = TempDir::new("real-encryption-audit");
    let att_file = dir.path("secret-note.txt");
    let att_secret = b"TOP_SECRET_ATTACHMENT_PAYLOAD_999";
    std::fs::write(&att_file, att_secret).unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let secret_topic = add(&mut s, &r, "绝密财务报表2026");
    let att = ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": secret_topic, "path": att_file }),
    );
    let att_entry = att["entry"].as_str().unwrap().to_string();

    ok(
        &mut s,
        "file.setPassword",
        json!({ "password": "Strong!Pass#2026", "hint": "年份口令" }),
    );
    let enc_path = dir.path("vault.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": enc_path }));

    // 1. 直接用普通方式打开：必须只读且无法读到任何正文大纲
    let mut plain_open = Session::open(PathBuf::from(&enc_path).as_path()).unwrap();
    assert!(plain_open.package().is_encrypted());
    assert!(!plain_open.is_readable());
    assert!(matches!(plain_open.access(), Access::ReadOnly(_)));
    assert_eq!(plain_open.doc().live_count(), 0);
    assert!(run(&mut plain_open, "doc.outline", json!({})).is_err());

    // 2. 直接读取 ZIP 内部 content.json 与附件条目：绝不能出现明文标题或附件明文
    let raw_content = plain_open
        .package()
        .entry_bytes("content.json")
        .unwrap()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&raw_content).contains("绝密财务报表2026"),
        "加密后的 content.json 不得包含明文标题"
    );
    let raw_att = plain_open
        .package()
        .entry_bytes(&att_entry)
        .unwrap()
        .unwrap();
    assert!(
        !raw_att.windows(att_secret.len()).any(|w| w == att_secret),
        "加密后的附件条目不得包含明文字节"
    );

    // 3. 验证 manifest.json 符合原版 encryption-data 与 password-hint 结构
    let manifest_raw = plain_open
        .package()
        .entry_bytes("manifest.json")
        .unwrap()
        .unwrap();
    let manifest: Value = serde_json::from_slice(&manifest_raw).unwrap();
    assert_eq!(manifest["password-hint"], "年份口令");
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["algorithm-name"],
        "AES/CBC/PKCS5Padding"
    );
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["key-derivation-name"],
        "PBKDF2WithHmacSHA512"
    );
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["size"],
        128
    );
    assert_eq!(
        manifest["file-entries"]["content.json"]["encryption-data"]["iteration-count"],
        1024
    );

    // 4. 错误口令必须被拒绝，正确口令能完整解密正文和附件
    let mut reader = Session::blank();
    assert!(
        run(
            &mut reader,
            "file.openEncrypted",
            json!({ "path": enc_path, "password": "wrong-password" })
        )
        .is_err()
    );
    let unlocked = ok(
        &mut reader,
        "file.openEncrypted",
        json!({ "path": enc_path, "password": "Strong!Pass#2026" }),
    );
    assert_eq!(unlocked["encrypted"], true);
    assert_eq!(unlocked["unlocked"], true);
    assert_eq!(unlocked["topics"], 2);
    assert!(tree(&mut reader, 0).contains("绝密财务报表2026"));

    // 解密后的包内附件也可正常导出并逐字节一致
    let extracted_att = dir.path("decrypted-note.txt");
    ok(
        &mut reader,
        "export.saveAttachment",
        json!({ "topic": secret_topic, "path": extracted_att }),
    );
    assert_eq!(std::fs::read(&extracted_att).unwrap(), att_secret);

    // 5. 移除密码后再保存，恢复为明文可读包，且附件完好无损
    ok(
        &mut reader,
        "file.setPassword",
        json!({ "currentPassword": "Strong!Pass#2026", "remove": true }),
    );
    let plain_path = dir.path("unencrypted.xmind");
    ok(&mut reader, "file.saveAs", json!({ "path": plain_path }));
    let mut reopened_plain = Session::open(PathBuf::from(&plain_path).as_path()).unwrap();
    assert!(!reopened_plain.package().is_encrypted());
    assert!(reopened_plain.is_readable());
    assert!(tree(&mut reopened_plain, 0).contains("绝密财务报表2026"));
    assert_eq!(
        reopened_plain
            .package()
            .entry_bytes(&att_entry)
            .unwrap()
            .unwrap(),
        att_secret
    );
}

#[test]
fn file_cache_persists_to_disk_and_recovers_after_crash_restart() {
    let dir = TempDir::new("crash-recovery-cache");
    let cache_dir = dir.path("autosave");

    // 1. 模拟编辑中触发持久化自动备份，随后进程崩溃（丢弃原会话）
    let snap_id = {
        let mut s = Session::blank();
        let skipped = ok(
            &mut s,
            "file.fileCache",
            json!({ "action": "autoBackup", "cacheDir": cache_dir }),
        );
        assert_eq!(skipped["skipped"], true);

        let r = root(&mut s, 0);
        let p = add(&mut s, &r, "崩溃前未保存节点");
        add(&mut s, &p, "重要子节点");
        let snap = ok(
            &mut s,
            "file.fileCache",
            json!({ "action": "autoBackup", "cacheDir": cache_dir, "title": "崩溃前快照" }),
        );
        assert_eq!(snap["persisted"], true);
        assert!(PathBuf::from(snap["file"].as_str().unwrap()).is_file());
        snap["id"].as_str().unwrap().to_string()
    };

    // 2. 全新空会话重启后，能列出磁盘持久化快照并完整恢复树结构
    let mut fresh = Session::blank();
    let listed = ok(
        &mut fresh,
        "file.fileCache",
        json!({ "action": "list", "cacheDir": cache_dir }),
    );
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["items"][0]["id"], snap_id);
    assert_eq!(listed["items"][0]["persisted"], true);

    let restored = ok(
        &mut fresh,
        "file.fileCache",
        json!({ "action": "restore", "id": snap_id, "cacheDir": cache_dir }),
    );
    assert_eq!(restored["restoredFromDisk"], true);
    assert_eq!(restored["topics"], 3);
    let outline = tree(&mut fresh, 0);
    assert!(outline.contains("崩溃前未保存节点"));
    assert!(outline.contains("  重要子节点"));

    // 3. 清空后磁盘快照同步清理
    let cleared = ok(
        &mut fresh,
        "file.fileCache",
        json!({ "action": "clear", "cacheDir": cache_dir }),
    );
    assert_eq!(cleared["cleared"], 1);
    assert_eq!(
        ok(
            &mut fresh,
            "file.fileCache",
            json!({ "action": "list", "cacheDir": cache_dir })
        )["count"],
        0
    );
}

#[test]
fn repair_open_recovers_hierarchy_resources_and_reports_losses() {
    let dir = TempDir::new("repair-damaged-xmind");
    let img_bytes = {
        let mut buf = Vec::new();
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 180, 90, 255]));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };

    // 构造含重复 ID、缺失资源断链、断链关系线但带完好层级与完好图片的受损 .xmind 包
    let damaged_content = json!([
        {
            "id": "s1",
            "title": "受损主画布",
            "rootTopic": {
                "id": "r1",
                "title": "项目根",
                "children": {
                    "attached": [
                        {
                            "id": "dup-id",
                            "title": "一级节点",
                            "notes": { "plain": { "content": "重要说明" } },
                            "image": { "src": "xap:resources/good.png", "width": 4, "height": 4 },
                            "children": {
                                "attached": [
                                    {
                                        "id": "dup-id",
                                        "title": "二级子节点（重复ID）",
                                        "href": "xap:resources/missing-file.pdf"
                                    }
                                ]
                            }
                        }
                    ]
                }
            },
            "relationships": [
                { "id": "rel-bad", "end1Id": "r1", "end2Id": "non-existent" }
            ]
        },
        {
            "id": "s-broken",
            "title": "无根画布"
        }
    ])
    .to_string();

    let pkg = stored_zip(&[
        ("content.json", damaged_content.as_bytes()),
        ("metadata.json", b"{}"),
        ("resources/good.png", &img_bytes),
    ]);
    let damaged_path = dir.path("damaged.xmind");
    std::fs::write(&damaged_path, &pkg).unwrap();

    // 普通打开因重复 ID 只能只读
    let normal = Session::open(PathBuf::from(&damaged_path).as_path()).unwrap();
    assert!(matches!(normal.access(), Access::ReadOnly(_)));

    // file.repairOpen 结构化修复：恢复层级、笔记、真实图片资源，并详报修复动作与损失清单
    let mut s = Session::blank();
    let res = ok(&mut s, "file.repairOpen", json!({ "path": damaged_path }));
    assert_eq!(res["repaired"], true);
    assert_eq!(res["recoveredSheets"], 1);
    assert_eq!(res["recoveredTopics"], 3);
    assert_eq!(res["recoveredResources"], 1);
    assert!(matches!(s.access(), Access::Editable));

    let outline = tree(&mut s, 0);
    assert!(outline.contains("项目根"));
    assert!(outline.contains("  一级节点"));
    assert!(outline.contains("    二级子节点（重复ID）"));

    let actions = res["repairActions"].as_array().unwrap();
    assert!(
        actions
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("重复主题 ID")),
        "应记录重复 ID 修复动作：{actions:?}"
    );
    let losses = res["losses"].as_array().unwrap();
    assert!(
        losses
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("missing-file.pdf")),
        "应报告丢失附件引用：{losses:?}"
    );
    assert!(
        losses
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("rel-bad")),
        "应报告丢弃断链关系线：{losses:?}"
    );
    assert!(
        losses
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("rootTopic")),
        "应报告丢弃缺失 rootTopic 的画布：{losses:?}"
    );

    // 验证完好图片资源已真实恢复进包，可逐字节导出
    let node_id = id(&mut s, "一级节点");
    let out_img = dir.path("recovered.png");
    ok(
        &mut s,
        "export.saveTopicImage",
        json!({ "topic": node_id, "path": out_img }),
    );
    assert_eq!(std::fs::read(&out_img).unwrap(), img_bytes);
}

#[test]
fn security_prompt_enforced_before_opening_external_links_and_attachments() {
    let dir = TempDir::new("security-enforcement");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let t_web = add(&mut s, &r, "外网");
    let t_sh = add(&mut s, &r, "危险脚本");
    let t_att = add(&mut s, &r, "危险附件");

    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": t_web, "url": "https://untrusted.example/page" }),
    );
    ok(
        &mut s,
        "insert.fileLink",
        json!({ "topic": t_sh, "path": "/tmp/install.sh" }),
    );

    let script_src = dir.path("run.sh");
    std::fs::write(&script_src, b"#!/bin/sh\necho hi\n").unwrap();
    ok(
        &mut s,
        "insert.attachment",
        json!({ "topic": t_att, "path": script_src }),
    );

    // 1. 未信任外链：link.open 必须提示 blockedBySecurity / requiresPrompt，confirmed=true 后放行
    let web_blocked = ok(&mut s, "link.open", json!({ "topic": t_web }));
    assert_eq!(web_blocked["opened"], false);
    assert_eq!(web_blocked["blockedBySecurity"], true);
    assert_eq!(web_blocked["requiresPrompt"], true);
    let web_ok = ok(
        &mut s,
        "link.open",
        json!({ "topic": t_web, "confirmed": true, "trust": true }),
    );
    assert_eq!(web_ok["opened"], true);
    assert_eq!(web_ok["blockedBySecurity"], false);
    // 加入白名单后无需再次确认
    let web_trusted = ok(&mut s, "link.open", json!({ "topic": t_web }));
    assert_eq!(web_trusted["opened"], true);

    // 2. 高危脚本链接：未确认时硬拦截报错，confirmed=true 后放行
    assert!(run(&mut s, "link.open", json!({ "topic": t_sh })).is_err());
    let sh_ok = ok(
        &mut s,
        "link.open",
        json!({ "topic": t_sh, "confirmed": true }),
    );
    assert_eq!(sh_ok["opened"], true);

    // 3. 高危可执行附件：saveAndOpen 未确认硬拦截且不落盘，saveOnly 或 confirmed=true 允许
    let out_sh = dir.path("extracted.sh");
    assert!(
        run(
            &mut s,
            "file.openAttachment",
            json!({ "topic": t_att, "path": out_sh, "mode": "saveAndOpen" })
        )
        .is_err()
    );
    assert!(!PathBuf::from(&out_sh).exists());
    let saved_only = ok(
        &mut s,
        "file.openAttachment",
        json!({ "topic": t_att, "path": out_sh, "mode": "saveOnly" }),
    );
    assert_eq!(saved_only["openAllowed"], false);
    assert!(PathBuf::from(&out_sh).is_file());
    let opened_confirmed = ok(
        &mut s,
        "file.openAttachment",
        json!({ "topic": t_att, "path": out_sh, "mode": "saveAndOpen", "overwrite": true, "confirmed": true }),
    );
    assert_eq!(opened_confirmed["openAllowed"], true);
}

#[test]
fn close_file_repair_open_and_open_attachment() {
    let dir = TempDir::new("close-repair-attach");

    // file.closeFile 未保存警告与确认关闭
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "未保存修改");
    let warn = ok(&mut s, "file.closeFile", json!({}));
    assert_eq!(warn["closed"], false);
    assert_eq!(warn["needsConfirmation"], true);
    let closed = ok(&mut s, "file.closeFile", json!({ "discardChanges": true }));
    assert_eq!(closed["closed"], true);
    assert!(!s.is_dirty());

    // file.repairOpen 修复损坏文件
    let broken_path = dir.path("broken.xmind");
    std::fs::write(
        &broken_path,
        r#"[{"id":"s1","rootTopic":{"id":"r1","title":"受损导图","children":{"attached":[{"id":"c1","title":"抢救分支"}]}}}]"#,
    )
    .unwrap();
    let repaired = ok(&mut s, "file.repairOpen", json!({ "path": broken_path }));
    assert_eq!(repaired["repaired"], true);
    assert!(repaired["recoveredTopics"].as_u64().unwrap() >= 2);

    // file.openAttachment 提取真实样本附件
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmindparser-zen-attachment-callout.xmind");
    let mut att_session = Session::open(&sample).unwrap();
    let att_topic = att_session
        .doc()
        .walk(att_session.doc().sheets()[0].root)
        .find_map(|k| {
            let t = att_session.doc().topic(k)?;
            t.extra
                .get("href")
                .and_then(Value::as_str)
                .filter(|h| h.starts_with("xap:resources/"))
                .map(|_| t.id.clone())
        })
        .unwrap();
    let out_file = dir.path("extracted.bin");
    let opened = ok(
        &mut att_session,
        "file.openAttachment",
        json!({ "topic": att_topic, "path": out_file, "mode": "saveAndOpen" }),
    );
    assert_eq!(opened["openRequested"], true);
    assert!(opened["bytes"].as_u64().is_some());
    assert!(PathBuf::from(&out_file).exists());
}

#[test]
fn version_history_persists_across_sessions() {
    let store_dir = TempDir::new("version-store");
    let store_str = store_dir.0.display().to_string();

    let mut s = Session::blank_seeded(401);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "项目计划" }),
    );
    add(&mut s, &r, "里程碑一");
    add(&mut s, &r, "里程碑二");

    // file.versionHistory 跨全新会话持久化列出与恢复
    let v1 = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "create", "label": "审定版 v1", "docKey": "plan-doc", "storeDir": store_str }),
    );
    assert_eq!(v1["persisted"], true);
    add(&mut s, &r, "后续临时改动");
    let _v2 = ok(
        &mut s,
        "file.versionHistory",
        json!({ "action": "create", "label": "草稿 v2", "docKey": "plan-doc", "storeDir": store_str }),
    );

    let mut restarted = Session::blank_seeded(403);
    let hist = ok(
        &mut restarted,
        "file.versionHistory",
        json!({ "action": "list", "docKey": "plan-doc", "storeDir": store_str }),
    );
    assert_eq!(hist["count"], 2);
    let restored = ok(
        &mut restarted,
        "file.versionHistory",
        json!({
            "action": "restore",
            "version": v1["id"].as_str().unwrap(),
            "docKey": "plan-doc",
            "storeDir": store_str,
            "discardChanges": true
        }),
    );
    assert_eq!(restored["verified"], true);
    assert_eq!(restored["topics"], 3);
}

#[test]
fn beta_protected_document_refuses_plain_cache() {
    let dir = TempDir::new("beta-protected-cache");
    let mut s = Session::blank();
    ok(
        &mut s,
        "file.setPassword",
        json!({"password":"Example-Only-2030!"}),
    );
    assert!(
        run(
            &mut s,
            "file.fileCache",
            json!({"action":"autoBackup","cacheDir":dir.path("cache")})
        )
        .is_err()
    );
    assert!(!std::path::Path::new(&dir.path("cache")).exists());
}

#[test]
fn beta_alias_save_cannot_overwrite_external_changes() {
    let dir = TempDir::new("beta-alias");
    let path = dir.path("original.xmind");
    let mut s = Session::blank();
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let parent = root(&mut s, 0);
    add(&mut s, &parent, "我改的");
    std::fs::write(&path, b"external update").unwrap();
    std::fs::create_dir_all(dir.path("sub")).unwrap();
    let alias = dir.path("sub/../original.xmind");
    assert!(matches!(
        run(
            &mut s,
            "file.saveAs",
            json!({"path":alias,"overwrite":true})
        ),
        Err(CommandError::Conflict(_))
    ));
    assert_eq!(std::fs::read(path).unwrap(), b"external update");
}

#[test]
fn beta_recovery_restart_is_unsaved_and_preserves_original() {
    use mm_session::recovery::Recovery;
    use std::time::{Duration, Instant};
    let dir = TempDir::new("beta-recovery-restart");
    let drafts = PathBuf::from(dir.path("drafts"));
    let mut s = Session::blank();
    let path = dir.path("original.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let original = std::fs::read(&path).unwrap();
    let parent = root(&mut s, 0);
    add(&mut s, &parent, "草稿中文");
    let now = Instant::now();
    {
        let mut r = Recovery::open(drafts.clone()).unwrap();
        assert!(Recovery::open(drafts.clone()).is_err());
        assert!(r.tick(&s, now).unwrap().is_some());
        assert!(r.tick(&s, now + Duration::from_secs(3)).unwrap().is_none());
    }
    let mut r = Recovery::open(drafts).unwrap();
    let mut fresh = Session::blank();
    let draft = r.available()[0].clone();
    r.restore(&mut fresh, &draft).unwrap();
    assert!(fresh.path().is_none() && fresh.is_dirty());
    assert!(tree(&mut fresh, 0).contains("草稿中文"));
    assert!(run(&mut fresh, "file.save", json!({})).is_err());
    ok(
        &mut fresh,
        "file.saveAs",
        json!({"path":dir.path("recovered.xmind")}),
    );
    r.tick(&fresh, now).unwrap();
    assert_eq!(original, std::fs::read(path).unwrap());
    assert!(!PathBuf::from(dir.path(&format!("drafts/{draft}.xmind"))).exists());
}

/// 双击第二个文件会另开一个窗口：它也要有自动恢复，崩溃后草稿能找回，
/// 而且不能拿走还开着的窗口的草稿。
#[test]
fn every_window_keeps_its_own_drafts_and_the_next_start_adopts_crashed_ones() {
    use mm_session::recovery::Recovery;
    use std::time::{Duration, Instant};
    let dir = TempDir::new("recovery-windows");
    let base = PathBuf::from(dir.path("drafts"));
    let now = Instant::now();
    let write = |r: &mut Recovery, title: &str| {
        let mut s = Session::blank();
        let parent = root(&mut s, 0);
        add(&mut s, &parent, title);
        r.tick(&s, now).unwrap();
        r.tick(&s, now + Duration::from_secs(3)).unwrap();
    };
    let mut first = Recovery::open_window(base.clone()).unwrap();
    let mut second = Recovery::open_window(base.clone()).unwrap();
    write(&mut first, "第一个窗口");
    write(&mut second, "第二个窗口");

    // 第二个窗口崩溃。第一个还开着，它的草稿不能出现在新窗口里。
    drop(second);
    let mut third = Recovery::open_window(base.clone()).unwrap();
    assert_eq!(third.available().len(), 1);
    let draft = third.available()[0].clone();
    let mut fresh = Session::blank();
    third.restore(&mut fresh, &draft).unwrap();
    assert!(tree(&mut fresh, 0).contains("第二个窗口"));

    // 全部崩溃后重新启动，两份都在。
    drop(first);
    drop(third);
    let all = Recovery::open_window(base).unwrap();
    assert_eq!(all.available().len(), 2, "{:?}", all.available());
}

#[test]
fn local_history_survives_restart_compares_and_restores_a_new_tab() {
    let dir = TempDir::new("automatic-versions");
    let path = dir.path("示例.xmind");
    let prefs = dir.path("preferences.json");
    let mut s = Session::blank();
    s.load_preferences(prefs.clone().into()).unwrap();
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let original = std::fs::read(&path).unwrap();
    let id = root(&mut s, 0);
    add(&mut s, &id, "已保存的分支");
    ok(&mut s, "file.save", json!({}));
    let mut s = Session::open(std::path::Path::new(&path)).unwrap();
    s.load_preferences(prefs.into()).unwrap();
    let list = ok(&mut s, "file.localHistory", json!({}));
    assert_eq!(list["count"], 1);
    let version = list["versions"][0]["id"].clone();
    add(&mut s, &id, "本地修改");
    let diff = ok(
        &mut s,
        "file.localHistory",
        json!({"action":"compare","version":version}),
    );
    assert_eq!(diff["added"], 2);
    assert_eq!(diff["removed"], 0);
    assert!(
        run(
            &mut s,
            "file.localHistory",
            json!({"action":"copy","version":"../bad"})
        )
        .is_err()
    );
    ok(
        &mut s,
        "file.localHistory",
        json!({"action":"copy","version":version}),
    );
    assert!(s.path().is_none() && s.is_dirty());
    assert_eq!(s.doc().live_count(), 1);
    assert_eq!(s.tabs().count(), 2);
    assert_eq!(s.tabs().next().unwrap().doc().live_count(), 3);
    assert!(s.tabs().next().unwrap().is_dirty());
    assert_ne!(std::fs::read(&path).unwrap(), original);
    assert_eq!(
        Session::open(std::path::Path::new(&path))
            .unwrap()
            .doc()
            .live_count(),
        2
    );
}

#[test]
fn local_history_rejects_corruption_and_never_archives_protected_content() {
    let dir = TempDir::new("archive-security");
    let path = dir.path("test.xmind");
    let base = std::path::PathBuf::from(dir.path("Versions"));
    let mut s = Session::blank();
    s.load_preferences(dir.path("prefs.json").into()).unwrap();
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let id = root(&mut s, 0);
    add(&mut s, &id, "新分支");
    ok(&mut s, "file.save", json!({}));
    let v = ok(&mut s, "file.localHistory", json!({}))["versions"][0]["id"].clone();
    let slot = base
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("0.version");
    let mut bytes = std::fs::read(&slot).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&slot, &bytes).unwrap();
    assert!(
        run(
            &mut s,
            "file.localHistory",
            json!({"action":"copy","version":v})
        )
        .is_err()
    );
    assert_eq!(s.tabs().count(), 1);
    let set = ok(
        &mut s,
        "file.setPassword",
        json!({"password":"test-local-only"}),
    );
    ok(&mut s, "file.save", json!({}));
    assert_eq!(slot.parent().unwrap().read_dir().unwrap().count(), 1);
    assert!(run(&mut s, "file.localHistory", json!({})).is_err());
    // 加密前留下的明文版本：要说出来，也要能清掉。
    assert_eq!(set["unencryptedVersions"], 1);
    ok(&mut s, "file.localHistory", json!({"action": "clear"}));
    assert_eq!(slot.parent().unwrap().read_dir().unwrap().count(), 0);
}

#[test]
fn local_history_reports_sibling_order_and_sheet_properties() {
    let dir = TempDir::new("history-order");
    let mut s = Session::blank();
    s.load_preferences(dir.path("prefs.json").into()).unwrap();
    let r = root(&mut s, 0);
    let first = add(&mut s, &r, "甲");
    add(&mut s, &r, "乙");
    ok(
        &mut s,
        "file.saveAs",
        json!({"path":dir.path("甲乙.xmind")}),
    );
    ok(
        &mut s,
        "topic.move",
        json!({"topic":first,"parent":r,"index":1}),
    );
    ok(
        &mut s,
        "sheet.rename",
        json!({"sheet":0,"title":"新画布名"}),
    );
    ok(&mut s, "file.save", json!({}));
    let list = ok(&mut s, "file.localHistory", json!({}));
    let d = ok(
        &mut s,
        "file.localHistory",
        json!({"action":"compare","version":list["versions"][0]["id"]}),
    );
    assert_eq!(d["reorderedGroups"], 1);
    assert_eq!(d["changedSheets"], 1);
    assert_eq!(d["changed"], 0);
}

#[test]
fn every_template_opens_with_unique_ids_and_no_empty_titles() {
    let mut s = Session::blank();
    let list = ok(&mut s, "file.newFromTemplate", json!({ "list": true }));
    let templates = list["templates"].as_array().unwrap().clone();
    assert!(templates.len() >= 34, "{}", templates.len());
    let mut seen = std::collections::BTreeSet::new();
    for t in &templates {
        assert!(seen.insert(t["id"].as_str().unwrap().to_string()));
        ok(
            &mut s,
            "file.newFromTemplate",
            json!({ "template": t["id"], "discardChanges": true }),
        );
        let doc = s.doc();
        let mut stack = vec![doc.sheets()[0].root];
        while let Some(key) = stack.pop() {
            let topic = doc.topic(key).unwrap();
            assert!(!topic.title_str().trim().is_empty(), "{}", t["id"]);
            stack.extend(topic.children());
        }
        assert!(
            mm_layout::layout_sheet(doc, 0, &mm_export::FontMeasurer, &Default::default())
                .is_some()
        );
    }
}

#[test]
fn every_palette_keeps_text_and_lines_readable() {
    use mm_layout::Color;
    let color = |text: &str| Color::parse(text).unwrap();
    for p in mm_session::commands::PALETTES {
        let (paper, ink) = (color(p.paper), color(p.ink));
        assert!(paper.contrast(ink) >= 7.0, "{} 正文", p.id);
        assert!(color(p.main).contrast(ink) >= 7.0, "{} 主分支", p.id);
        for line in p.lines.split(' ') {
            assert!(color(line).contrast(paper) >= 3.0, "{} 连线 {line}", p.id);
        }
    }
}

/// 一百套配色要真的各不相同：任意两套摆在一起，总有一处看得出区别；同一套里四条线也分得开。
#[test]
fn the_hundred_palettes_are_all_visibly_different() {
    let mut s = Session::blank();
    let list = ok(&mut s, "theme.colorTheme", json!({"list": true}));
    assert!(!s.is_dirty(), "只列清单不能改导图");
    let all = list["palettes"].as_array().unwrap();
    assert!(all.len() >= 100, "{}", all.len());
    let rgb = |v: &serde_json::Value| -> Vec<i32> {
        let text = v.as_str().unwrap();
        let byte = |i: usize| i32::from_str_radix(&text[i..i + 2], 16).unwrap();
        vec![byte(1), byte(3), byte(5)]
    };
    let colors = |p: &serde_json::Value| -> Vec<Vec<i32>> {
        let mut all = vec![rgb(&p["background"]), rgb(&p["ink"]), rgb(&p["main"])];
        all.extend(p["lines"].as_array().unwrap().iter().map(rgb));
        assert_eq!(all.len(), 7, "{p}");
        all
    };
    let gap = |a: &[i32], b: &[i32]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<i32>();
    let mut groups = std::collections::BTreeMap::new();
    for (i, p) in all.iter().enumerate() {
        *groups.entry(p["group"].as_str().unwrap()).or_insert(0) += 1;
        let mine = colors(p);
        for a in 3..7 {
            for b in a + 1..7 {
                assert!(gap(&mine[a], &mine[b]) >= 30, "{} 的线太像", p["id"]);
            }
        }
        for q in &all[..i] {
            assert_ne!(p["id"], q["id"]);
            assert_ne!(p["name"], q["name"]);
            let far = mine.iter().zip(colors(q)).map(|(a, b)| gap(a, &b)).max();
            assert!(far >= Some(48), "{} 和 {} 太像：{far:?}", p["id"], q["id"]);
        }
    }
    assert_eq!(groups.len(), mm_session::commands::PALETTE_GROUPS.len());

    ok(&mut s, "theme.colorTheme", json!({"id": "jade-dark"}));
    assert_eq!(
        s.doc().sheets()[0].extra["theme"]["colorThemeId"],
        "jade-dark"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert!(!s.doc().sheets()[0].extra.contains_key("theme"));
    assert!(run(&mut s, "theme.colorTheme", json!({})).is_err());
}

/// 默认每天自动查一次更新；关掉就不查，跳过的版本记得住，重启后也一样。
#[test]
fn update_reminder_is_on_by_default_and_checks_at_most_once_a_day() {
    let dir = TempDir::new("update-reminder");
    let path = PathBuf::from(dir.path("preferences.json"));
    let day = 24 * 60 * 60;
    let now = 1_800_000_000;
    // 没有配置文件的会话（测试、命令行）从不自动联网。
    assert!(!Session::blank().claim_update_check(now));

    let mut s = Session::blank();
    s.load_preferences(path.clone()).unwrap();
    assert!(s.update_reminder() && s.claim_update_check(now));
    let mut next = Session::blank();
    next.load_preferences(path.clone()).unwrap();
    assert!(!next.claim_update_check(now + day - 1));
    assert!(next.claim_update_check(now + day));
    assert!(next.claim_update_check(now), "时钟往回调过，照常查");

    let skip = ok(&mut next, "pref.updateReminder", json!({"skip": "0.17"}));
    assert_eq!(skip, json!({"enabled": true, "skipped": "0.17"}));
    assert!(run(&mut next, "pref.updateReminder", json!({"skip": "新版"})).is_err());
    ok(&mut next, "pref.updateReminder", json!({"enabled": false}));
    let mut last = Session::blank();
    last.load_preferences(path).unwrap();
    assert!(!last.claim_update_check(now + 9 * day));
    assert_eq!(last.skipped_update(), Some("0.17"));
}

/// 一个标签页的草稿写不进去时，别的标签页照样要有草稿。
#[test]
fn one_tab_that_cannot_be_drafted_does_not_stop_the_others() {
    let dir = TempDir::new("draft-one-fails");
    let drafts = PathBuf::from(dir.path("Recovery"));
    let mut r = mm_session::recovery::Recovery::open(drafts.clone()).unwrap();
    let mut s = Session::blank();
    let id = root(&mut s, 0);
    add(&mut s, &id, "第一页");
    let now = std::time::Instant::now();
    let later = |n: u64| now + std::time::Duration::from_secs(n);
    r.tick(&s, now).unwrap();
    r.tick(&s, later(3)).unwrap();
    // 第一页的草稿位置被一个文件夹占住，再也写不进去。
    let first = std::fs::read_dir(&drafts)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "xmind"))
        .unwrap();
    std::fs::remove_file(&first).unwrap();
    std::fs::create_dir(&first).unwrap();
    add(&mut s, &id, "第一页又改了");
    ok(&mut s, "file.newTab", json!({}));
    let id = root(&mut s, 0);
    add(&mut s, &id, "第二页");
    r.tick(&s, later(4)).unwrap();
    assert!(r.tick(&s, later(7)).is_err());
    let files = std::fs::read_dir(&drafts)
        .unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_file())
        .count();
    assert_eq!(files, 2, "锁文件之外应该有第二页的草稿");
}

fn saved_readable(path: &str) -> bool {
    Session::open(std::path::Path::new(path))
        .unwrap()
        .is_readable()
}

fn opens_with(path: &str, password: &str) -> bool {
    Session::open_with_password(std::path::Path::new(path), password).is_ok_and(|s| s.is_readable())
}

/// 设好密码之后不管怎么动画布，存出来的都必须是加密的。
#[test]
fn a_password_survives_moving_and_removing_sheets() {
    let dir = TempDir::new("password-sheets");
    for (i, command) in ["sheet.move", "sheet.remove"].into_iter().enumerate() {
        let mut s = Session::blank();
        ok(&mut s, "sheet.add", json!({}));
        let first = s.doc().sheets()[0].id.clone();
        ok(&mut s, "file.setPassword", json!({"password": "a-1"}));
        let args = match i {
            0 => json!({"sheet": 0, "index": 1}),
            _ => json!({"sheet": 0}),
        };
        ok(&mut s, command, args);
        assert_ne!(s.doc().sheets()[0].id, first);
        let path = dir.path(&format!("{i}.xmind"));
        ok(&mut s, "file.saveAs", json!({"path": path}));
        assert!(!saved_readable(&path), "{command} 之后存成了明文");
        assert!(opens_with(&path, "a-1"));

        let remove = json!({"currentPassword": "a-1", "remove": true});
        ok(&mut s, "file.setPassword", remove);
        ok(&mut s, "file.save", json!({}));
        assert!(saved_readable(&path), "移除密码后应当能直接打开");
        // 去掉密码以后就是普通文件，自动保护（草稿、历史）要恢复工作。
        ok(&mut s, "file.fileCache", json!({"action": "snapshot"}));
    }
}

/// 撤销改密码之后，存盘用的必须是撤销后的那个密码，否则用户打不开自己的文件。
#[test]
fn undoing_a_password_change_goes_back_to_the_old_password() {
    let dir = TempDir::new("password-undo");
    let path = dir.path("p.xmind");
    let change = |s: &mut Session, from: &str, to: &str| {
        let args = json!({"currentPassword": from, "password": to});
        ok(s, "file.setPassword", args);
    };
    let mut s = Session::blank();
    ok(&mut s, "file.setPassword", json!({"password": "old"}));
    change(&mut s, "old", "new");
    ok(&mut s, "edit.undo", json!({}));
    ok(&mut s, "file.saveAs", json!({"path": path}));
    assert!(opens_with(&path, "old") && !opens_with(&path, "new"));

    // 重新打开后改密码再撤销，也一样。
    let mut s = Session::open_with_password(std::path::Path::new(&path), "old").unwrap();
    change(&mut s, "old", "newer");
    ok(&mut s, "edit.undo", json!({}));
    let root = root(&mut s, 0);
    add(&mut s, &root, "改动");
    ok(&mut s, "file.save", json!({}));
    assert!(opens_with(&path, "old") && !opens_with(&path, "newer"));
}

/// 从加密文件里单独存一张画布，也得是加密的；拷到别的文件时不带走密码的摘要。
#[test]
fn sheets_taken_out_of_a_protected_file_stay_protected() {
    let dir = TempDir::new("password-leak");
    let mut s = Session::blank();
    ok(&mut s, "file.setPassword", json!({"password": "a-1"}));
    let path = dir.path("sheet.xmind");
    let args = json!({"sheet": 0, "path": path});
    let saved = ok(&mut s, "file.saveSheetAs", args);
    assert_eq!(saved["encrypted"], true);
    assert!(!saved_readable(&path) && opens_with(&path, "a-1"));

    ok(&mut s, "sheet.copy", json!({"sheet": 0}));
    ok(&mut s, "file.newTab", json!({}));
    ok(&mut s, "sheet.paste", json!({}));
    let path = dir.path("other.xmind");
    ok(&mut s, "file.saveAs", json!({"path": path}));
    let bytes = std::fs::read(&path).unwrap();
    let opened = mm_format_xmind::open(bytes).unwrap();
    let content = opened.package.entry_bytes("content.json").unwrap().unwrap();
    assert!(!String::from_utf8_lossy(&content).contains("ui.password"));
}

#[test]
fn work_templates_have_distinct_ids_and_actionable_branches() {
    let mut s = Session::blank();
    let all = ok(&mut s, "file.newFromTemplate", json!({"list":true}));
    let mut seen = std::collections::HashSet::new();
    for template in all["templates"].as_array().unwrap() {
        assert!(seen.insert(template["id"].as_str().unwrap()));
    }
    assert!(seen.len() > 100);
    for (id, words) in [
        (
            "raci",
            ["R 执行人", "A 最终负责人", "C 咨询对象", "I 知会对象"],
        ),
        ("risk-log", ["发生概率", "影响范围", "检查日期", "负责人"]),
        ("work-breakdown", ["准备", "执行", "检查", "收尾"]),
        ("deliverables", ["设计", "开发", "测试", "交付"]),
    ] {
        ok(
            &mut s,
            "file.newFromTemplate",
            json!({"template":id,"discardChanges":true}),
        );
        let text = tree(&mut s, 0);
        for label in words {
            assert!(text.contains(label), "{id}: {label}");
        }
    }
}
