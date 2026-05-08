fn main() {
    // Base protos: define their own types, no cross-package imports
    // outside this set. `sandbox_control.proto` (added in 4.4c-1)
    // joins this batch — its messages reference no other protos and
    // ship in their own `solenoid.sandbox_control.v1` package.
    let base_protos = &[
        "../../proto/ipc.proto",
        "../../proto/audit_events.proto",
        "../../proto/capabilities.proto",
        "../../proto/sandbox_control.proto",
    ];
    prost_build::compile_protos(base_protos, &["../../proto"]).expect("compile base protos");

    // sandbox.proto imports `solenoid.capabilities.v1.CredentialOperationProto`.
    // Without `extern_path`, prost would emit `super::super::capabilities::v1::...`
    // paths that don't resolve under our `pub mod sandbox { include!(...); }`
    // wrapping in src/lib.rs. `extern_path` tells prost "those messages
    // already live at `crate::capabilities`; don't generate them again,
    // just reference them." Result: a clean `crate::capabilities::CredentialOperationProto`
    // citation in the generated sandbox file.
    let sandbox_protos = &["../../proto/sandbox.proto"];
    let mut sandbox_cfg = prost_build::Config::new();
    sandbox_cfg.extern_path(".solenoid.capabilities.v1", "crate::capabilities");
    sandbox_cfg
        .compile_protos(sandbox_protos, &["../../proto"])
        .expect("compile sandbox proto");

    for p in base_protos.iter().chain(sandbox_protos.iter()) {
        println!("cargo:rerun-if-changed={p}");
    }
}
