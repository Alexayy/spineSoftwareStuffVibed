//! Wire schema for the document command union. The file importer is a
//! separate tool, since a serialized asset intentionally omits pixel data.
use serde_json::{Map, Value, json};

pub fn object(fields: Vec<(&str, Value)>) -> Value {
    let required: Vec<_> = fields
        .iter()
        .filter(|(n, _)| !n.ends_with('?'))
        .map(|(n, _)| *n)
        .collect();
    let properties: Map<_, _> = fields
        .iter()
        .map(|(n, v)| (n.trim_end_matches('?').to_owned(), v.clone()))
        .collect();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
pub fn id() -> Value {
    json!({"type":"string","format":"uuid"})
}
pub fn string() -> Value {
    json!({"type":"string","minLength":1,"maxLength":256})
}
pub fn boolean() -> Value {
    json!({"type":"boolean"})
}
pub fn count(min: u64, max: u64) -> Value {
    json!({"type":"integer","minimum":min,"maximum":max})
}
fn tick() -> Value {
    count(0, i64::MAX as u64)
}
fn number() -> Value {
    json!({"type":"number"})
}
fn numbers(n: usize) -> Value {
    json!({"type":"array","items":number(),"minItems":n,"maxItems":n})
}
fn nullable(x: Value) -> Value {
    json!({"anyOf":[x,{"type":"null"}]})
}
fn list(x: Value) -> Value {
    json!({"type":"array","items":x})
}
fn map(x: Value) -> Value {
    json!({"type":"object","propertyNames":id(),"additionalProperties":x})
}
fn def(name: &str) -> Value {
    json!({"$ref":format!("#/$defs/{name}")})
}
fn variant(name: &str, mut fields: Vec<(&str, Value)>) -> Value {
    fields.push(("kind", json!({"const":name})));
    object(fields)
}
fn command(name: &str, mut fields: Vec<(&str, Value)>) -> Value {
    fields.push(("type", json!({"const":name})));
    if name != "add_rig" {
        fields.push(("rig", id()));
    }
    object(fields)
}
pub fn parameter(channel: Value) -> Value {
    json!({"oneOf":[
        {"type":"string","enum":["softness","position","spacing","offset","translate_mix","rotate_mix","stiffness","damping","mass","inertia","wind","gravity","reference_scale"]},
        object(vec![("weight",channel.clone())]), object(vec![("force",channel.clone())]),
        object(vec![("limit",channel.clone())]), object(vec![("transform_offset",channel)])
    ]})
}

pub fn definitions() -> Value {
    let mut defs = json!({});
    defs["transform"] = object(
        [
            "x?",
            "y?",
            "rotation?",
            "scale_x?",
            "scale_y?",
            "shear_x?",
            "shear_y?",
        ]
        .into_iter()
        .map(|k| (k, number()))
        .collect(),
    );
    defs["channel"] = json!({"type":"string","enum":["x","y","rotation","scale_x","scale_y","shear_x","shear_y"]});
    defs["bone"] = object(vec![
        ("id", id()),
        ("name", string()),
        ("parent?", nullable(id())),
        ("rest?", def("transform")),
        ("length", number()),
        (
            "inherit?",
            json!({"enum":["full","translation","no_rotation","no_scale","no_reflection"]}),
        ),
        ("role?", nullable(string())),
    ]);
    defs["slot"] = object(vec![
        ("id", id()),
        ("name", string()),
        ("bone", id()),
        ("attachment?", nullable(id())),
        ("color?", numbers(4)),
        ("dark?", numbers(4)),
        (
            "blend?",
            json!({"enum":["normal","add","multiply","screen"]}),
        ),
    ]);
    defs["vertex"] = object(vec![
        ("id", id()),
        ("position", numbers(2)),
        ("uv", numbers(2)),
        ("weights?", map(number())),
    ]);
    defs["shape"] = json!({"oneOf":[
        variant("region",vec![("asset",id()),("width",number()),("height",number())]),
        variant("mesh",vec![("asset",id()),("vertices",list(def("vertex"))),("indices",list(count(0,u32::MAX as u64)))]),
        variant("linked",vec![("asset",id()),("source",id()),("share_deform",boolean())]),
        variant("hit",vec![("points",list(numbers(2))),("weights?",list(map(number())))]),
        variant("clip",vec![("points",list(numbers(2))),("weights?",list(map(number()))),("end?",nullable(id()))]),
        variant("point",vec![]),
        variant("path",vec![("points",list(numbers(2))),("weights?",list(map(number()))),("closed",boolean())]),
        variant("sequence",vec![("assets",list(id())),("width",number()),("height",number())])
    ]});
    defs["attachment"] = object(vec![
        ("id", id()),
        ("name", string()),
        ("slot", id()),
        ("transform?", def("transform")),
        ("shape", def("shape")),
    ]);
    defs["skin"] = object(vec![
        ("id", id()),
        ("name", string()),
        ("mappings", map(id())),
        ("bones?", list(id())),
        ("constraints?", list(id())),
    ]);
    defs["solver"] = json!({"oneOf":[
        variant("ik_chain",vec![("bone",id()),("tip",id()),("target",id()),("bend_positive",boolean()),("stretch",boolean()),("compress",boolean()),("uniform",boolean()),("softness",number())]),
        variant("transform",vec![("bone",id()),("target",id()),("world",boolean()),("relative",boolean()),("offsets",numbers(7)),("weights",numbers(7))]),
        variant("path_chain",vec![("bone",id()),("tip",id()),("path",id()),("position",number()),("percent",boolean()),("spacing",number()),("spacing_mode",json!({"enum":["fixed","percent","length","proportional"]})),("rotation",json!({"enum":["none","tangent","chain","chain_scale"]})),("offset",number()),("translate_mix",number()),("rotate_mix",number())]),
        variant("physics",vec![
            ("bone",id()),("force_bone?",nullable(id())),
            ("settings",object(vec![
                ("enabled",boolean()),("hz",json!({"type":"integer","enum":[60,120,240]})),
                ("mass",number()),("stiffness",number()),("damping",number()),("inertia",number()),
                ("wind",number()),("gravity",number()),("reference_scale",number()),
                ("weights",numbers(7)),("forces",numbers(7)),("limits",numbers(7)),
                ("reset_tick?",nullable(tick())),
            ])),
        ]),
        variant("dynamics",vec![("bone",id()),("channel",def("channel")),("hz",json!({"enum":[60,120,240]})),("stiffness",number()),("damping",number()),("mass",number()),("inertia",number()),("force",number()),("limit",number()),("force_bone?",nullable(id()))]),
        variant("slider",vec![("source",id()),("channel",def("channel")),("min",number()),("max",number()),("clip",id()),("world",boolean()),("looping",boolean()),("additive",boolean()),("start",tick()),("end",tick()),("fixed_tick?",nullable(tick()))]),
        variant("ik",vec![("bone",id()),("child?",nullable(id())),("target",id()),("bend_positive",boolean())]),
        variant("copy",vec![("bone",id()),("target",id()),("channel",def("channel")),("offset",number())]),
        variant("follow",vec![("bone",id()),("path",id()),("position",number()),("rotate",boolean())]),
        variant("spring",vec![("bone",id()),("stiffness",number()),("damping",number()),("force",number())]),
        variant("driver",vec![("source",id()),("channel",def("channel")),("min",number()),("max",number()),("clip",id())])
    ]});
    defs["constraint"] = object(vec![
        ("id", id()),
        ("name", string()),
        ("mix", number()),
        ("solver", def("solver")),
    ]);
    defs["curve"] = json!({"oneOf":[variant("linear",vec![]),variant("step",vec![]),variant("bezier",vec![("outgoing",numbers(2)),("incoming",numbers(2))])]});
    defs["parameter"] = parameter(def("channel"));
    defs["timelineEdit"] = json!({"oneOf":[
        variant("retime",vec![("scale",number()),("pivot",tick()),("delta",json!({"type":"integer"})),("ripple?",boolean()),("extend?",boolean())]),
        variant("adjust",vec![("multiply",number()),("add",number())]),
        variant("adjust_component",vec![("index",count(0,u32::MAX as u64)),("multiply",number()),("add",number())]),
        variant("curve_component",vec![("index",count(0,u32::MAX as u64)),("curve",def("curve"))]),
        variant("smooth_component",vec![("index",count(0,u32::MAX as u64))]),
        variant("curve",vec![("curve",def("curve"))]),variant("smooth",vec![]),variant("delete",vec![]),
        variant("cycle",vec![("delta",json!({"type":"integer"}))]),
        variant("clean",vec![("tolerance",json!({"type":"number","minimum":0,"maximum":1}))])
    ]});
    defs["event"] = object(vec![("id", id()), ("name", string()), ("tick", tick())]);
    defs["target"] = json!({"oneOf":[
        variant("bone",vec![("bone",id()),("channel",def("channel"))]),variant("tint",vec![("slot",id())]),variant("dark",vec![("slot",id())]),
        variant("attachment",vec![("slot",id())]),variant("order",vec![]),
        variant("parameter",vec![("constraint",id()),("parameter",def("parameter"))]),
        variant("deform",vec![("attachment",id())]),variant("mix",vec![("constraint",id())]),variant("sequence",vec![("attachment",id())])
    ]});
    defs["value"] = json!({"oneOf":[
        variant("scalar",vec![("value",number())]),variant("color",vec![("value",numbers(4))]),
        variant("attachment",vec![("value",nullable(id()))]),variant("order",vec![("value",list(id()))]),
        variant("deform",vec![("value",list(numbers(2)))]),variant("index",vec![("value",count(0,u32::MAX as u64))]),
        variant("sequence",vec![("value",object(vec![
            ("start",count(0,u32::MAX as u64)),("ticks_per_frame",count(1,i64::MAX as u64)),
            ("mode",json!({"enum":["hold","once","loop","ping_pong","reverse_once","reverse_loop","reverse_ping_pong"]}))
        ]))])
    ]});
    defs["key"] = object(vec![
        ("id", id()),
        ("tick", tick()),
        ("value", def("value")),
        ("curve?", def("curve")),
        (
            "automatic?",
            json!({"type":"array","items":count(0,u32::MAX as u64),"uniqueItems":true,"description":"Indices with automatic tangent smoothing."}),
        ),
        (
            "components?",
            json!({"type":"object","propertyNames":{"pattern":"^(0|[1-9][0-9]*)$"},"additionalProperties":def("curve"),"description":"Per-component outgoing curves. RGBA uses 0..3, deform uses 2*vertex for X and 2*vertex+1 for Y."}),
        ),
    ]);
    defs["track"] = object(vec![
        ("id", id()),
        ("target", def("target")),
        ("keys", list(def("key"))),
    ]);
    defs["clip"] = object(vec![
        ("id", id()),
        ("name", string()),
        ("duration", tick()),
        ("tracks?", list(def("track"))),
        ("events?", list(def("event"))),
    ]);
    defs["rig"] = object(vec![
        ("id", id()),
        ("name", string()),
        ("bones", list(def("bone"))),
        ("slots?", list(def("slot"))),
        ("attachments?", list(def("attachment"))),
        ("skins?", list(def("skin"))),
        ("constraints?", list(def("constraint"))),
        ("clips?", list(def("clip"))),
    ]);
    let ids = |n: usize| json!({"type":"array","items":id(),"minItems":n,"maxItems":n,"uniqueItems":true});
    let ratio = || json!({"type":"number","minimum":0,"maximum":1});
    defs["weightOp"] = json!({"oneOf":[
        variant("set",vec![("bone",id()),("value",ratio())]),
        variant("prune",vec![("epsilon",ratio()),("max",count(1,65536))]),
        variant("smooth",vec![("strength",ratio())]),
        variant("swap",vec![("first",id()),("second",id())]),
        variant("copy",vec![("vertex",id())]),
        variant("transfer",vec![("source",id()),("distance",number())]),
        variant("weld",vec![("source",id()),("distance",number())]),
        variant("mirror",vec![("first",id()),("second",id()),("distance",number())]),
        variant("normalize",vec![]),
        variant("reset",vec![])
    ]});
    defs["meshEdit"] = json!({"oneOf":[
        variant("trace",vec![("threshold",count(1,255)),("padding",count(0,32)),("tolerance",number()),("limit",count(3,1024))]),
        variant("rebuild",vec![("hull",list(id())),("constraints?",list(ids(2)))]),
        variant("split",vec![("edge",ids(2)),("fraction",json!({"type":"number","exclusiveMinimum":0,"exclusiveMaximum":1})),("vertex",id())]),
        variant("insert",vec![("face",ids(3)),("vertex",id())]),
        variant("flip",vec![("edge",ids(2))]),
        variant("weld",vec![("distance",json!({"type":"number","minimum":0}))]),
        variant("delete",vec![("vertex",id()),("discard_data?",boolean())]),
        variant("link",vec![("id",id()),("asset",id()),("name",string()),("share_deform",boolean()),("activate?",boolean())]),
        variant("detach",vec![]),
        variant("pivot",vec![("position",numbers(2))]),
        variant("weights",vec![("vertices?",list(id())),("locked?",list(id())),("operation",def("weightOp"))])
    ]});
    defs["motion"] = json!({"enum":luma_document::Motion::ALL});
    defs["command"] = json!({"oneOf":[
        command("add_rig",vec![("definition",def("rig"))]),
        command("remove_rig",vec![]),
        command("add_bone",vec![("bone",def("bone"))]),
        command("update_bone",vec![("bone",def("bone"))]),
        command("reparent",vec![("bone",id()),("parent",id()),("preserve_world",boolean())]),
        command("delete_bone",vec![("bone",id())]),
        command("put_slot",vec![("slot",def("slot"))]),
        command("put_attachment",vec![("attachment",def("attachment"))]),
        command("delete_skin",vec![("id",id())]),
        command("order_skins",vec![("order",list(id()))]),
        command("put_skin",vec![("skin",def("skin"))]),
        command("put_constraint",vec![("constraint",def("constraint"))]),
        command("delete_constraint",vec![("id",id())]),
        command("draw_order",vec![("order",list(id()))]),
        command("order_constraints",vec![("order",list(id()))]),
        command("edit_mesh",vec![("attachment",id()),("edit",def("meshEdit"))]),
        command("mesh_grid",vec![("attachment",id()),("columns",count(1,u32::MAX as u64)),("rows",count(1,u32::MAX as u64))]),
        command("set_weights",vec![("attachment",id()),("vertex",id()),("weights",map(number()))]),
        command("bind",vec![("attachment",id()),("bones",list(id()))]),
        command("add_clip",vec![("clip",def("clip"))]),
        command("delete_clip",vec![("clip",id())]),
        command("rename_clip",vec![("clip",id()),("name",string())]),
        command("duration",vec![("clip",id()),("duration",tick())]),
        command("generate",vec![("id",id()),("name",string()),("motion",def("motion")),("duration",tick()),("amplitude",number())]),
        command("duplicate_clip",vec![("clip",id()),("id",id()),("name",string()),("reverse?",boolean()),("mirror?",boolean())]),
        command("set_key",vec![("clip",id()),("bone",id()),("channel",def("channel")),("tick",tick()),("value",number()),("curve?",def("curve"))]),
        command("key",vec![("clip",id()),("target",def("target")),("tick",tick()),("value",def("value")),("curve?",def("curve"))]),
        command("edit_timeline",vec![("clip",id()),("keys",list(id())),("edit",def("timelineEdit"))]),
        command("delete_key",vec![("clip",id()),("key",id())]),
        command("move_keys",vec![("clip",id()),("keys",list(id())),("delta",json!({"type":"integer"})),("copy?",boolean())]),
        command("add_event",vec![("clip",id()),("event",def("event"))])
    ]});
    defs
}
