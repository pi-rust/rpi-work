use serde_json::{json, Value};
use work_component_api::editor::{Kind, Offer};

fn batch(items: Value) -> Value {
    json!({"reference":"local-1", "items":items})
}

fn reject(item: Value) {
    assert_eq!(
        Offer::parse(batch(json!([item]))).unwrap_err(),
        "invalidEditorOffer"
    );
}

fn span(start: u32, end: u32) -> Value {
    json!({"start": start, "end": end})
}

fn edit(start: u32, expected: &str) -> Value {
    json!({"range":span(start,start + expected.len() as u32),"expected":expected,"text":"ok"})
}

#[test]
fn all_services_use_named_camel_case_objects() {
    let mut items = vec![];
    for kind in [
        "formatting",
        "completion",
        "inlineCompletion",
        "quickFix",
        "rename",
    ] {
        let mut row = edit(4, "字");
        row["text"] = json!("\tlet x = 1;\r\n");
        items.push(json!({"kind":kind,"title":"Edit","edits":[row]}));
    }
    for kind in [
        "hover",
        "diagnostic",
        "semanticToken",
        "inlayHint",
        "codeLens",
        "fold",
        "definition",
        "references",
        "documentSymbol",
        "workspaceSymbol",
        "documentLink",
    ] {
        let mut row = json!({"kind":kind,"title":"Read","range":span(4,7)});
        match kind {
            "diagnostic" => row["style"] = json!("warning"),
            "semanticToken" => row["style"] = json!("type"),
            "definition" => row["path"] = json!("src/字.rs"),
            _ => {}
        }
        items.push(row);
    }
    items.extend([
        json!({"kind":"diff","title":"Changes","text":"- a\n+ b"}),
        json!({"kind":"virtualDocument","title":"Preview","text":"<b>text</b>"}),
        json!({"kind":"fileIcon","title":"Icon","style":"code","path":"lib.rs"}),
        json!({"kind":"language","title":"Language","language":"rust","style":"spaces4"}),
    ]);
    let input = batch(json!(items));
    let offer = Offer::parse(input.clone()).unwrap();
    assert_eq!(offer.items.len(), 20);
    assert_eq!(offer.items[2].kind, Kind::InlineCompletion);
    assert_eq!(offer.items[2].edits[0].range.end, 7);
    assert_eq!(serde_json::to_value(offer).unwrap(), input);
}

#[test]
fn rejects_positional_unknown_and_missing_fields_at_each_level() {
    let hover = json!({"kind":"hover","title":"Info","range":span(0,0)});
    for input in [
        json!(["local", [hover]]),
        json!({"items":[hover]}),
        json!({"reference":"", "items":[hover]}),
        json!({"reference":"a", "items":[hover], "script":"x"}),
        batch(json!([])),
        batch(json!([hover, hover])),
    ] {
        assert!(Offer::parse(input).is_err());
    }
    for row in [
        json!([
            "hover",
            "Info",
            null,
            null,
            span(0, 0),
            null,
            null,
            null,
            []
        ]),
        json!({"kind":{"hover":null},"title":"Info","range":span(0,0)}),
        json!({"kind":"inline_completion","title":"Invalid","edits":[edit(0,"")]}),
        json!({"kind":"hover","title":"Invalid","range":[0,1]}),
        json!({"kind":"hover","title":"Invalid","range":{"start":0,"end":1,"line":0}}),
        json!({"kind":"codeLens","title":"Info","range":span(0,1),"command":"run"}),
        json!({"kind":"rename","title":"Edit","edits":[[null,span(0,1),"a","b"]]}),
        json!({"kind":"rename","title":"Edit","edits":[{"range":[0,1],"expected":"a","text":"b"}]}),
        json!({"kind":"rename","title":"Edit","edits":[{"range":span(0,1),"text":"b"}]}),
        json!({"kind":"rename","title":"Edit","edits":[{"range":span(0,1),"expected":"a","text":"b","url":"x"}]}),
        json!({"kind":"hover","title":"Info","range":span(0,0),"edits":[edit(0,"")]}),
        json!({"kind":"diagnostic","title":"Info","range":span(0,0),"path":"other.rs"}),
        json!({"kind":"references","title":"Info","range":span(2,1)}),
        json!({"kind":"fold","title":"Info","range":{"start":0,"end":4294967296_u64}}),
    ] {
        reject(row);
    }
    for kind in [
        "formatting",
        "completion",
        "inlineCompletion",
        "quickFix",
        "rename",
        "hover",
        "diagnostic",
        "semanticToken",
        "inlayHint",
        "codeLens",
        "fold",
        "definition",
        "references",
        "documentSymbol",
        "workspaceSymbol",
        "documentLink",
        "diff",
        "virtualDocument",
        "fileIcon",
        "language",
    ] {
        reject(json!({"kind":kind,"title":"Missing data"}));
    }
}

#[test]
fn no_external_targets_spoofed_labels_or_untrusted_styles() {
    for path in [
        "",
        "../x",
        "a/./b",
        "a//b",
        "a/..",
        "~/p",
        "/root",
        "C:/x",
        "\\server",
        "http://site",
        "file:x",
        "a\nb",
        "x\u{202e}a",
    ] {
        reject(json!({"kind":"documentLink","path":path,"title":"Go","range":span(0,1)}));
        let mut row = edit(0, "a");
        row["path"] = json!(path);
        reject(json!({"kind":"rename","title":"Name","edits":[row]}));
    }
    for value in [
        "\u{0}", "\u{85}", "\u{61c}", "\u{200e}", "\u{202a}", "\u{2069}",
    ] {
        reject(json!({"kind":"diff","title":"OK","text":value}));
        let mut row = edit(0, value);
        reject(json!({"kind":"quickFix","title":"Fix","edits":[row]}));
        row["text"] = json!(value);
        row["expected"] = json!("x".repeat(value.len()));
        reject(json!({"kind":"quickFix","title":"Fix","edits":[row]}));
    }
    for kind in [
        "semanticToken",
        "diagnostic",
        "fileIcon",
        "language",
        "hover",
    ] {
        let mut item = json!({"kind":kind,"title":"Bad style","range":span(0,1),"style":"url(x)","language":"rust"});
        if kind == "fileIcon" {
            item["path"] = json!("src/main.rs");
        }
        reject(item);
    }
    reject(json!({"kind":"language","title":"Lang","language":"shell"}));
    reject(json!({"kind":"diff","title":"a\nb","text":"ok"}));
}

#[test]
fn edits_are_checked_in_original_byte_coordinates_per_target() {
    let group = |edits: Value| json!({"kind":"quickFix","title":"Fix","edits":edits});
    for edits in [
        json!([]),
        json!([edit(1, "a"), edit(1, "a")]),
        json!([edit(1, ""), edit(1, "b")]),
        json!([edit(2, ""), edit(0, "字")]),
        json!([edit(1, "abcd"), edit(3, "x")]),
        json!([{"range":span(0,1),"expected":"字","text":"x"}]),
    ] {
        reject(group(edits));
    }
    let adjacent = group(json!([edit(3, "a"), edit(4, ""), edit(0, "字")]));
    assert!(Offer::parse(batch(json!([adjacent]))).is_ok());
    let mut other = edit(0, "a");
    other["path"] = json!("src/other.rs");
    let mut item = group(json!([edit(0, "a"), other]));
    reject(item.clone());
    item["kind"] = json!("rename");
    assert!(Offer::parse(batch(json!([item]))).is_ok());
}

#[test]
fn sizes_use_utf8_and_serialized_json_bytes() {
    let good = json!({"kind":"virtualDocument","title":"字".repeat(40),"detail":"a".repeat(2048),"text":"x".repeat(32768)});
    assert!(Offer::parse(batch(json!([good]))).is_ok());
    for field in ["title", "detail", "text"] {
        let mut bad = good.clone();
        bad[field] = json!(format!("{}x", good[field].as_str().unwrap()));
        reject(bad);
    }
    let mut row = edit(0, "");
    row["text"] = json!("a".repeat(32769));
    reject(json!({"kind":"completion","title":"Edit","edits":[row]}));
    reject(json!({"kind":"rename","title":"Edit","edits":[edit(0,&"x".repeat(32769))]}));
    let many = |n| {
        batch(Value::Array(
            (0..n)
                .map(|i| json!({"kind":"diff","title":i.to_string(),"text":""}))
                .collect(),
        ))
    };
    assert!(Offer::parse(many(32)).is_ok());
    assert!(Offer::parse(many(33)).is_err());
    let mut exact = batch(
        json!([{"kind":"diff","title":"A","text":"\n".repeat(32000)}, {"kind":"diff","title":"B","text":""}]),
    );
    let remaining = 65536 - serde_json::to_vec(&exact).unwrap().len();
    exact["items"][1]["text"] = json!("b".repeat(remaining));
    assert!(Offer::parse(exact.clone()).is_ok());
    exact["items"][1]["text"] = json!("b".repeat(remaining + 1));
    assert!(Offer::parse(exact).is_err());
}
