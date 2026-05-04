fn main() {
    let protos = &[
        "../../proto/ipc.proto",
        "../../proto/audit_events.proto",
        "../../proto/capabilities.proto",
    ];
    prost_build::compile_protos(protos, &["../../proto"]).expect("compile protos");
    for p in protos {
        println!("cargo:rerun-if-changed={p}");
    }
}
