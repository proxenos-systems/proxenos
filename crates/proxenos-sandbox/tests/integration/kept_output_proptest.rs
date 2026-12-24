// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The bounded output buffer as properties (the twin of the table in
//! `backend/kept_output.rs`): whatever the pieces and their order, the buffer
//! ends within its budget and uses all of it, keeps the end of each stream,
//! counts every byte it left out, and leaves a stream of up to half the
//! budget whole.

use proptest::prelude::*;
use proxenos_sandbox::backend::kept_output::{KeptOutput, OutputStream};

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn the_end_of_each_stream_is_kept_and_the_rest_is_counted(
        budget in 0usize..64,
        pieces in prop::collection::vec(
            (any::<bool>(), prop::collection::vec(any::<u8>(), 0..40)),
            0..12,
        ),
    ) {
        let mut output = KeptOutput::new(budget);
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        for (is_stdout, piece) in &pieces {
            let (stream, all) = if *is_stdout {
                (OutputStream::Stdout, &mut stdout)
            } else {
                (OutputStream::Stderr, &mut stderr)
            };
            output.push(stream, piece);
            all.extend_from_slice(piece);
        }
        let kept = output.finish();

        prop_assert_eq!(
            kept.stdout.len() + kept.stderr.len(),
            budget.min(stdout.len() + stderr.len())
        );
        for (kept, left_out, all) in [
            (&kept.stdout, kept.stdout_left_out, &stdout),
            (&kept.stderr, kept.stderr_left_out, &stderr),
        ] {
            prop_assert!(all.ends_with(kept), "the end stays");
            prop_assert_eq!(kept.len() as u64 + left_out, all.len() as u64);
            if all.len() <= budget / 2 {
                prop_assert_eq!(left_out, 0, "up to half the budget is whole");
            }
        }
    }
}
