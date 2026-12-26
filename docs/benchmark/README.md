# VMNL Graphics benchmarks

[`standard.md`](standard.md) defines VMNL Benchmark Report v1. Use the
[`report-template.md`](report-template.md) for new campaign records. This directory contains
qualification attempts and measured results. The protocol, image/statistics helpers, native
clients, and runner are under [`benchmarks/`](../../benchmarks/README.md). Tool output does not
itself qualify a run; each record identifies the evidence collected and the evidence still missing.

## Linux 0.1.0 qualification

For a fresh checkout or a PR review, follow [the Linux build and run procedure](running.md).

The record for issue #125 is [`linux/0.1.0.md`](linux/0.1.0.md). The Intel integrated GPU
`rect-grid-v1` CPU matrix has been recorded with exact third-party image proofs. Qualification is
still **blocked** by unresolved presentation and VMNL GPU identity evidence, missing profiling and
`raw-d2-uniform-v1` results, the unavailable discrete GPU campaign, and the missing permanent ZIP
link. Hosted CI does not provide hardware qualification.
