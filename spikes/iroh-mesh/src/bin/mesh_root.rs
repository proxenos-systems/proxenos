//! mesh-root — the phone-root stand-in (P-256 CA). Thin CLI over `cert::MeshRoot`;
//! the H1/H9 scenarios use the library type directly. Prints a fresh root's
//! SEC1 public key (what a peer pins to verify the DeviceCert chain).

use iroh_mesh_spike::cert::MeshRoot;

fn main() {
    let root = MeshRoot::generate();
    let pub_sec1 = root.root_public_sec1();
    println!("mesh-root (P-256, software stand-in for the phone Secure Enclave)");
    println!(
        "root_public_sec1 ({} bytes): {}",
        pub_sec1.len(),
        hex(&pub_sec1)
    );
    println!("(the private key never leaves this process; coord-cache holds none of it)");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
