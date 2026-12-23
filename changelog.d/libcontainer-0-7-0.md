section: Security

- **The Linux container tier's runtime library, `libcontainer`, moves to 0.7.0.** That drops a
  `protobuf` version with a known vulnerability (RUSTSEC-2024-0437), in code Proxenos never calls.
