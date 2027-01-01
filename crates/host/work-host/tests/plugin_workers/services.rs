use super::*;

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
    println!(
        "Negotiated services, typed requests, optional fallback, recursion, replacement and revocation passed"
    );
}
