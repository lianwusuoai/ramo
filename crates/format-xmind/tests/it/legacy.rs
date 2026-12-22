//! 早期 XML 格式转成可编辑文档。

use mm_format_xmind::{Access, Generation, convert_legacy, open};
use mm_model::Slot;
use serde_json::json;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

fn package(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn content(sheets: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><xmap-content xmlns="urn:xmind:xmap:xmlns:content:2.0" xmlns:fo="http://www.w3.org/1999/XSL/Format" xmlns:svg="http://www.w3.org/2000/svg" xmlns:xhtml="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink" version="2.0">{sheets}</xmap-content>"#
    )
}

const STYLES: &str = r##"<xmap-styles xmlns="urn:xmind:xmap:xmlns:style:2.0" xmlns:fo="http://www.w3.org/1999/XSL/Format" xmlns:svg="http://www.w3.org/2000/svg"><styles><style id="red" type="topic"><topic-properties fo:color="#112233" svg:fill="#FF0000"/></style></styles><master-styles><style id="look" name="配色" type="theme"><theme-properties><default-style style-family="mainTopic" style-id="red"/></theme-properties></style></master-styles></xmap-styles>"##;

#[test]
fn every_kind_of_content_is_carried_over() {
    let xml = content(
        r##"<sheet id="s" theme="look"><title>画布</title>
<topic id="root" structure-class="org.xmind.ui.map.unbalanced"><title>中心</title>
<extensions><extension provider="org.xmind.ui.map.unbalanced"><content><right-number>2</right-number></content></extension></extensions>
<boundaries><boundary id="b" range="(0,1)"><title>外框</title></boundary></boundaries>
<summaries><summary id="m" range="(1,1)" topic-id="sum"/></summaries>
<children><topics type="attached">
<topic id="a" branch="folded" style-id="red" xlink:href="https://example.com"><title svg:width="120">甲&#13;
第二行</title><notes><plain>笔记</plain><html><xhtml:p>笔记</xhtml:p></html></notes><labels><label>标签</label></labels><marker-refs><marker-ref marker-id="star-red"/></marker-refs><numbering number-format="org.xmind.numbering.roman"/></topic>
<topic id="b1" xlink:href="xmind:#a"><title>乙</title><xhtml:img xhtml:src="xap:attachments/pic.png" svg:width="30" svg:height="20" align="top"/><children><topics type="callout"><topic id="call"><title>标注</title></topic></topics></children></topic>
</topics><topics type="summary"><topic id="sum"><title>概要</title></topic></topics>
<topics type="detached"><topic id="free"><title>自由</title><position svg:x="100" svg:y="-20.5"/></topic></topics></children></topic>
<relationships><relationship id="r" end1="a" end2="free"><title>联系</title><control-points><control-point index="0" amount="0.5" angle="1.5"/><control-point index="1"><position svg:x="3" svg:y="4"/></control-point></control-points></relationship></relationships>
<legend/></sheet>"##,
    );
    let comments = r#"<comments><comment object-id="a" time="1528440101124" author="某人"><content>批注</content></comment></comments>"#;
    let raw = package(&[
        ("content.xml", xml.as_bytes()),
        ("styles.xml", STYLES.as_bytes()),
        ("comments.xml", comments.as_bytes()),
        ("attachments/pic.png", b"PNG"),
    ]);
    let converted = convert_legacy(&raw).unwrap();
    let doc = &converted.document;
    let get = |id: &str| doc.topic(doc.find(id).unwrap()).unwrap();

    let sheet = &doc.sheets()[0];
    assert_eq!(sheet.title.as_deref(), Some("画布"));
    assert_eq!(
        sheet.extra["theme"]["mainTopic"]["properties"],
        json!({"fo:color": "#112233", "svg:fill": "#FF0000"})
    );
    assert_eq!(
        sheet.extra["relationships"],
        json!([{"id": "r", "end1Id": "a", "end2Id": "free", "title": "联系",
            "controlPoints": {"0": {"amount": 0.5, "angle": 1.5}, "1": {"x": 3, "y": 4}}}])
    );
    let root = get("root");
    assert_eq!(
        root.extra["extensions"][0]["content"],
        json!([{"name": "right-number", "content": "2"}])
    );
    assert_eq!(root.extra["boundaries"][0]["title"], "外框");
    assert_eq!(root.extra["summaries"][0]["topicId"], "sum");
    let order: Vec<&str> = root
        .children()
        .iter()
        .map(|k| doc.topic(*k).unwrap().id.as_str())
        .collect();
    assert_eq!(order, ["a", "b1"]);

    let a = get("a");
    assert_eq!(a.title_str(), "甲\n第二行");
    assert!(a.folded);
    assert_eq!(a.extra["customWidth"], 120);
    assert_eq!(a.extra["href"], "https://example.com");
    assert_eq!(a.extra["notes"]["plain"]["content"], "笔记");
    assert_eq!(a.extra["labels"], json!(["标签"]));
    assert_eq!(a.extra["markers"], json!([{"markerId": "star-red"}]));
    assert_eq!(a.extra["style"]["properties"]["svg:fill"], "#FF0000");
    assert_eq!(
        a.extra["extensions"][0]["content"]["pattern"],
        "numeral-roman"
    );
    assert_eq!(a.extra["comments"][0]["content"], "批注");

    let b = get("b1");
    assert_eq!(b.extra["href"], "xmind:#a");
    assert_eq!(b.extra["image"]["width"], 30);
    let entry = b.extra["image"]["src"].as_str().unwrap();
    let entry = entry.strip_prefix("xap:").unwrap();
    assert_eq!(
        converted.package.entry_bytes(entry).unwrap().as_deref(),
        Some(b"PNG".as_slice())
    );
    assert_eq!(get("call").slot(), &Slot::Aux("callout".into()));
    assert_eq!(get("free").extra["position"], json!({"x": 100, "y": -20.5}));
    assert_eq!(converted.skipped.len(), 1, "{:?}", converted.skipped);
    assert_eq!(converted.skipped["legend"], 1);

    // 副本能写出，重新打开内容不变、可以编辑。
    let written = converted.package.write(doc).unwrap();
    let again = open(written).unwrap();
    assert_eq!(again.package.generation(), Generation::Json);
    assert_eq!(again.package.access(), &Access::Editable);
    assert!(again.document.unwrap().content_eq(doc));
    assert_eq!(
        again.package.entry_bytes(entry).unwrap().as_deref(),
        Some(b"PNG".as_slice())
    );
}

#[test]
fn damaged_details_do_not_lose_topics() {
    // 真实文件里出现过：非法字符引用、重复的主题 ID、缺失的附件、找不到的样式。
    let xml = content(
        r#"<sheet id="s"><topic id="x" style-id="gone"><title>中&#8;心 &#65;&amp;</title><children><topics type="attached"><topic id="x"><title>一</title></topic><topic><title>二</title><xhtml:img xhtml:src="xap:attachments/no.png"/></topic></topics></children></topic></sheet>"#,
    );
    let converted = convert_legacy(&package(&[("content.xml", xml.as_bytes())])).unwrap();
    let doc = &converted.document;
    let titles: Vec<&str> = doc
        .walk(doc.sheets()[0].root)
        .map(|k| doc.topic(k).unwrap().title_str())
        .collect();
    assert_eq!(titles, ["中心 A&", "一", "二"]);
    assert_eq!(converted.skipped["找不到的样式"], 1);
    assert_eq!(converted.skipped["缺失的附件或图片"], 1);
}

#[test]
fn hostile_or_unreadable_input_is_refused() {
    let deep = |n: usize| {
        let open = r#"<topic><children><topics type="attached">"#.repeat(n);
        let close = "</topics></children></topic>".repeat(n);
        content(&format!("<sheet>{open}<topic/>{close}</sheet>"))
    };
    assert!(convert_legacy(&package(&[("content.xml", deep(900).as_bytes())])).is_ok());
    let dtd = r#"<!DOCTYPE a [<!ENTITY b "bbbb">]><xmap-content><sheet><topic><title>&b;</title></topic></sheet></xmap-content>"#;
    for xml in [deep(1_200), content("<sheet/>"), "<a".into(), dtd.into()] {
        let raw = package(&[("content.xml", xml.as_bytes())]);
        assert!(convert_legacy(&raw).is_err());
        // 看不懂时照旧只读打开，原字节还在。
        let opened = open(raw.clone()).unwrap();
        assert!(opened.document.is_none());
        assert_eq!(opened.package.source(), Some(raw.as_slice()));
    }
    let locked = package(&[
        ("content.xml", b"\x01\x02"),
        (
            "META-INF/manifest.xml",
            b"<manifest><file-entry><encryption-data/></file-entry></manifest>",
        ),
    ]);
    assert!(convert_legacy(&locked).is_err_and(|e| e.to_string().contains("加密")));
}
