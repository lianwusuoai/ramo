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

/// 真实旧文件里的备注常有加粗；以前只留纯文本，格式全丢。
#[test]
fn note_formatting_survives_and_the_rest_is_reported() {
    let styles = r##"<xmap-styles xmlns="urn:xmind:xmap:xmlns:style:2.0" xmlns:fo="http://www.w3.org/1999/XSL/Format"><styles>
<style id="b" type="text"><text-properties fo:font-weight="bold"/></style>
<style id="mix" type="text"><text-properties fo:font-style="italic" fo:text-decoration="underline line-through"/></style>
<style id="red" type="text"><text-properties fo:color="#FF0000"/></style>
<style id="plain" type="text"><text-properties fo:font-weight="normal"/></style></styles></xmap-styles>"##;
    let note = |id: &str, plain: &str, html: &str| {
        format!(
            r#"<topic id="{id}"><title>{id}</title><notes><plain>{plain}</plain><html>{html}</html></notes></topic>"#
        )
    };
    let topics = [
        note(
            "bold",
            "a&lt;b 尾&#10;二",
            r#"<xhtml:p><xhtml:span style-id="b">a&lt;b</xhtml:span> 尾</xhtml:p><xhtml:p/><xhtml:p style-id="mix">二</xhtml:p>"#,
        ),
        note(
            "links",
            "安全 危险",
            r#"<xhtml:p><xhtml:a xlink:href="https://example.com/?a=1&amp;b=2">安全</xhtml:a> <xhtml:a xlink:href="javascript:alert(1)">危险</xhtml:a></xhtml:p>"#,
        ),
        note(
            "color",
            "红",
            r#"<xhtml:p><xhtml:span style-id="red">红</xhtml:span></xhtml:p>"#,
        ),
        note(
            "plain",
            "常规",
            r#"<xhtml:p><xhtml:span style-id="plain">常规</xhtml:span></xhtml:p>"#,
        ),
        note(
            "pics",
            "图",
            r#"<xhtml:p>图<xhtml:img xhtml:src="attachments/a.png"/><xhtml:img xhtml:src="attachments/b.png"/></xhtml:p>"#,
        ),
    ]
    .concat();
    let xml = content(&format!(
        r#"<sheet id="s"><topic id="root"><children><topics type="attached">{topics}</topics></children></topic></sheet>"#
    ));
    let raw = package(&[
        ("content.xml", xml.as_bytes()),
        ("styles.xml", styles.as_bytes()),
    ]);
    let converted = convert_legacy(&raw).unwrap();
    let doc = &converted.document;
    let notes = |id: &str| &doc.topic(doc.find(id).unwrap()).unwrap().extra["notes"];

    // 纯文本照旧一字不差，格式另存一份。
    assert_eq!(notes("bold")["plain"]["content"], "a<b 尾\n二");
    assert_eq!(
        notes("bold")["realHTML"]["content"],
        "<p><strong>a&lt;b</strong> 尾</p><p><br/></p><p><em><u><s>二</s></u></em></p>"
    );
    assert_eq!(
        notes("links")["realHTML"]["content"],
        r#"<p><a href="https://example.com/?a=1&amp;b=2">安全</a> 危险</p>"#
    );
    // 没有能带过来的格式就只写纯文本，笔记照样能直接编辑。
    for id in ["color", "plain", "pics"] {
        assert!(notes(id).get("realHTML").is_none(), "{id}");
    }
    let expected = [
        ("笔记里的图片", 2),
        ("笔记里的颜色、字体和对齐", 1),
        ("笔记里不能识别的链接", 1),
    ];
    assert_eq!(
        converted.skipped,
        expected.map(|(k, n)| (k.to_owned(), n)).into()
    );
}

/// 图例的说明文字是用户写的；带不过来的附带数据要如实计数，不能悄悄丢。
#[test]
fn legend_is_kept_and_silent_losses_are_counted() {
    let xml = content(
        r#"<sheet id="s"><topic id="root"><title>中心</title><extensions><extension provider="org.xmind.ui.audionotes"><content><format>wav</format></content><resources><resource-ref resource-id="xap:attachments/a.wav" type="FilePart"/></resources></extension></extensions></topic>
<legend visibility="visible"><position svg:x="12" svg:y="-3.5"/><marker-descriptions><marker-description marker-id="flag-red" description="风险"/><marker-description marker-id="flag-green" description="可行"/></marker-descriptions></legend></sheet>"#,
    );
    let empty = r#"</sheet><extensions><extension provider="org.xmind.ui.presentation.stories"/></extensions>"#;
    let xml = xml.replace("</sheet>", empty);
    let comments = r#"<comments><comment object-id="s"><content>写给画布</content></comment><comment object-id="root"><content>写给主题</content></comment></comments>"#;
    let raw = package(&[
        ("content.xml", xml.as_bytes()),
        ("comments.xml", comments.as_bytes()),
        ("markers/markerSheet.xml", b"<marker-sheet/>"),
        ("attachments/a.wav", b"WAV"),
    ]);
    let converted = convert_legacy(&raw).unwrap();
    assert_eq!(
        converted.document.sheets()[0].extra["legend"],
        json!({"visibility": "visible", "position": {"x": 12, "y": -3.5},
            "markers": {"flag-green": {"name": "可行"}, "flag-red": {"name": "风险"}}})
    );
    let expected = [
        ("不属于任何主题的批注", 1),
        ("扩展里的附件", 1),
        ("自定义标记的图片", 1),
    ];
    assert_eq!(
        converted.skipped,
        expected.map(|(k, n)| (k.to_owned(), n)).into()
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
