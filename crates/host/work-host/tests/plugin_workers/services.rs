use super::{
    Archive, BTreeSet, Command, Fixture, Store, Supervisor, VERSION, Value, install, json,
};

const CALL: &str = "background.services.resolve";
const SHARE: &str = "background.services.bind";
const PROVIDER_JS: &str = r"
const signature={input:'object',fields:{value:'number'},output:'number'}
function register(){return work.services.register('double','1.4.2',({value})=>value*2,signature)}
let retire
work.on('activate',()=>{
    retire=register()
    work.services.register('cycle','1.0.0',()=>{
        try {work.services.resolve([{provider:'rpc-client',name:'ping',versions:'^1',signature:{input:'null',output:'number'}}]);return 0}
        catch {return 1}
    },{input:'null',output:'number'})
    work.services.register('replace','1.0.0',()=>{retire(); retire=register(); return 1},{input:'null',output:'number'})
    let dispose=work.services.register('retire','1.0.0',()=>{dispose(); return 9},{input:'null',output:'number'})
    work.services.register('wrong','1.0.0',()=>false,{input:'null',output:'number'})
})
";
const CLIENT_JS: &str = r"
const service={provider:'rpc-server',name:'double',versions:'>=1.1, <2',signature:{input:'object',fields:{value:'number'},output:'number'}}
let saved
work.on('activate',()=>{work.services.register('ping','1.0.0',()=>1,{input:'null',output:'number'})})
work.on('message',command=>{
    try {
        if(command==='old') return saved.call({value:6})
        if(command==='legacy') return work.services.call('rpc-server','double','1.4.2',{value:8})
        if(command==='link') {
            const [item,other]=work.services.resolve([service,{...service,name:'missing',optional:true}]);saved=item
            return [item.version,item.call({value:7}),other===null]
        }
        if(command==='bad-input')return saved.call({value:3,other:1})
        if(command==='fallback')return work.services.resolve([{...service,versions:'^2',optional:true}])[0]===null
        if(typeof command==='object')return work.services.resolve(command).length
        const [item]=work.services.resolve([{...service,name:command,signature:{input:'null',output:'number'},versions:'^1'}]);return item.call(null)
    }catch{return 'refused'}
})
";

pub(super) async fn negotiated_services() {
    let provider = [
        "background.run",
        "background.services.provide",
        SHARE,
        "background.services.call",
        CALL,
        "background.connect.rpc-client",
    ];
    let client = [
        "background.run",
        "background.services.call",
        CALL,
        "background.services.provide",
        SHARE,
        "background.connect.rpc-server",
    ];
    install("rpc-server", "onDemand", &provider, PROVIDER_JS);
    let mut kit = Fixture {
        store: install("rpc-client", "onDemand", &client, CLIENT_JS),
        supervisor: Supervisor::start(VERSION).unwrap(),
    };
    let send = |input: Value| kit.invoke("rpc-client", Command::Message(input));
    let request = json!({"provider":"rpc-server","name":"double","versions":"^1","signature":{"input":"object","fields":{"value":"number"},"output":"number"}});
    for input in [
        json!([]),
        json!([request, request]),
        json!(vec![request.clone(); 17]),
    ] {
        assert_eq!(send(input).await.unwrap(), "refused");
    }
    assert_eq!(
        kit.invoke("rpc-server", Command::Status).await.unwrap()["running"],
        false
    );
    for (key, value) in [
        ("versions", json!("^2")),
        ("versions", json!("bad")),
        ("provider", json!("other")),
        ("optional", json!(1)),
        ("signature", json!({"input":"number","output":"number"})),
        ("name", json!("missing")),
        ("extra", json!(false)),
    ] {
        let mut bad = request.clone();
        bad[key] = value;
        assert_eq!(send(json!([bad])).await.unwrap(), "refused");
    }
    assert_eq!(
        send(json!("link")).await.unwrap(),
        json!(["1.4.2", 14, true])
    );
    assert_eq!(send(json!("bad-input")).await.unwrap(), "refused");
    assert_eq!(send(json!("wrong")).await.unwrap(), "refused");
    assert_eq!(send(json!("cycle")).await.unwrap(), 1);
    // The handler completed but withdrew itself before the reply. Never deliver it.
    assert_eq!(send(json!("retire")).await.unwrap(), "refused");
    assert_eq!(send(json!("fallback")).await.unwrap(), true);
    assert_eq!(send(json!("old")).await.unwrap(), 12);
    assert_eq!(send(json!("replace")).await.unwrap(), 1);
    assert_eq!(send(json!("old")).await.unwrap(), "refused");
    assert_eq!(
        send(json!("link")).await.unwrap(),
        json!(["1.4.2", 14, true])
    );
    kit.invoke("rpc-server", Command::Reload).await.unwrap();
    assert_eq!(send(json!("old")).await.unwrap(), "refused");
    assert_eq!(send(json!("legacy")).await.unwrap(), 16);
    assert_eq!(
        send(json!("link")).await.unwrap(),
        json!(["1.4.2", 14, true])
    );
    kit.store = Store::revoke_inspector_grants(kit.record("rpc-server")).unwrap();
    for command in ["old", "fallback"] {
        assert_eq!(
            kit.invoke("rpc-client", Command::Message(json!(command)))
                .await
                .unwrap(),
            "refused"
        );
    }
    drop(kit);
    agent_services().await;
    println!(
        "Negotiated services, typed requests, optional fallback, recursion, replacement and revocation passed"
    );
}

// Exercise the shipped scripts, manifests and panel without requiring Python in Rust CI.
macro_rules! example {
    ($file:literal) => {
        include_str!(concat!(
            "../../../../../examples/work-plugin-agent-services/",
            $file
        ))
    };
}
const CLEAN: &str = "example.agent-clean";
const COUNT: &str = "example.agent-count";
const DESK: &str = "example.agent-desk";
const PANEL: &str = "desktop.runtime.message";
const TICKET: &str = "12345678-abcd-4abc-8abc-123456789abc";

fn install_agent(manifest: &str, main: &str, panel: bool) -> Store {
    let sdk = include_str!("../../../../foundation/work-plugin-api/sdk/agent-services.mjs")
        .replace("export ", "");
    let contracts = if panel {
        example!("desk/contracts.js")
    } else {
        ""
    };
    let worker = format!("{sdk}\n{contracts}{main}");
    let mut archive = tar::Builder::new(Vec::new());
    let mut add = |path: &str, data: &str| {
        let mut header = tar::Header::new_ustar();
        header.set_mode(0o644);
        header.set_size(data.len() as u64);
        archive
            .append_data(&mut header, path, data.as_bytes())
            .unwrap();
    };
    add("plugin.json", manifest);
    add("background/main.js", &worker);
    if panel {
        let client = include_str!("../../../../foundation/work-plugin-api/sdk/work.mjs");
        let module = example!("desk/panel.mjs");
        add(
            "panels/component.json",
            example!("desk/panels/component.json"),
        );
        add("panels/client.json", example!("desk/panels/client.json"));
        add("panels/agents.html", example!("desk/panels/agents.html"));
        add(
            "panels/client/agents.mjs",
            &format!("{client}\n{contracts}{module}"),
        );
    }
    let bytes = archive.into_inner().unwrap();
    let parsed = Archive::parse(&bytes, VERSION).unwrap();
    let bg = parsed.manifest().background.as_ref().unwrap();
    let mut approved: BTreeSet<_> = bg.permissions.iter().cloned().collect();
    assert!(Store::install(&parsed, None, None).is_err());
    if panel {
        assert!(
            Store::install_with_inspector_grants(&parsed, None, None, approved.clone()).is_err()
        );
        approved.insert(PANEL.to_owned());
    }
    Store::install_with_inspector_grants(&parsed, None, None, approved)
        .unwrap()
        .commit_with_archive(&bytes)
        .unwrap()
}

async fn desk_message(kit: &Fixture, mut input: Value) -> Value {
    input["ticket"] = json!(TICKET);
    let command = Command::from_panel(PANEL, json!({"input":input})).unwrap();
    kit.invoke(DESK, command).await.unwrap()
}

fn agent_fixture() -> Fixture {
    install_agent(
        example!("clean/plugin.json"),
        example!("clean/main.js"),
        false,
    );
    install_agent(
        example!("count/plugin.json"),
        example!("count/main.js"),
        false,
    );
    // A matching optional signature and outbound permission cannot replace the reverse grant.
    install(
        "agent-outsider",
        "onDemand",
        &[
            "background.run",
            "background.services.call",
            CALL,
            "background.connect.example.agent-clean",
        ],
        r"work.on('message', () => {
        try { work.services.resolve([{provider:'example.agent-clean',name:'text.clean',versions:'^1',
            optional:true,signature:{input:'string',output:'string'}}]); return true }
        catch { return false }
    })",
    );
    Fixture {
        store: install_agent(example!("desk/plugin.json"), example!("desk/main.js"), true),
        supervisor: Supervisor::start(VERSION).unwrap(),
    }
}

async fn agent_services() {
    let mut kit = agent_fixture();
    assert_eq!(
        kit.invoke("agent-outsider", Command::Message(Value::Null))
            .await
            .unwrap(),
        false
    );
    assert_eq!(
        desk_message(&kit, json!({"op":"discover","provider":"rpc-server"})).await["state"],
        "unavailable"
    );
    assert_eq!(
        kit.invoke(CLEAN, Command::Status).await.unwrap()["running"],
        false
    );
    let discover = json!({"op":"discover"});
    let run = json!({"op":"run","choice":"team","text":"  two   words  "});
    let next = json!({"op":"next","index":1});
    let catalog = desk_message(&kit, discover.clone()).await;
    assert_eq!(catalog["agents"].as_array().unwrap().len(), 3);
    assert_eq!(catalog["agents"][0]["version"], "1.1.0");
    let cleaned = desk_message(&kit, run.clone()).await;
    assert_eq!(cleaned["value"], "two words");
    assert_eq!(cleaned["receipt"]["provider"], CLEAN);
    let words = desk_message(&kit, next.clone()).await;
    assert_eq!(words["receipt"]["provider"], COUNT);
    assert_eq!(words["value"], 2);
    let last = desk_message(&kit, json!({"op":"next","index":2})).await;
    assert_eq!(last["value"], 9);
    assert_eq!(last["state"], "completed");
    assert_eq!(
        desk_message(&kit, next.clone()).await["state"],
        "unavailable"
    );

    assert_eq!(desk_message(&kit, discover.clone()).await, catalog);
    assert_eq!(desk_message(&kit, run.clone()).await, cleaned);
    assert_eq!(
        desk_message(&kit, json!({"op":"cancel"})).await["state"],
        "cancelled"
    );
    assert_eq!(
        desk_message(&kit, next.clone()).await["state"],
        "unavailable"
    );

    assert_eq!(desk_message(&kit, discover.clone()).await, catalog);
    kit.invoke(CLEAN, Command::Reload).await.unwrap();
    let stale = desk_message(&kit, run.clone()).await;
    assert_eq!(stale["state"], "failed");
    assert!(stale.get("value").is_none());
    assert_eq!(desk_message(&kit, discover.clone()).await, catalog);
    kit.invoke(DESK, Command::Reload).await.unwrap();
    assert_eq!(
        desk_message(&kit, run.clone()).await["state"],
        "unavailable"
    );

    assert_eq!(desk_message(&kit, discover.clone()).await, catalog);
    assert_eq!(desk_message(&kit, run).await, cleaned);
    kit.store = Store::revoke_inspector_grants(kit.record(COUNT)).unwrap();
    let revoked = desk_message(&kit, next).await;
    assert_eq!(revoked["state"], "failed");
    assert!(revoked.get("value").is_none());
    assert_eq!(desk_message(&kit, discover).await["state"], "unavailable");
    kit.store = Store::revoke_inspector_grants(kit.record(DESK)).unwrap();
    assert!(
        kit.invoke(
            DESK,
            Command::Message(json!({"op":"discover","ticket":TICKET}))
        )
        .await
        .is_err()
    );
    println!(
        "Agent packages, reciprocal admission, pipeline, cancellation, reload and revocation passed"
    );
}
