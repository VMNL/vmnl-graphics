# VMNL Graphics benchmarks

This directory records qualification attempts and measured campaign results. The protocol,
deterministic image/statistics helpers, native clients, and process runner are under
[`benchmarks/`](../../benchmarks/README.md). Implemented tooling does not itself qualify a run;
the campaign record identifies which hardware and image/profiling evidence was actually collected.

## Linux 0.1.0 qualification

The record for issue #125 is [`linux/0.1.0.md`](linux/0.1.0.md). The Intel integrated GPU
`rect-grid-v1` CPU matrix has been recorded with exact third-party image proofs. Qualification is
still **blocked** by unresolved presentation and VMNL GPU identity evidence, missing profiling and
`raw-d2-uniform-v1` results, the unavailable discrete GPU campaign, and the missing permanent ZIP
link. Hosted CI does not provide hardware qualification.
